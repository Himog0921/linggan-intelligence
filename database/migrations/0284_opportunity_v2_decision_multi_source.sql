-- WP-2B: Generalize linggan_opportunity_v2_decision in-place to support multi-source topic pool
-- items (own_hit, external_hit, comment_problem, manual_seed) while preserving full backward
-- compatibility for existing comment_problem decisions, claims, corrections, and reads.

ALTER TABLE linggan_opportunity_v2_decision
    ADD COLUMN source_kind text NOT NULL DEFAULT 'comment_problem'
        CHECK (source_kind IN ('own_hit', 'external_hit', 'comment_problem', 'manual_seed')),
    ADD COLUMN source_ref uuid;

ALTER TABLE linggan_opportunity_v2_decision
    DISABLE TRIGGER opportunity_v2_decision_immutable;
UPDATE linggan_opportunity_v2_decision
   SET source_ref = problem_ref
 WHERE source_ref IS NULL;
ALTER TABLE linggan_opportunity_v2_decision
    ENABLE TRIGGER opportunity_v2_decision_immutable;

ALTER TABLE linggan_opportunity_v2_decision
    ALTER COLUMN source_ref SET NOT NULL,
    ALTER COLUMN problem_ref DROP NOT NULL;

ALTER TABLE linggan_opportunity_v2_decision
    ADD CONSTRAINT opportunity_v2_decision_source_ref_match CHECK (
        (source_kind = 'comment_problem') = (problem_ref IS NOT NULL)
        AND (source_kind <> 'comment_problem' OR source_ref = problem_ref)
    );

ALTER TABLE linggan_opportunity_v2_decision
    DROP CONSTRAINT linggan_opportunity_v2_decision_ineligible_reason_check,
    ADD CONSTRAINT linggan_opportunity_v2_decision_ineligible_reason_check CHECK (
        ineligible_reason IN (
            'cooling_down', 'guardrail_blocked', 'no_valid_angle',
            'no_live_voice', 'handed_to_reuse', 'below_threshold', 'no_readable_material'
        )
    );

CREATE INDEX opportunity_v2_decision_source_week
    ON linggan_opportunity_v2_decision (domain_ref, source_kind, source_ref, week DESC);

-- Extend WhyFacts validation to accept optional $.source metadata for multi-source provenance
-- without invalidating any existing comment_problem why_facts rows.
CREATE OR REPLACE FUNCTION linggan_opportunity_v2_valid_why_facts(facts jsonb) RETURNS boolean
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT jsonb_path_match(facts, $path$
        strict
        $.type() == "object" &&
        $.demand.type() == "object" &&
        ($.demand.recentNew.type() == "number" || $.demand.recentNew.type() == "null") &&
        ($.demand.total.type() == "number" || $.demand.total.type() == "null") &&
        $.gap.type() == "object" &&
        ($.gap.kind.type() == "null" || $.gap.kind == "unanswered" || $.gap.kind == "weakly_answered" ||
         $.gap.kind == "external_hit_adaptable" || $.gap.kind == "own_hit_reusable") &&
        ($.gap.externalCount.type() == "number" || $.gap.externalCount.type() == "null") &&
        ($.gap.externalTopLikes.type() == "number" || $.gap.externalTopLikes.type() == "null") &&
        ($.gap.ownCount.type() == "number" || $.gap.ownCount.type() == "null") &&
        ($.gap.ownTopReads.type() == "number" || $.gap.ownTopReads.type() == "null") &&
        $.feasible.type() == "object" &&
        ($.feasible.validAngles.type() == "number" || $.feasible.validAngles.type() == "null") &&
        $.feasible.anglesPending.type() == "boolean" &&
        ($.feasible.draft == "passed" || $.feasible.draft == "blocked" ||
         $.feasible.draft == "not_generated") &&
        $.rank.type() == "object" && $.rank.position.type() == "number" &&
        $.rank.quota.type() == "number" && $.rank.inQueue.type() == "boolean" &&
        ($.backfill.type() == "null" ||
         ($.backfill.type() == "object" &&
          $.backfill.replacedPickRef.type() == "string" && $.backfill.replacedProblem.type() == "string" &&
          $.backfill.replacedRank.type() == "number" &&
          ($.backfill.cause == "marked_wrong" || $.backfill.cause == "guardrail_blocked") &&
          ($.backfill.reason.type() == "null" || $.backfill.reason == "wrong_merge" ||
           $.backfill.reason == "not_target_audience" || $.backfill.reason == "angle_unfit" ||
           $.backfill.reason == "recently_done" || $.backfill.reason == "other") &&
          ($.backfill.note.type() == "string" || $.backfill.note.type() == "null")))
    $path$, '{}'::jsonb, true) IS TRUE
    AND (
        NOT (facts ? 'source')
        OR (
            jsonb_typeof(facts -> 'source') = 'object'
            AND jsonb_path_match(facts -> 'source', $src$
                strict
                ($.kind == "own_hit" || $.kind == "external_hit" ||
                 $.kind == "comment_problem" || $.kind == "manual_seed") &&
                $.sourceRef.type() == "string" &&
                ($.bucketRank.type() == "number" || $.bucketRank.type() == "null") &&
                ($.fallbackFrom.type() == "null" || $.fallbackFrom == "own_hit" ||
                 $.fallbackFrom == "external_hit" || $.fallbackFrom == "comment_problem") &&
                $.metrics.type() == "object"
            $src$, '{}'::jsonb, true) IS TRUE
        )
    )
