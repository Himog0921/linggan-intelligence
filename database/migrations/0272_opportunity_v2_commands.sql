-- Immutable command facts. Card content is projected from current sources at read time.
CREATE TABLE linggan_opportunity_v2_command_receipt (
    request_ref uuid PRIMARY KEY,
    actor_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    request_fingerprint text NOT NULL CHECK (request_fingerprint ~ '^[0-9a-f]{64}$'),
    http_status smallint NOT NULL CHECK (http_status IN (200,404,409,422)),
    outcome text NOT NULL CHECK (outcome IN ('applied','rejected')),
    code text CHECK (code ~ '^[a-z0-9_]+$'),
    decision_ref uuid REFERENCES linggan_opportunity_v2_decision(decision_ref),
    pick_ref uuid REFERENCES linggan_opportunity_v2_decision(decision_ref),
    backfill_pick_ref uuid REFERENCES linggan_opportunity_v2_decision(decision_ref),
    shortfall boolean NOT NULL,
    effective_week date CHECK (isfinite(effective_week) AND extract(isodow FROM effective_week)=1),
    CHECK ((outcome='applied')=(http_status=200)),
    CHECK (outcome='applied' OR code IS NOT NULL)
);
CREATE TRIGGER opportunity_v2_command_receipt_immutable
    BEFORE UPDATE OR DELETE ON linggan_opportunity_v2_command_receipt
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER opportunity_v2_command_receipt_no_truncate
    BEFORE TRUNCATE ON linggan_opportunity_v2_command_receipt
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE INDEX opportunity_v2_decision_related_event
    ON linggan_opportunity_v2_decision(related_decision_ref,result)
    WHERE related_decision_ref IS NOT NULL;

-- A correction stays effective until an append-only undo names its decision.
CREATE VIEW linggan_opportunity_v2_active_correction AS
SELECT c.*
FROM linggan_opportunity_v2_decision c
WHERE c.result='corrected'
  AND NOT EXISTS (
      SELECT 1 FROM linggan_opportunity_v2_decision u
      WHERE u.result='undone' AND u.related_decision_ref=c.decision_ref
  );

-- Consecutive corrections can replace a replacement. A returned slot invalidates its
-- unclaimed successor chain as well, or the original and a successor would both occupy it.
CREATE VIEW linggan_opportunity_v2_backfill_lineage AS
WITH RECURSIVE lineage(pick_ref,correction_ref,depth) AS (
    SELECT d.decision_ref,d.related_decision_ref,1
    FROM linggan_opportunity_v2_decision d WHERE d.result='backfilled' AND d.related_decision_ref IS NOT NULL
    UNION ALL
    SELECT l.pick_ref,parent.related_decision_ref,l.depth+1
    FROM lineage l
    JOIN linggan_opportunity_v2_decision c ON c.decision_ref=l.correction_ref
    JOIN linggan_opportunity_v2_decision parent ON parent.decision_ref=c.pick_ref
    WHERE parent.result='backfilled' AND parent.related_decision_ref IS NOT NULL
)
SELECT pick_ref,correction_ref,depth FROM lineage;

-- Selection identity remains the original pick/backfill decision. A5 and commands both
-- consume this projection, including claims, withdrawals, and current publication proof.
CREATE VIEW linggan_opportunity_v2_pick_state AS
SELECT p.decision_ref AS pick_ref,p.domain_ref,p.problem_ref,p.week,p.creation_idea_ref,
       p.result='backfilled' AS backfill,p.related_decision_ref AS backfill_correction_ref,
       claim.actor_member_ref AS owner_ref, member.display_name AS owner_name,
       correction.decision_ref AS correction_ref, correction.correction_reason,
       correction.pick_status='withdrawn' AS correction_withdrew,
       publication.is_published,
       CASE
           WHEN returned.is_returned OR forced.is_withdrawn
             OR correction.pick_status='withdrawn' THEN 'withdrawn'
           WHEN publication.is_published THEN 'published'
           WHEN claim.actor_member_ref IS NOT NULL THEN 'writing'
           ELSE 'awaiting_claim'
       END AS status,
       returned.is_returned
