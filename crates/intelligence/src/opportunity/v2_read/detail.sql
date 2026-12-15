WITH selected AS (
    SELECT policy_version,quota FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$5::date
), voices AS (
    SELECT v.ordinal, jsonb_build_object(
        'commentRef',jsonb_build_object('contentRef',v.content_ref,'commentExternalId',v.comment_external_id),
        'text',material.body_text,'likes',CASE WHEN NOT v.tombstone THEN c.likes END,
        'commentedOn',to_char(c.commented_at AT TIME ZONE 'Asia/Shanghai','YYYY-MM-DD'),'timeBasis',c.time_basis,
        'work',jsonb_build_object('workRef',v.content_ref,'title',title.title),'tombstone',v.tombstone
    ) AS voice
    FROM linggan_opportunity_v2_snapshot_voice v
    LEFT JOIN linggan_material_comment material ON material.material_ref=v.readable_ref
    LEFT JOIN linggan_opportunity_v2_page_comment c
      ON c.problem_ref=v.problem_ref AND c.content_ref=v.content_ref AND c.comment_external_id=v.comment_external_id
     AND c.snapshot_ref=$3
    LEFT JOIN LATERAL (
      SELECT d.title FROM linggan_material_content_detail d
      WHERE d.content_public_ref=v.content_ref AND d.created_at<=$4::timestamptz
      ORDER BY d.created_at DESC,d.material_ref DESC LIMIT 1
    ) title ON true
    WHERE v.domain_ref=$1 AND v.problem_ref=$2
), history AS (
    SELECT d.week,d.decision_ref,life.status,life.published_reads,
           coalesce((SELECT jsonb_agg(jsonb_build_object(
                     'decisionRef',c.decision_ref,
                     'kind',CASE WHEN c.withdrew THEN 'marked_wrong' ELSE 'recorded_wrong' END,
                     'reason',c.correction_reason,'undone',NOT c.active,
                     'at',(to_jsonb(event.decided_at AT TIME ZONE 'UTC') #>> '{}') || 'Z')
                     ORDER BY event.decided_at,event.decision_ref)
                    FROM linggan_opportunity_v2_correction_state c
                    JOIN linggan_opportunity_v2_decision event ON event.decision_ref=c.decision_ref
                    WHERE c.pick_ref=d.decision_ref),'[]'::jsonb) AS corrections
    FROM linggan_opportunity_v2_decision d
    JOIN linggan_comment_problem_resolution r USING(problem_ref)
    JOIN linggan_opportunity_v2_pick_state life ON life.pick_ref=d.decision_ref
    WHERE d.domain_ref=$1 AND r.current_ref=$2 AND NOT life.is_returned
      AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source w WHERE w.problem_ref=d.problem_ref)
)
SELECT coalesce(selected.policy_version,$7) AS policy_version,
       coalesce(selected.quota,$6) AS quota,
       s.kind, s.total < $8::bigint AS sample_small,
       jsonb_build_object('total',s.total,'recentNew',s.recent_new,'works',s.works,'externalAnswers',s.external_count) AS readouts,
       jsonb_build_object(
         'demand',jsonb_build_object('recentNew',s.recent_new,'total',s.total),
         'gap',jsonb_build_object('kind',s.kind,'externalCount',s.external_count,'externalTopLikes',s.external_top_likes,
                                  'ownCount',s.own_count,'ownTopReads',s.own_top_reads),
         'feasible',jsonb_build_object('validAngles',s.valid_angles,'anglesPending',s.angles_pending,'draft',s.draft_status),
         'rank',jsonb_build_object('position',s.rank_position,'quota',coalesce(selected.quota,$6),
                'inQueue',EXISTS (SELECT 1 FROM linggan_opportunity_v2_available_queue q
                     WHERE q.domain_ref=$1 AND q.week=$5::date AND q.current_ref=$2)),
         'backfill',NULL
       ) AS why,
       coalesce((SELECT jsonb_agg(voice ORDER BY ordinal) FROM voices),'[]'::jsonb) AS voices,
       coalesce((SELECT jsonb_agg(jsonb_build_object('week',to_char(week,'YYYY-MM-DD'),
                 'weekLabel','第 ' || extract(week FROM week)::int || ' 周',
                 'pickRef',decision_ref,'status',status,'reads',CASE WHEN status IN ('published','hit','miss') THEN published_reads END,'corrections',corrections) ORDER BY week DESC,decision_ref) FROM history),'[]'::jsonb) AS history
FROM linggan_opportunity_v2_snapshot s LEFT JOIN selected ON true
WHERE s.domain_ref=$1 AND s.problem_ref=$2 AND s.snapshot_ref=$3