$$;

-- Extend the domain/ownership trigger to:
-- 1) auto-fill source_ref from problem_ref on legacy comment_problem INSERTs that omit source_ref,
-- 2) enforce domain ownership across all 4 source kinds,
-- 3) preserve creation_idea_ref and creation_work_ref domain/member checks from 0281.
CREATE OR REPLACE FUNCTION linggan_opportunity_v2_check_domain_refs() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'linggan_opportunity_v2_snapshot' THEN
        IF EXISTS (
            SELECT 1 FROM linggan_comment_problem_definition p
            WHERE p.problem_ref = NEW.problem_ref AND p.domain_ref <> NEW.domain_ref
        ) THEN
            RAISE EXCEPTION 'opportunity problem belongs to a different domain' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;

    IF TG_TABLE_NAME = 'linggan_opportunity_v2_decision' THEN
        IF NEW.source_kind = 'comment_problem' AND NEW.source_ref IS NULL AND NEW.problem_ref IS NOT NULL THEN
            NEW.source_ref := NEW.problem_ref;
        END IF;

        IF NEW.source_kind = 'comment_problem' THEN
            IF EXISTS (
                SELECT 1 FROM linggan_comment_problem_definition p
                WHERE p.problem_ref = NEW.problem_ref AND p.domain_ref <> NEW.domain_ref
            ) THEN
                RAISE EXCEPTION 'opportunity problem belongs to a different domain' USING ERRCODE = '23514';
            END IF;
        ELSIF NEW.source_kind = 'own_hit' THEN
            IF NOT (
                (NEW.pick_ref IS NOT NULL AND EXISTS (
                    SELECT 1 FROM linggan_opportunity_v2_decision parent
                    WHERE parent.decision_ref = NEW.pick_ref
                      AND parent.domain_ref = NEW.domain_ref
                      AND parent.source_kind = 'own_hit'
                      AND parent.source_ref = NEW.source_ref
                ))
                OR EXISTS (
                    SELECT 1
                    FROM linggan_ops_publication p
                    LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
                    WHERE p.publication_ref = NEW.source_ref
                      AND coalesce(p.native_business_domain_ref, a.domain_ref) = NEW.domain_ref
                )
            ) THEN
                RAISE EXCEPTION 'opportunity own_hit publication not found in domain' USING ERRCODE = '23514';
            END IF;
        ELSIF NEW.source_kind = 'external_hit' THEN
            IF NOT EXISTS (
                SELECT 1
                FROM linggan_material_content mc
                JOIN linggan_material_domain_usage u ON u.content_public_ref = mc.public_ref
                WHERE mc.public_ref = NEW.source_ref
                  AND u.domain_ref = NEW.domain_ref
                  AND u.role = 'primary'
                  AND u.use_kind = 'domain_research'
            ) THEN
                RAISE EXCEPTION 'opportunity external_hit content not found in domain' USING ERRCODE = '23514';
            END IF;
        ELSIF NEW.source_kind = 'manual_seed' THEN
            IF NOT EXISTS (
                SELECT 1
                FROM linggan_topic_pool_manual_seed s
                WHERE s.seed_ref = NEW.source_ref
                  AND s.domain_ref = NEW.domain_ref
            ) THEN
                RAISE EXCEPTION 'opportunity manual_seed not found in domain' USING ERRCODE = '23514';
            END IF;
        END IF;

        IF EXISTS (
            SELECT 1 FROM linggan_creation_idea_box i
            WHERE i.idea_ref = NEW.creation_idea_ref AND i.domain_ref <> NEW.domain_ref
        ) THEN
            RAISE EXCEPTION 'opportunity creation idea belongs to a different domain' USING ERRCODE = '23514';
        END IF;
        IF NEW.creation_work_ref IS NOT NULL AND EXISTS (
            SELECT 1 FROM linggan_creation_work w
            WHERE w.work_ref = NEW.creation_work_ref
              AND (w.domain_ref <> NEW.domain_ref
                   OR w.created_by_member_ref IS DISTINCT FROM NEW.actor_member_ref)
        ) THEN
            RAISE EXCEPTION 'opportunity creation work belongs to a different domain or member' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;

