WITH week_decisions AS MATERIALIZED (
    SELECT d.*, r.current_ref,
           CASE WHEN w.problem_ref IS NOT NULL OR target.problem_ref IS NOT NULL THEN $5 ELSE p.label END AS label,
           w.problem_ref IS NOT NULL OR target.problem_ref IS NOT NULL AS restricted,
           CASE WHEN $4 THEN s.rank_position ELSE d.rank_position END AS current_rank,
           CASE WHEN $4 THEN s.total ELSE (d.why_facts #>> '{demand,total}')::bigint END AS total,
           CASE WHEN $4 THEN s.recent_new ELSE (d.why_facts #>> '{demand,recentNew}')::bigint END AS recent,
           CASE WHEN $4 THEN s.works ELSE d.works END AS display_works,
           CASE WHEN $4 THEN s.kind ELSE d.why_facts #>> '{gap,kind}' END AS kind,
           s.external_count,s.external_top_likes,s.own_count,s.own_top_reads,
           s.valid_angles,s.angles_pending,s.draft_status,
           idea.anchor_work_ref,life.status,life.owner_ref,life.owner_name,life.correction_ref,
           life.correction_reason AS active_correction_reason,life.correction_withdrew,
           life.backfill,life.backfill_correction_ref,life.is_returned,
           claims.owners,claims.claimed_by_me,claims.viewer_work_ref
    FROM linggan_opportunity_v2_decision d
    JOIN linggan_comment_problem_resolution r USING(problem_ref)
    JOIN linggan_comment_problem_definition p ON p.problem_ref=r.current_ref
    LEFT JOIN linggan_comment_problem_withdrawn_source w ON w.problem_ref=d.problem_ref
    LEFT JOIN linggan_comment_problem_withdrawn_source target ON target.problem_ref=r.current_ref
    LEFT JOIN linggan_opportunity_v2_snapshot s
      ON $4 AND w.problem_ref IS NULL AND target.problem_ref IS NULL
     AND s.problem_ref=r.current_ref AND s.domain_ref=d.domain_ref
    LEFT JOIN linggan_creation_idea_box idea ON idea.idea_ref=d.creation_idea_ref
    LEFT JOIN linggan_opportunity_v2_pick_state life ON life.pick_ref=d.decision_ref
    LEFT JOIN LATERAL (
        SELECT coalesce(
                   jsonb_agg(
                       jsonb_build_object('memberRef',c.actor_member_ref,'displayName',m.display_name)
                       ORDER BY c.decided_at,c.decision_ref
                   ),
                   '[]'::jsonb
               ) AS owners,
               coalesce(bool_or($8::uuid IS NOT NULL AND c.actor_member_ref=$8::uuid),false) AS claimed_by_me,
               (array_agg(c.creation_work_ref ORDER BY c.decided_at,c.decision_ref)
                FILTER (WHERE $8::uuid IS NOT NULL AND c.actor_member_ref=$8::uuid AND c.creation_work_ref IS NOT NULL))[1] AS viewer_work_ref
        FROM linggan_opportunity_v2_decision c
        JOIN linggan_ops_member m ON m.member_ref=c.actor_member_ref
        WHERE c.pick_ref=d.decision_ref AND c.result='claimed'
    ) claims ON true
    WHERE d.domain_ref=$1 AND d.week=$2::date AND ($3::uuid IS NULL OR (r.current_ref=$3 AND w.problem_ref IS NULL AND target.problem_ref IS NULL))
      AND d.result IN ('picked','backfilled','queued','ineligible','cooling_down')
), picks AS (
    SELECT d.*, jsonb_build_object(
        'pickRef',d.decision_ref,'problemRef',CASE WHEN d.restricted THEN d.problem_ref ELSE d.current_ref END,'problem',d.label,
        'rank',CASE WHEN d.restricted THEN NULL ELSE d.current_rank END,
        'total',CASE WHEN d.restricted THEN NULL ELSE d.total END,
        'recentNew',CASE WHEN d.restricted THEN NULL ELSE d.recent END,
        'works',CASE WHEN d.restricted THEN NULL ELSE d.display_works END,
        'kind',CASE WHEN d.restricted THEN NULL ELSE d.kind END,
        'status',d.status,
        'owner',CASE WHEN d.owner_ref IS NOT NULL THEN jsonb_build_object('memberRef',d.owner_ref,'displayName',d.owner_name) END,
        'owners',d.owners,
        'claimedByMe',d.claimed_by_me,
        'backfill',d.backfill,
        'correction',CASE WHEN d.correction_ref IS NOT NULL AND NOT d.correction_withdrew THEN jsonb_build_object(
            'decisionRef',d.correction_ref,'kind','recorded_wrong','reason',d.active_correction_reason,'undoable',true) END,
        'reads',NULL,'sampleSmall',CASE WHEN d.restricted THEN NULL ELSE d.total < $6::bigint END,
        'lastPickedWeek',to_char((
            SELECT max(previous.week)
            FROM linggan_opportunity_v2_decision previous
            JOIN linggan_comment_problem_resolution prior ON prior.problem_ref=previous.problem_ref
            WHERE previous.domain_ref=d.domain_ref AND prior.current_ref=d.current_ref
              AND previous.result IN ('picked','backfilled') AND previous.week<d.week
        ),'YYYY-MM-DD'),
        'draft',CASE WHEN NOT d.restricted AND d.status<>'withdrawn' AND d.creation_idea_ref IS NOT NULL THEN
            jsonb_build_object('creationIdeaRef',d.creation_idea_ref,'creationWorkRef',coalesce(d.viewer_work_ref,d.anchor_work_ref)) END,
        'why',jsonb_build_object(
            'demand',jsonb_build_object('total',CASE WHEN NOT d.restricted THEN d.total END,
                                        'recentNew',CASE WHEN NOT d.restricted THEN d.recent END),
            'gap',jsonb_build_object(
                'kind',CASE WHEN NOT d.restricted THEN d.kind END,
                'externalCount',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 THEN to_jsonb(d.external_count) ELSE d.why_facts #> '{gap,externalCount}' END END,
                'externalTopLikes',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 THEN to_jsonb(d.external_top_likes) ELSE d.why_facts #> '{gap,externalTopLikes}' END END,
                'ownCount',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 THEN to_jsonb(d.own_count) ELSE d.why_facts #> '{gap,ownCount}' END END,
                'ownTopReads',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 THEN to_jsonb(d.own_top_reads) ELSE d.why_facts #> '{gap,ownTopReads}' END END
            ),
            'feasible',jsonb_build_object(
                'validAngles',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 THEN to_jsonb(d.valid_angles) ELSE d.why_facts #> '{feasible,validAngles}' END END,
                'anglesPending',CASE WHEN d.restricted THEN true WHEN $4 THEN coalesce(d.angles_pending,true)
                    ELSE (d.why_facts #>> '{feasible,anglesPending}')::boolean END,
                'draft',CASE WHEN d.restricted THEN 'not_generated' WHEN $4 THEN coalesce(d.draft_status,'not_generated')
                    ELSE d.why_facts #>> '{feasible,draft}' END
            ),
            'rank',jsonb_build_object('position',CASE WHEN NOT d.restricted THEN d.current_rank END,
                    'quota',(d.why_facts #>> '{rank,quota}')::int,
                    'inQueue',CASE WHEN NOT d.restricted AND NOT $4 THEN (d.why_facts #>> '{rank,inQueue}')::boolean ELSE false END),
            'backfill',CASE WHEN d.backfill AND NOT d.restricted THEN jsonb_build_object(
                 'replacedPickRef',d.why_facts #> '{backfill,replacedPickRef}',
                 'replacedProblem',CASE WHEN replaced_hidden.problem_ref IS NOT NULL THEN $5
                                        ELSE coalesce(replaced_definition.label,$5) END,
                 'replacedRank',d.why_facts #> '{backfill,replacedRank}',
                 'cause',d.why_facts #> '{backfill,cause}',
                 'reason',d.why_facts #> '{backfill,reason}',
                 'note',CASE WHEN replaced_hidden.problem_ref IS NULL THEN d.why_facts #> '{backfill,note}' END) END
        )
    ) || CASE WHEN d.restricted THEN '{"actions":[]}'::jsonb ELSE jsonb_build_object(
        'actions',CASE
           WHEN d.status='withdrawn' THEN '[]'::jsonb
           WHEN d.correction_ref IS NOT NULL AND NOT d.correction_withdrew THEN '["undo"]'::jsonb
           WHEN d.status='published' THEN '["record_wrong"]'::jsonb
           WHEN (d.claimed_by_me OR ($8::uuid IS NULL AND d.status='writing')) AND d.creation_idea_ref IS NOT NULL THEN '["open_draft","mark_wrong"]'::jsonb
           WHEN d.claimed_by_me OR ($8::uuid IS NULL AND d.status='writing') THEN '["mark_wrong"]'::jsonb
           ELSE '["claim","mark_wrong"]'::jsonb
        END
    ) END AS payload
    FROM week_decisions d
    LEFT JOIN linggan_opportunity_v2_decision parent_correction ON parent_correction.decision_ref=d.backfill_correction_ref
    LEFT JOIN linggan_comment_problem_resolution replaced ON replaced.problem_ref=parent_correction.problem_ref

    LEFT JOIN linggan_comment_problem_definition replaced_definition
        ON replaced_definition.problem_ref::text=coalesce(d.why_facts #>> '{backfill,replacedProblemRef}',replaced.current_ref::text)
    LEFT JOIN LATERAL (
        SELECT w.problem_ref FROM linggan_comment_problem_withdrawn_source w
        WHERE w.problem_ref IN (replaced.problem_ref,replaced.current_ref,replaced_definition.problem_ref) LIMIT 1
    ) replaced_hidden ON true
    WHERE d.result IN ('picked','backfilled')
      AND ($7::uuid IS NULL OR d.decision_ref=$7)
      AND (d.status<>'withdrawn' OR $7::uuid IS NOT NULL
           OR ($3::uuid IS NOT NULL AND NOT d.is_returned))
), queue AS (
    SELECT d.*, row_number() OVER (ORDER BY d.rank_position,d.problem_ref,d.decision_ref) AS queue_position
    FROM week_decisions d JOIN linggan_opportunity_v2_available_queue q USING(decision_ref)
), handled AS (
    SELECT event.decision_ref,event.decided_at, event.rank_position, event.correction_reason,
           CASE
               WHEN event.result='undone' THEN 'undone'
               WHEN event.result='backfilled' THEN 'backfilled'
               WHEN event.result='withdrawn' THEN 'guardrail_blocked'
               WHEN c.withdrew THEN 'marked_wrong'
               ELSE 'recorded_wrong'
           END AS event_kind,
           CASE WHEN hidden.problem_ref IS NULL THEN p.label ELSE $5 END AS label,
           CASE WHEN child_hidden.problem_ref IS NULL THEN child.label ELSE $5 END AS backfill_label,
           CASE WHEN event.actor_type='system' THEN jsonb_build_object('type','system')
                ELSE jsonb_build_object('type','human','memberRef',event.actor_member_ref,'displayName',actor.display_name)
           END AS actor,
           c.backfill_ref AS backfill_decision_ref,
           coalesce(c.active AND (NOT c.withdrew OR NOT c.backfill_committed),false) AS undoable
    FROM linggan_opportunity_v2_decision event
    JOIN linggan_comment_problem_resolution r ON r.problem_ref=event.problem_ref
    JOIN linggan_comment_problem_definition p ON p.problem_ref=r.current_ref
    LEFT JOIN linggan_ops_member actor ON actor.member_ref=event.actor_member_ref
    LEFT JOIN linggan_opportunity_v2_correction_state c ON c.decision_ref=event.decision_ref
    LEFT JOIN linggan_comment_problem_resolution repl ON repl.problem_ref=c.backfill_problem_ref
    LEFT JOIN linggan_comment_problem_definition child ON child.problem_ref=repl.current_ref
    LEFT JOIN LATERAL (
        SELECT w.problem_ref FROM linggan_comment_problem_withdrawn_source w
        WHERE w.problem_ref IN (r.problem_ref,r.current_ref) LIMIT 1
    ) hidden ON true
    LEFT JOIN LATERAL (
        SELECT w.problem_ref FROM linggan_comment_problem_withdrawn_source w
        WHERE w.problem_ref IN (repl.problem_ref,repl.current_ref) LIMIT 1
    ) child_hidden ON true
    WHERE $7::uuid IS NULL AND event.domain_ref=$1 AND event.week=$2::date
      AND (event.result IN ('corrected','undone','backfilled')
           OR (event.result='withdrawn' AND event.ineligible_reason='guardrail_blocked'))
), ineligible AS (
    SELECT problem_ref, current_ref, label, ineligible_reason,ineligible_until
    FROM week_decisions WHERE result IN ('ineligible','cooling_down') AND NOT restricted
)
SELECT jsonb_build_object(
    'picks',coalesce((SELECT jsonb_agg(payload ORDER BY (status='withdrawn'),rank_position,problem_ref,decision_ref) FROM picks),'[]'::jsonb),
    'queue',coalesce((SELECT jsonb_agg(jsonb_build_object('problemRef',current_ref,'problem',label,
                         'rank',rank_position,'total',total,'recentNew',recent,'nextBackfill',queue_position=1)
                       ORDER BY queue_position) FROM queue),'[]'::jsonb),
    'ineligible',coalesce((SELECT jsonb_agg(jsonb_build_object('problemRef',current_ref,'problem',label,
                             'reason',ineligible_reason,'until',to_char(ineligible_until,'YYYY-MM-DD')) ORDER BY problem_ref)
                           FROM (SELECT * FROM ineligible ORDER BY problem_ref LIMIT 200) page),'[]'::jsonb),
    'ineligibleTotal',(SELECT count(*) FROM ineligible),
    'handled',coalesce((SELECT jsonb_agg(jsonb_build_object(
        'decisionRef',decision_ref,'at',(to_jsonb(decided_at AT TIME ZONE 'UTC') #>> '{}') || 'Z',
        'kind',event_kind,'problem',label,'rank',rank_position,'actor',actor,
        'backfillProblem',backfill_label,'backfillDecisionRef',backfill_decision_ref,
        'reason',correction_reason,'undoable',undoable)
        ORDER BY decided_at,decision_ref) FROM handled),'[]'::jsonb),
    'validPicks',(SELECT count(*) FROM picks WHERE status<>'withdrawn'),
    'claimed',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND owner_ref IS NOT NULL),
    'backfills',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND backfill),
    'shortfall',(SELECT count(*) FROM linggan_opportunity_v2_correction_state c
                 WHERE c.domain_ref=$1 AND c.week=$2::date AND c.active AND c.withdrew
                   AND c.backfill_ref IS NULL AND EXISTS(
                     SELECT 1 FROM linggan_opportunity_v2_decision e
                     WHERE e.decision_ref=c.decision_ref AND e.matched_rule='marked_wrong_shortfall'))
)
