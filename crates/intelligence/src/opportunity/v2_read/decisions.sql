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
           idea.anchor_work_ref
    FROM linggan_opportunity_v2_decision d
    JOIN linggan_comment_problem_resolution r USING(problem_ref)
    JOIN linggan_comment_problem_definition p ON p.problem_ref=r.current_ref
    LEFT JOIN linggan_comment_problem_withdrawn_source w ON w.problem_ref=d.problem_ref
    LEFT JOIN linggan_comment_problem_withdrawn_source target ON target.problem_ref=r.current_ref
    LEFT JOIN linggan_opportunity_v2_snapshot s
      ON $4 AND w.problem_ref IS NULL AND target.problem_ref IS NULL
     AND s.problem_ref=r.current_ref AND s.domain_ref=d.domain_ref
    LEFT JOIN linggan_creation_idea_box idea ON idea.idea_ref=d.creation_idea_ref
    WHERE d.domain_ref=$1 AND d.week=$2::date AND ($3::uuid IS NULL OR (r.current_ref=$3 AND w.problem_ref IS NULL AND target.problem_ref IS NULL))
      AND d.result IN ('picked','queued','ineligible','cooling_down')
), picks AS (
    SELECT d.*, jsonb_build_object(
        'pickRef',d.decision_ref,'problemRef',CASE WHEN d.restricted THEN d.problem_ref ELSE d.current_ref END,'problem',d.label,
        'rank',CASE WHEN d.restricted THEN NULL ELSE d.current_rank END,
        'total',CASE WHEN d.restricted THEN NULL ELSE d.total END,
        'recentNew',CASE WHEN d.restricted THEN NULL ELSE d.recent END,
        'works',CASE WHEN d.restricted THEN NULL ELSE d.display_works END,
        'kind',CASE WHEN d.restricted THEN NULL ELSE d.kind END,
        'reads',NULL,'sampleSmall',CASE WHEN d.restricted THEN NULL ELSE d.total < $6::bigint END,
        'lastPickedWeek',to_char((
            SELECT max(previous.week)
            FROM linggan_opportunity_v2_decision previous
            JOIN linggan_comment_problem_resolution prior ON prior.problem_ref=previous.problem_ref
            WHERE previous.domain_ref=d.domain_ref AND prior.current_ref=d.current_ref
              AND previous.result IN ('picked','backfilled') AND previous.week<d.week
        ),'YYYY-MM-DD'),
        'draft',CASE WHEN NOT d.restricted AND d.creation_idea_ref IS NOT NULL THEN
            jsonb_build_object('creationIdeaRef',d.creation_idea_ref,'creationWorkRef',d.anchor_work_ref) END,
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
            'backfill',NULL
        )
    ) AS payload
    FROM week_decisions d WHERE result='picked'
), ineligible AS (
    SELECT problem_ref, current_ref, label, ineligible_reason,ineligible_until
    FROM week_decisions WHERE result IN ('ineligible','cooling_down') AND NOT restricted
)
SELECT jsonb_build_object(
    'picks',coalesce((SELECT jsonb_agg(payload ORDER BY rank_position,problem_ref,decision_ref) FROM picks),'[]'::jsonb),
    'queue',coalesce((SELECT jsonb_agg(jsonb_build_object('problemRef',current_ref,'problem',label,
                        'rank',rank_position,'total',total,'recentNew',recent) ORDER BY rank_position,problem_ref)
                       FROM week_decisions WHERE result='queued' AND NOT restricted),'[]'::jsonb),
    'ineligible',coalesce((SELECT jsonb_agg(jsonb_build_object('problemRef',current_ref,'problem',label,
                             'reason',ineligible_reason,'until',to_char(ineligible_until,'YYYY-MM-DD')) ORDER BY problem_ref)
                           FROM (SELECT * FROM ineligible ORDER BY problem_ref LIMIT 200) page),'[]'::jsonb),
    'ineligibleTotal',(SELECT count(*) FROM ineligible)
)