-- Append source_kind and source_ref to pick_state and correction_state views without breaking
-- existing column positions.
CREATE OR REPLACE VIEW linggan_opportunity_v2_pick_state AS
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
       returned.is_returned,
       p.source_kind,
       p.source_ref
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

CREATE OR REPLACE VIEW linggan_opportunity_v2_correction_state AS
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
       ) AS backfill_committed,
       c.source_kind,
       c.source_ref,
       child.source_kind AS backfill_source_kind,
       child.source_ref AS backfill_source_ref
FROM linggan_opportunity_v2_decision c
LEFT JOIN linggan_opportunity_v2_pick_state origin ON origin.pick_ref=c.pick_ref
LEFT JOIN LATERAL (
    SELECT p.pick_ref,p.problem_ref,p.owner_ref,p.is_published,p.source_kind,p.source_ref
    FROM linggan_opportunity_v2_pick_state p WHERE p.backfill AND p.backfill_correction_ref=c.decision_ref
    ORDER BY p.pick_ref LIMIT 1
) child ON true
WHERE c.result='corrected';

-- Multi-source available queue: preserve comment_problem alias resolution and add source-specific
-- live-eligibility & withdrawal checks for own_hit, external_hit, and manual_seed.
CREATE OR REPLACE VIEW linggan_opportunity_v2_available_queue AS
SELECT DISTINCT ON (q.domain_ref, q.week, q.source_kind, coalesce(r.current_ref, q.source_ref))
       q.domain_ref,
       q.week,
       q.problem_ref,
       coalesce(r.current_ref, q.source_ref) AS current_ref,
       q.decision_ref,
       q.rank_position,
       q.source_kind,
       q.source_ref
FROM linggan_opportunity_v2_decision q
LEFT JOIN linggan_comment_problem_resolution r
  ON q.source_kind = 'comment_problem' AND r.problem_ref = q.problem_ref
WHERE q.result = 'queued'
  AND (
      CASE q.source_kind
          WHEN 'comment_problem' THEN
              (q.week <> date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date
               OR EXISTS (
                   SELECT 1 FROM linggan_opportunity_v2_current_problem eligible
                   WHERE eligible.domain_ref = q.domain_ref AND eligible.problem_ref = r.current_ref
               ))
              AND NOT EXISTS (
                  SELECT 1 FROM linggan_comment_problem_withdrawn_source w
                  WHERE w.problem_ref IN (q.problem_ref, r.current_ref)
              )
          WHEN 'own_hit' THEN
              EXISTS (
                  SELECT 1
                  FROM linggan_ops_publication pub
                  LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                  WHERE pub.publication_ref = q.source_ref
                    AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = q.domain_ref
                    AND pub.merged_into_ref IS NULL
                    AND pub.missing_since_batch_ref IS NULL
                    AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                    AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
              )
          WHEN 'external_hit' THEN
              NOT EXISTS (
                  SELECT 1
                  FROM collection_material_retirement ret
                  WHERE ret.content_public_ref = q.source_ref
                    AND NOT EXISTS (
                        SELECT 1 FROM linggan_material_content_detail d
                        WHERE d.content_public_ref = q.source_ref
                          AND d.created_at > ret.decided_at
                    )
              )
          WHEN 'manual_seed' THEN
              NOT EXISTS (
                  SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal w
                  WHERE w.seed_ref = q.source_ref
              )
          ELSE false
      END
  )
  AND NOT EXISTS (
      SELECT 1
      FROM linggan_opportunity_v2_pick_state p
      LEFT JOIN linggan_comment_problem_resolution prior
        ON p.source_kind = 'comment_problem' AND prior.problem_ref = p.problem_ref
      WHERE p.domain_ref = q.domain_ref
        AND p.week = q.week
        AND p.source_kind = q.source_kind
        AND coalesce(prior.current_ref, p.source_ref) = coalesce(r.current_ref, q.source_ref)
        AND NOT p.is_returned
  )
ORDER BY q.domain_ref, q.week, q.source_kind, coalesce(r.current_ref, q.source_ref), q.rank_position, q.decision_ref;
