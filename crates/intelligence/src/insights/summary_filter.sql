-- Selection uses the same visible summary for search, counts and both pagination directions.
, summary_filtered AS (
 SELECT s.*,preview.study_preview FROM scoped s
 LEFT JOIN study_previews preview USING(profile_ref)
 WHERE (s.q->>'study_state' IS NULL OR coalesce(preview.study_preview->>'state', 'missing')
          =ANY(string_to_array(s.q->>'study_state',',')))
   AND (s.q->>'study_kind' IS NULL OR
          (preview.study_preview->>'kind')=ANY(string_to_array(s.q->>'study_kind',',')))
   AND (s.q->>'method_ref' IS NULL OR (s.q->>'method_ref')=ANY(preview.method_refs))
   AND (nullif(s.q->>'q','') IS NULL
       OR strpos(lower(preview.study_search),lower(s.q->>'q'))>0
       OR EXISTS(SELECT FROM insights_reading r WHERE r.profile_ref=s.profile_ref AND strpos(lower(r.title),lower(s.q->>'q'))>0)
       OR EXISTS(
            SELECT FROM (VALUES
                ('external_tier','viral_allround','爆款全能'),
                ('external_tier','high_discussion','平台高评'),
                ('external_tier','high_save_utility','高藏干货'),
                ('external_tier','like_breakout','点赞突围'),
                ('external_tier','regular_sample','普通样本'),
                ('external_tier','hook_induced','钩子诱发'),
                ('external_tier','hook_induced','诱发互动'),
                ('external_tier','data_pending','数据待补'),
                ('own_perf_tier','read_qualified','阅读达标'),
                ('own_perf_tier','high_engage_potential','高互动潜质'),
                ('own_perf_tier','regular_perf','普通表现'),
                ('own_perf_tier','immature','未满七天'),
                ('own_perf_tier','data_pending','数据待补'),
                ('cover_ctr_tier','cover_excellent','封面优秀'),
                ('cover_ctr_tier','cover_pass','封面及格'),
                ('cover_ctr_tier','cover_weak','封面偏弱'),
                ('cover_ctr_tier','ctr_pending','点击待补'),
                ('diagnosis','read_hit_weak_cover','阅读达标·建议换封'),
                ('diagnosis','excellent_cover_retest','优封·建议复测'),
                ('diagnosis','dual_benchmark','双优·周会可看'),
                ('hook_check_state','UNCHECKED_LOW_SAMPLE','样本不足'),
                ('hook_check_state','CHECKED_HOOK_INDUCED','样本出现明显诱发'),
                ('hook_check_state','CHECKED_CLEAN','当前样本未见明显诱发'),
                ('hook_check_state','NOT_APPLICABLE','不适用')
            ) AS labels(field, code, label)
            WHERE s.facts->>labels.field=labels.code AND strpos(label,s.q->>'q')>0))
)