FROM linggan_opportunity_v2_decision p
LEFT JOIN LATERAL (
    SELECT c.actor_member_ref FROM linggan_opportunity_v2_decision c
    WHERE c.pick_ref=p.decision_ref AND c.result='claimed'
    ORDER BY c.decided_at,c.decision_ref LIMIT 1
) claim ON true
LEFT JOIN linggan_ops_member member ON member.member_ref=claim.actor_member_ref
LEFT JOIN LATERAL (
    SELECT c.decision_ref,c.correction_reason,c.pick_status
    FROM linggan_opportunity_v2_active_correction c WHERE c.pick_ref=p.decision_ref
    ORDER BY c.decided_at DESC,c.decision_ref DESC LIMIT 1
) correction ON true
CROSS JOIN LATERAL (
    SELECT EXISTS (
        SELECT 1
        -- A publication proves the linked revision, even if the live draft later changes its idea.
        FROM linggan_creation_publication_link l
        JOIN linggan_creation_revision linked ON linked.revision_ref=l.revision_ref AND linked.work_ref=l.work_ref
        JOIN linggan_ops_publication pub ON pub.publication_ref=l.publication_ref
        JOIN linggan_ops_account account ON account.account_ref=pub.account_ref
        WHERE linked.document->>'ideaRef'=p.creation_idea_ref::text
          AND pub.platform='xhs' AND account.platform='xhs' AND account.domain_ref=p.domain_ref
          AND account.ledger_state IN ('in_ledger','native_active')
          AND pub.account_ref::text=linked.document->>'accountRef'
          AND pub.merged_into_ref IS NULL AND pub.missing_since_batch_ref IS NULL
          AND (pub.source_system<>'linggan_native' OR pub.native_record_state='active')
          AND NOT EXISTS (SELECT 1 FROM linggan_creation_publication_unlink u WHERE u.link_ref=l.link_ref)
    ) AS is_published
) publication
CROSS JOIN LATERAL (
    SELECT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_backfill_lineage l
        JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref=l.correction_ref
        WHERE u.result='undone' AND p.result='backfilled' AND l.pick_ref=p.decision_ref
    ) AS is_returned
) returned
CROSS JOIN LATERAL (
    SELECT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_decision w
        WHERE w.result='withdrawn' AND w.pick_ref=p.decision_ref
    ) AS is_withdrawn
) forced
WHERE p.result IN ('picked','backfilled');

CREATE VIEW linggan_opportunity_v2_correction_state AS
SELECT c.decision_ref,c.pick_ref,c.domain_ref,c.week,c.problem_ref,c.correction_reason,c.note,
       c.pick_status IS NOT DISTINCT FROM 'withdrawn' AS withdrew,
       NOT EXISTS (SELECT 1 FROM linggan_opportunity_v2_decision u
                   WHERE u.result='undone' AND u.related_decision_ref=c.decision_ref)
           AND NOT coalesce(origin.is_returned,false) AS active,
       child.pick_ref AS backfill_ref,child.problem_ref AS backfill_problem_ref,
       EXISTS (
           SELECT 1 FROM linggan_opportunity_v2_backfill_lineage l
           JOIN linggan_opportunity_v2_pick_state downstream ON downstream.pick_ref=l.pick_ref
           WHERE l.correction_ref=c.decision_ref AND NOT downstream.is_returned
             AND (downstream.owner_ref IS NOT NULL OR downstream.is_published)
       ) AS backfill_committed
FROM linggan_opportunity_v2_decision c
LEFT JOIN linggan_opportunity_v2_pick_state origin ON origin.pick_ref=c.pick_ref
LEFT JOIN LATERAL (
    SELECT p.pick_ref,p.problem_ref,p.owner_ref,p.is_published
    FROM linggan_opportunity_v2_pick_state p WHERE p.backfill AND p.backfill_correction_ref=c.decision_ref
    ORDER BY p.pick_ref LIMIT 1
) child ON true
WHERE c.result='corrected';

-- Compare aliases in the current research graph, while keeping queue order from the
-- original ledger. An undone backfill relinquishes its reservation.
CREATE VIEW linggan_opportunity_v2_available_queue AS
SELECT DISTINCT ON (q.domain_ref,q.week,r.current_ref)
       q.domain_ref,q.week,q.problem_ref,r.current_ref,q.decision_ref,q.rank_position
FROM linggan_opportunity_v2_decision q
JOIN linggan_comment_problem_resolution r ON r.problem_ref=q.problem_ref
WHERE q.result='queued'
  -- Historical lists use the recorded queue. Only the current week can backfill.
  AND (q.week<>date_trunc('week',statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date
       OR EXISTS (
           SELECT 1 FROM linggan_opportunity_v2_current_problem eligible
           WHERE eligible.domain_ref=q.domain_ref AND eligible.problem_ref=r.current_ref
       ))
  AND NOT EXISTS (
      SELECT 1 FROM linggan_comment_problem_withdrawn_source w
      WHERE w.problem_ref IN (q.problem_ref,r.current_ref)
  )
  AND NOT EXISTS (
      SELECT 1 FROM linggan_opportunity_v2_pick_state p
      JOIN linggan_comment_problem_resolution prior ON prior.problem_ref=p.problem_ref
      WHERE p.domain_ref=q.domain_ref AND p.week=q.week AND prior.current_ref=r.current_ref
        AND NOT p.is_returned
  )
ORDER BY q.domain_ref,q.week,r.current_ref,q.rank_position,q.decision_ref;
