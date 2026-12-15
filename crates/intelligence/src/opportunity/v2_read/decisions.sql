WITH withdrawn_problems AS MATERIALIZED (
    SELECT DISTINCT problem_ref FROM linggan_comment_problem_withdrawn_source
), week_multi AS MATERIALIZED (
    SELECT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_decision d
        WHERE d.domain_ref=$1 AND d.week=$2::date AND d.source_kind<>'comment_problem'
    ) AS has_multi
), week_decisions AS MATERIALIZED (
    SELECT d.*,
           coalesce(r.current_ref, d.source_ref) AS current_ref,
           CASE
               WHEN (
                   CASE d.source_kind
                       WHEN 'comment_problem' THEN (w.problem_ref IS NOT NULL OR target.problem_ref IS NOT NULL)
                       WHEN 'own_hit' THEN coalesce(own_hit_src.restricted, true)
                       WHEN 'external_hit' THEN coalesce(ext_hit_src.restricted, false)
                       WHEN 'manual_seed' THEN coalesce(manual_src.restricted, true)
                       ELSE true
                   END
               ) THEN $5
               WHEN d.source_kind='comment_problem' THEN coalesce(p.label, $5)
               WHEN d.source_kind='own_hit' THEN coalesce(own_hit_src.title, '我方爆款作品')
               WHEN d.source_kind='external_hit' THEN coalesce(ext_hit_src.title, '外部爆款作品')
               WHEN d.source_kind='manual_seed' THEN coalesce(manual_src.title, '人工加塞选题')
               ELSE $5
           END AS label,
           CASE d.source_kind
               WHEN 'comment_problem' THEN (w.problem_ref IS NOT NULL OR target.problem_ref IS NOT NULL)
               WHEN 'own_hit' THEN coalesce(own_hit_src.restricted, true)
               WHEN 'external_hit' THEN coalesce(ext_hit_src.restricted, false)
               WHEN 'manual_seed' THEN coalesce(manual_src.restricted, true)
               ELSE true
           END AS restricted,
           CASE WHEN $4 AND d.source_kind='comment_problem' AND NOT (SELECT has_multi FROM week_multi)
                THEN s.rank_position ELSE d.rank_position END AS current_rank,
           CASE WHEN d.source_kind='comment_problem' THEN
                CASE WHEN $4 THEN s.total ELSE (d.why_facts #>> '{demand,total}')::bigint END END AS total,
           CASE WHEN d.source_kind='comment_problem' THEN
                CASE WHEN $4 THEN s.recent_new ELSE (d.why_facts #>> '{demand,recentNew}')::bigint END END AS recent,
           CASE WHEN d.source_kind='comment_problem' THEN
                CASE WHEN $4 THEN s.works ELSE d.works END END AS display_works,
           CASE WHEN d.source_kind='comment_problem' THEN
                CASE WHEN $4 THEN s.kind ELSE d.why_facts #>> '{gap,kind}' END
                ELSE d.why_facts #>> '{gap,kind}' END AS kind,
           s.external_count,s.external_top_likes,s.own_count,s.own_top_reads,
           s.valid_angles,s.angles_pending,s.draft_status,
           CASE
               WHEN $4 AND d.source_kind='own_hit' THEN
                   jsonb_set(
                       coalesce(cand.metrics, d.why_facts #> '{source,metrics}', '{}'::jsonb),
                       '{views}',
                       coalesce(to_jsonb(own_hit_src.live_views), 'null'::jsonb),
                       true
                   )
               WHEN $4 AND d.source_kind<>'comment_problem' AND cand.metrics IS NOT NULL THEN cand.metrics
               ELSE d.why_facts #> '{source,metrics}'
           END AS source_meta,
           own_hit_src.live_views AS own_live_views,
           d.why_facts #>> '{source,fallbackFrom}' AS fallback_from,
           idea.anchor_work_ref,life.status,life.owner_ref,life.owner_name,life.correction_ref,
           life.correction_reason AS active_correction_reason,life.correction_withdrew,
           life.backfill,life.backfill_correction_ref,life.is_returned,life.published_reads,
           claims.owners,claims.claimed_by_me,claims.viewer_work_ref
    FROM linggan_opportunity_v2_decision d
    LEFT JOIN linggan_comment_problem_resolution r
      ON d.source_kind='comment_problem' AND r.problem_ref=d.problem_ref
    LEFT JOIN linggan_comment_problem_definition p
      ON d.source_kind='comment_problem' AND p.problem_ref=r.current_ref
    LEFT JOIN withdrawn_problems w
      ON d.source_kind='comment_problem' AND w.problem_ref=d.problem_ref
    LEFT JOIN withdrawn_problems target
      ON d.source_kind='comment_problem' AND target.problem_ref=r.current_ref
    LEFT JOIN linggan_opportunity_v2_snapshot s
      ON $4 AND d.source_kind='comment_problem' AND w.problem_ref IS NULL AND target.problem_ref IS NULL
     AND s.problem_ref=r.current_ref AND s.domain_ref=d.domain_ref
    LEFT JOIN linggan_topic_pool_candidate cand
      ON $4 AND d.source_kind<>'comment_problem'
     AND cand.domain_ref=d.domain_ref AND cand.source_kind=d.source_kind AND cand.source_ref=d.source_ref
    LEFT JOIN LATERAL (
        SELECT nullif(btrim(
                   CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                        ELSE adopted_title.value_text END
               ), '') AS title,
               CASE WHEN lv.report_kind = 'value' THEN lv.view_count END AS live_views,
               NOT (
                   coalesce(pub.native_business_domain_ref, acc.domain_ref) = d.domain_ref
                   AND pub.merged_into_ref IS NULL
                   AND pub.missing_since_batch_ref IS NULL
                   AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                   AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
               ) AS restricted
        FROM linggan_ops_publication pub
        LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
        LEFT JOIN linggan_ops_publication_operator_current edit ON edit.publication_ref = pub.publication_ref
        LEFT JOIN LATERAL (
            SELECT r.report_kind, r.view_count
            FROM linggan_ops_view_report r
            WHERE r.publication_ref = pub.publication_ref
            ORDER BY r.report_sequence DESC
            LIMIT 1
        ) lv ON true
        LEFT JOIN LATERAL (
            SELECT CASE WHEN fa.disposition = 'adopted' THEN fa.value_text END AS value_text
            FROM linggan_ops_publication_field_adoption fa
            WHERE fa.publication_ref = pub.publication_ref
              AND fa.field_name = 'title'
              AND (fa.publication_version IS NOT DISTINCT FROM pub.native_version OR fa.source_kind = 'native_registration')
            ORDER BY (fa.publication_version IS NOT DISTINCT FROM pub.native_version) DESC,
                     fa.observed_at::timestamptz DESC, fa.created_at DESC, fa.adoption_ref DESC
            LIMIT 1
        ) adopted_title ON true
        WHERE d.source_kind = 'own_hit' AND pub.publication_ref = d.source_ref
    ) own_hit_src ON true
    LEFT JOIN LATERAL (
        SELECT coalesce(nullif(btrim(dt.title), ''), nullif(left(btrim(dt.body_text), 80), ''), '外部爆款作品') AS title,
               EXISTS (
                   SELECT 1 FROM collection_material_retirement ret
                   WHERE ret.content_public_ref = d.source_ref
                     AND (dt.created_at IS NULL OR ret.decided_at >= dt.created_at)
               ) AS restricted
        FROM (SELECT 1 WHERE d.source_kind = 'external_hit') _anchor
        LEFT JOIN LATERAL (
            SELECT title, body_text, created_at
            FROM linggan_material_content_detail
            WHERE content_public_ref = d.source_ref
            ORDER BY created_at DESC, material_ref DESC
            LIMIT 1
        ) dt ON true
    ) ext_hit_src ON true
    LEFT JOIN LATERAL (
        SELECT ms.title,
               EXISTS (
                   SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal mw
                   WHERE mw.seed_ref = ms.seed_ref
               ) AS restricted
        FROM linggan_topic_pool_manual_seed ms
        WHERE d.source_kind = 'manual_seed' AND ms.seed_ref = d.source_ref
    ) manual_src ON true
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
    WHERE d.domain_ref=$1 AND d.week=$2::date
      AND ($3::uuid IS NULL OR (
          d.source_kind='comment_problem' AND r.current_ref=$3
          AND w.problem_ref IS NULL AND target.problem_ref IS NULL
      ))
      AND d.result IN ('picked','backfilled','queued','ineligible','cooling_down')
), picks AS (
    SELECT d.*, jsonb_build_object(
        'pickRef',d.decision_ref,
        'sourceKind',d.source_kind,
        'sourceRef',CASE WHEN d.restricted THEN d.source_ref ELSE d.current_ref END,
        'sourceMeta',CASE WHEN d.restricted THEN NULL
                          WHEN d.matched_rule='manual_seed_extra' THEN d.source_meta || '{"extraSeat":true}'::jsonb
                          ELSE d.source_meta END,
        'fallbackFrom',CASE WHEN d.restricted THEN NULL ELSE d.fallback_from END,
        'problemRef',CASE WHEN d.restricted THEN coalesce(d.problem_ref, d.source_ref) ELSE d.current_ref END,
        'problem',d.label,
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
        'reads',CASE WHEN NOT d.restricted AND d.status IN ('published','hit','miss') THEN d.published_reads
                     WHEN NOT d.restricted AND d.source_kind='own_hit'
                     THEN CASE WHEN $4 THEN d.own_live_views ELSE (d.source_meta->>'views')::bigint END END,
        'sampleSmall',CASE WHEN d.restricted OR d.source_kind<>'comment_problem' THEN NULL ELSE d.total < $6::bigint END,
        'lastPickedWeek',to_char((
            SELECT max(previous.week)
            FROM linggan_opportunity_v2_decision previous
            LEFT JOIN linggan_comment_problem_resolution prior
              ON previous.source_kind='comment_problem' AND prior.problem_ref=previous.problem_ref
            WHERE previous.domain_ref=d.domain_ref
              AND previous.result IN ('picked','backfilled')
              AND previous.source_kind=d.source_kind
              AND coalesce(prior.current_ref, previous.source_ref)=d.current_ref
              AND previous.week<d.week
              AND NOT (
                  previous.result='backfilled'
                  AND EXISTS (
                      SELECT 1
                      FROM linggan_opportunity_v2_backfill_lineage l
                      JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref=l.correction_ref
                      WHERE u.result='undone' AND l.pick_ref=previous.decision_ref
                  )
              )
        ),'YYYY-MM-DD'),
        'draft',CASE WHEN NOT d.restricted AND d.status<>'withdrawn' AND d.creation_idea_ref IS NOT NULL THEN
            jsonb_build_object('creationIdeaRef',d.creation_idea_ref,'creationWorkRef',coalesce(d.viewer_work_ref,d.anchor_work_ref)) END,
        'why',jsonb_build_object(
            'demand',jsonb_build_object('total',CASE WHEN NOT d.restricted THEN d.total END,
                                        'recentNew',CASE WHEN NOT d.restricted THEN d.recent END),
            'gap',jsonb_build_object(
                'kind',CASE WHEN NOT d.restricted THEN d.kind END,
                'externalCount',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 AND d.source_kind='comment_problem' THEN to_jsonb(d.external_count) ELSE d.why_facts #> '{gap,externalCount}' END END,
                'externalTopLikes',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 AND d.source_kind='comment_problem' THEN to_jsonb(d.external_top_likes) ELSE d.why_facts #> '{gap,externalTopLikes}' END END,
                'ownCount',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 AND d.source_kind='comment_problem' THEN to_jsonb(d.own_count) ELSE d.why_facts #> '{gap,ownCount}' END END,
                'ownTopReads',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 AND d.source_kind='comment_problem' THEN to_jsonb(d.own_top_reads) ELSE d.why_facts #> '{gap,ownTopReads}' END END
            ),
            'feasible',jsonb_build_object(
                'validAngles',CASE WHEN NOT d.restricted THEN
                    CASE WHEN $4 AND d.source_kind='comment_problem' THEN to_jsonb(d.valid_angles) ELSE d.why_facts #> '{feasible,validAngles}' END END,
                'anglesPending',CASE WHEN d.restricted THEN true
                    WHEN $4 AND d.source_kind='comment_problem' THEN coalesce(d.angles_pending,true)
                    ELSE coalesce((d.why_facts #>> '{feasible,anglesPending}')::boolean, false) END,
                'draft',CASE WHEN d.restricted THEN 'not_generated'
                    WHEN $4 AND d.source_kind='comment_problem' THEN coalesce(d.draft_status,'not_generated')
                    ELSE coalesce(d.why_facts #>> '{feasible,draft}', 'not_generated') END
            ),
            'rank',jsonb_build_object('position',CASE WHEN NOT d.restricted THEN d.current_rank END,
                    'quota',(d.why_facts #>> '{rank,quota}')::int,
                    'inQueue',CASE WHEN NOT d.restricted AND NOT $4 THEN (d.why_facts #>> '{rank,inQueue}')::boolean ELSE false END),
            'backfill',CASE WHEN d.backfill AND NOT d.restricted THEN jsonb_build_object(
                 'replacedPickRef',d.why_facts #> '{backfill,replacedPickRef}',
                 'replacedProblem',CASE WHEN replaced_info.restricted THEN $5 ELSE coalesce(replaced_info.label, $5) END,
                 'replacedSourceKind',coalesce(d.why_facts #>> '{backfill,replacedSourceKind}', parent_correction.source_kind),
                 'replacedRank',d.why_facts #> '{backfill,replacedRank}',
                 'cause',d.why_facts #> '{backfill,cause}',
                 'reason',d.why_facts #> '{backfill,reason}',
                 'note',CASE WHEN NOT replaced_info.restricted THEN d.why_facts #> '{backfill,note}' END) END
        )
    ) || CASE WHEN d.restricted THEN '{"actions":[]}'::jsonb ELSE jsonb_build_object(
        'actions',CASE
           WHEN d.status='withdrawn' THEN '[]'::jsonb
           WHEN d.correction_ref IS NOT NULL AND NOT d.correction_withdrew THEN '["undo"]'::jsonb
           WHEN d.status IN ('published','hit','miss') THEN '["record_wrong"]'::jsonb
           WHEN (d.claimed_by_me OR ($8::uuid IS NULL AND d.status='writing')) AND d.creation_idea_ref IS NOT NULL THEN '["open_draft","mark_wrong"]'::jsonb
           WHEN d.claimed_by_me OR ($8::uuid IS NULL AND d.status='writing') THEN '["mark_wrong"]'::jsonb
           ELSE '["claim","mark_wrong"]'::jsonb
        END
    ) END AS payload
    FROM week_decisions d
    LEFT JOIN linggan_opportunity_v2_decision parent_correction ON parent_correction.decision_ref=d.backfill_correction_ref
    LEFT JOIN LATERAL (
        SELECT
            CASE coalesce(parent_correction.source_kind, 'comment_problem')
                WHEN 'comment_problem' THEN (
                    EXISTS (
                        SELECT 1 FROM withdrawn_problems w
                        WHERE w.problem_ref IN (
                            parent_correction.problem_ref,
                            replaced_res.current_ref,
                            replaced_def.problem_ref
                        )
                    )
                )
                WHEN 'own_hit' THEN NOT EXISTS (
                    SELECT 1 FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                    WHERE pub.publication_ref = parent_correction.source_ref
                      AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = d.domain_ref
                      AND pub.merged_into_ref IS NULL AND pub.missing_since_batch_ref IS NULL
                      AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                      AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
                )
                WHEN 'external_hit' THEN EXISTS (
                    SELECT 1 FROM collection_material_retirement ret
                    WHERE ret.content_public_ref = parent_correction.source_ref
                      AND NOT EXISTS (
                          SELECT 1 FROM linggan_material_content_detail dt
                          WHERE dt.content_public_ref = parent_correction.source_ref AND dt.created_at > ret.decided_at
                      )
                )
                WHEN 'manual_seed' THEN EXISTS (
                    SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal mw
                    WHERE mw.seed_ref = parent_correction.source_ref
                )
                ELSE true
            END AS restricted,
            CASE coalesce(parent_correction.source_kind, 'comment_problem')
                WHEN 'comment_problem' THEN replaced_def.label
                WHEN 'own_hit' THEN (
                    SELECT coalesce(
                        nullif(btrim(CASE WHEN ed.field_overrides ? 'title' THEN ed.field_overrides->>'title'
                                          ELSE fa.value_text END), ''),
                        '我方爆款作品'
                    )
                    FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_publication_operator_current ed ON ed.publication_ref = pub.publication_ref
                    LEFT JOIN LATERAL (
                        SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_text END AS value_text
                        FROM linggan_ops_publication_field_adoption f
                        WHERE f.publication_ref = pub.publication_ref AND f.field_name = 'title'
                          AND (f.publication_version IS NOT DISTINCT FROM pub.native_version OR f.source_kind = 'native_registration')
                        ORDER BY (f.publication_version IS NOT DISTINCT FROM pub.native_version) DESC,
                                 f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
                        LIMIT 1
                    ) fa ON true
                    WHERE pub.publication_ref = parent_correction.source_ref
                )
                WHEN 'external_hit' THEN (
                    SELECT coalesce(nullif(btrim(dt.title), ''), nullif(left(btrim(dt.body_text), 80), ''), '外部爆款作品')
                    FROM linggan_material_content_detail dt
                    WHERE dt.content_public_ref = parent_correction.source_ref
                    ORDER BY dt.created_at DESC, dt.material_ref DESC LIMIT 1
                )
                WHEN 'manual_seed' THEN (
                    SELECT ms.title FROM linggan_topic_pool_manual_seed ms
                    WHERE ms.seed_ref = parent_correction.source_ref
                )
            END AS label
        FROM (SELECT 1 WHERE d.backfill) _rep
        LEFT JOIN linggan_comment_problem_resolution replaced_res
          ON coalesce(parent_correction.source_kind, 'comment_problem')='comment_problem'
         AND replaced_res.problem_ref=parent_correction.problem_ref
        LEFT JOIN linggan_comment_problem_definition replaced_def
          ON coalesce(parent_correction.source_kind, 'comment_problem')='comment_problem'
         AND replaced_def.problem_ref::text=coalesce(d.why_facts #>> '{backfill,replacedProblemRef}', replaced_res.current_ref::text)
    ) replaced_info ON true
    WHERE d.result IN ('picked','backfilled')
      AND ($7::uuid IS NULL OR d.decision_ref=$7)
      AND (d.status<>'withdrawn' OR $7::uuid IS NOT NULL
           OR ($3::uuid IS NOT NULL AND NOT d.is_returned))
), queue AS (
    SELECT d.*, row_number() OVER (ORDER BY d.rank_position, d.source_ref, d.decision_ref) AS queue_position
    FROM week_decisions d JOIN linggan_opportunity_v2_available_queue q USING(decision_ref)
), handled AS (
    SELECT event.decision_ref,event.decided_at, event.rank_position, event.correction_reason,
           event.source_kind, event.source_ref,
           CASE
               WHEN event.result='undone' THEN 'undone'
               WHEN event.result='backfilled' THEN 'backfilled'
               WHEN event.result='withdrawn' THEN 'guardrail_blocked'
               WHEN c.withdrew THEN 'marked_wrong'
               ELSE 'recorded_wrong'
           END AS event_kind,
           CASE WHEN ev_info.restricted THEN $5 ELSE coalesce(ev_info.label, $5) END AS label,
           CASE WHEN c.backfill_ref IS NULL THEN NULL
                WHEN child_info.restricted THEN $5
                ELSE coalesce(child_info.label, $5) END AS backfill_label,
           CASE WHEN event.actor_type='system' THEN jsonb_build_object('type','system')
                ELSE jsonb_build_object('type','human','memberRef',event.actor_member_ref,'displayName',actor.display_name)
           END AS actor,
           c.backfill_ref AS backfill_decision_ref,
           coalesce(c.active AND (NOT c.withdrew OR NOT c.backfill_committed),false) AS undoable
    FROM linggan_opportunity_v2_decision event
    LEFT JOIN linggan_ops_member actor ON actor.member_ref=event.actor_member_ref
    LEFT JOIN linggan_opportunity_v2_correction_state c ON c.decision_ref=event.decision_ref
    LEFT JOIN LATERAL (
        SELECT
            CASE event.source_kind
                WHEN 'comment_problem' THEN EXISTS (
                    SELECT 1 FROM withdrawn_problems w
                    WHERE w.problem_ref IN (r.problem_ref, r.current_ref)
                )
                WHEN 'own_hit' THEN NOT EXISTS (
                    SELECT 1 FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                    WHERE pub.publication_ref = event.source_ref
                      AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = event.domain_ref
                      AND pub.merged_into_ref IS NULL AND pub.missing_since_batch_ref IS NULL
                      AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                      AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
                )
                WHEN 'external_hit' THEN EXISTS (
                    SELECT 1 FROM collection_material_retirement ret
                    WHERE ret.content_public_ref = event.source_ref
                      AND NOT EXISTS (
                          SELECT 1 FROM linggan_material_content_detail dt
                          WHERE dt.content_public_ref = event.source_ref AND dt.created_at > ret.decided_at
                      )
                )
                WHEN 'manual_seed' THEN EXISTS (
                    SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal mw
                    WHERE mw.seed_ref = event.source_ref
                )
                ELSE true
            END AS restricted,
            CASE event.source_kind
                WHEN 'comment_problem' THEN p.label
                WHEN 'own_hit' THEN (
                    SELECT coalesce(
                        nullif(btrim(CASE WHEN ed.field_overrides ? 'title' THEN ed.field_overrides->>'title'
                                          ELSE fa.value_text END), ''),
                        '我方爆款作品'
                    )
                    FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_publication_operator_current ed ON ed.publication_ref = pub.publication_ref
                    LEFT JOIN LATERAL (
                        SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_text END AS value_text
                        FROM linggan_ops_publication_field_adoption f
                        WHERE f.publication_ref = pub.publication_ref AND f.field_name = 'title'
                          AND (f.publication_version IS NOT DISTINCT FROM pub.native_version OR f.source_kind = 'native_registration')
                        ORDER BY (f.publication_version IS NOT DISTINCT FROM pub.native_version) DESC,
                                 f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
                        LIMIT 1
                    ) fa ON true
                    WHERE pub.publication_ref = event.source_ref
                )
                WHEN 'external_hit' THEN (
                    SELECT coalesce(nullif(btrim(dt.title), ''), nullif(left(btrim(dt.body_text), 80), ''), '外部爆款作品')
                    FROM linggan_material_content_detail dt
                    WHERE dt.content_public_ref = event.source_ref
                    ORDER BY dt.created_at DESC, dt.material_ref DESC LIMIT 1
                )
                WHEN 'manual_seed' THEN (
                    SELECT ms.title FROM linggan_topic_pool_manual_seed ms
                    WHERE ms.seed_ref = event.source_ref
                )
            END AS label
        FROM (SELECT 1) _ev
        LEFT JOIN linggan_comment_problem_resolution r
          ON event.source_kind='comment_problem' AND r.problem_ref=event.problem_ref
        LEFT JOIN linggan_comment_problem_definition p
          ON event.source_kind='comment_problem' AND p.problem_ref=r.current_ref
    ) ev_info ON true
    LEFT JOIN LATERAL (
        SELECT
            CASE c.backfill_source_kind
                WHEN 'comment_problem' THEN EXISTS (
                    SELECT 1 FROM withdrawn_problems w
                    WHERE w.problem_ref IN (repl.problem_ref, repl.current_ref)
                )
                WHEN 'own_hit' THEN NOT EXISTS (
                    SELECT 1 FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                    WHERE pub.publication_ref = c.backfill_source_ref
                      AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = c.domain_ref
                      AND pub.merged_into_ref IS NULL AND pub.missing_since_batch_ref IS NULL
                      AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                      AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
                )
                WHEN 'external_hit' THEN EXISTS (
                    SELECT 1 FROM collection_material_retirement ret
                    WHERE ret.content_public_ref = c.backfill_source_ref
                      AND NOT EXISTS (
                          SELECT 1 FROM linggan_material_content_detail dt
                          WHERE dt.content_public_ref = c.backfill_source_ref AND dt.created_at > ret.decided_at
                      )
                )
                WHEN 'manual_seed' THEN EXISTS (
                    SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal mw
                    WHERE mw.seed_ref = c.backfill_source_ref
                )
                ELSE true
            END AS restricted,
            CASE c.backfill_source_kind
                WHEN 'comment_problem' THEN child.label
                WHEN 'own_hit' THEN (
                    SELECT coalesce(
                        nullif(btrim(CASE WHEN ed.field_overrides ? 'title' THEN ed.field_overrides->>'title'
                                          ELSE fa.value_text END), ''),
                        '我方爆款作品'
                    )
                    FROM linggan_ops_publication pub
                    LEFT JOIN linggan_ops_publication_operator_current ed ON ed.publication_ref = pub.publication_ref
                    LEFT JOIN LATERAL (
                        SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_text END AS value_text
                        FROM linggan_ops_publication_field_adoption f
                        WHERE f.publication_ref = pub.publication_ref AND f.field_name = 'title'
                          AND (f.publication_version IS NOT DISTINCT FROM pub.native_version OR f.source_kind = 'native_registration')
                        ORDER BY (f.publication_version IS NOT DISTINCT FROM pub.native_version) DESC,
                                 f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
                        LIMIT 1
                    ) fa ON true
                    WHERE pub.publication_ref = c.backfill_source_ref
                )
                WHEN 'external_hit' THEN (
                    SELECT coalesce(nullif(btrim(dt.title), ''), nullif(left(btrim(dt.body_text), 80), ''), '外部爆款作品')
                    FROM linggan_material_content_detail dt
                    WHERE dt.content_public_ref = c.backfill_source_ref
                    ORDER BY dt.created_at DESC, dt.material_ref DESC LIMIT 1
                )
                WHEN 'manual_seed' THEN (
                    SELECT ms.title FROM linggan_topic_pool_manual_seed ms
                    WHERE ms.seed_ref = c.backfill_source_ref
                )
            END AS label
        FROM (SELECT 1 WHERE c.backfill_ref IS NOT NULL) _ch
        LEFT JOIN linggan_comment_problem_resolution repl
          ON c.backfill_source_kind='comment_problem' AND repl.problem_ref=c.backfill_problem_ref
        LEFT JOIN linggan_comment_problem_definition child
          ON c.backfill_source_kind='comment_problem' AND child.problem_ref=repl.current_ref
    ) child_info ON true
    WHERE $7::uuid IS NULL AND event.domain_ref=$1 AND event.week=$2::date
      AND (event.result IN ('corrected','undone','backfilled')
           OR (event.result='withdrawn' AND event.ineligible_reason='guardrail_blocked'))
), ineligible AS (
    SELECT source_kind, source_ref, current_ref, label, ineligible_reason, ineligible_until
    FROM week_decisions WHERE result IN ('ineligible','cooling_down') AND NOT restricted
)
SELECT jsonb_build_object(
    'picks',coalesce((SELECT jsonb_agg(payload ORDER BY (status='withdrawn'),rank_position,source_ref,decision_ref) FROM picks),'[]'::jsonb),
    'queue',coalesce((SELECT jsonb_agg(jsonb_build_object(
                         'sourceKind',source_kind,'sourceRef',current_ref,'sourceMeta',source_meta,
                         'problemRef',current_ref,'problem',label,
                         'rank',rank_position,'total',total,'recentNew',recent,'nextBackfill',queue_position=1)
                       ORDER BY queue_position) FROM queue),'[]'::jsonb),
    'ineligible',coalesce((SELECT jsonb_agg(jsonb_build_object(
                             'sourceKind',source_kind,'sourceRef',current_ref,
                             'problemRef',current_ref,'problem',label,
                             'reason',ineligible_reason,'until',to_char(ineligible_until,'YYYY-MM-DD')) ORDER BY source_ref)
                           FROM (SELECT * FROM ineligible ORDER BY source_ref LIMIT 200) page),'[]'::jsonb),
    'ineligibleTotal',(SELECT count(*) FROM ineligible),
    'handled',coalesce((SELECT jsonb_agg(jsonb_build_object(
        'decisionRef',decision_ref,'at',(to_jsonb(decided_at AT TIME ZONE 'UTC') #>> '{}') || 'Z',
        'kind',event_kind,'sourceKind',source_kind,'sourceRef',source_ref,
        'problem',label,'rank',rank_position,'actor',actor,
        'backfillProblem',backfill_label,'backfillDecisionRef',backfill_decision_ref,
        'reason',correction_reason,'undoable',undoable)
        ORDER BY decided_at,decision_ref) FROM handled),'[]'::jsonb),
    'validPicks',(SELECT count(*) FROM picks WHERE status<>'withdrawn'),
    'published',(SELECT count(*) FROM picks WHERE status IN ('published','hit','miss')),
    'claimed',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND owner_ref IS NOT NULL),
    'backfills',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND backfill),
    'bySource',jsonb_build_object(
        'ownHit',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND source_kind='own_hit'),
        'externalHit',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND source_kind='external_hit'),
        'commentProblem',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND source_kind='comment_problem'),
        'manualSeed',(SELECT count(*) FROM picks WHERE status<>'withdrawn' AND source_kind='manual_seed')
    ),
    'shortfall',(SELECT count(*) FROM linggan_opportunity_v2_correction_state c
                 WHERE c.domain_ref=$1 AND c.week=$2::date AND c.active AND c.withdrew
                   AND c.backfill_ref IS NULL AND EXISTS(
                     SELECT 1 FROM linggan_opportunity_v2_decision e
                     WHERE e.decision_ref=c.decision_ref AND e.matched_rule='marked_wrong_shortfall'))
)
