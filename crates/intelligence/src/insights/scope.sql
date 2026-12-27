-- $1 viewer, $2 ledger member scope, $3 allowed domains, $4 normalized filter,
-- $5 snapshot time, $6 optional exact profile. Resolve a representative before filtering.
WITH params AS (
 SELECT ($4::jsonb->>'domain_ref')::uuid AS current_domain,$4::jsonb AS q
), live AS MATERIALIZED (
 SELECT p.*,d.name AS domain_name,s.role
 FROM insights_note_semantic_profile p JOIN observation_domain d USING(domain_ref)
 JOIN insights_external_scope s ON s.content_public_ref=p.subject_ref AND s.domain_ref=p.domain_ref
 WHERE p.visible AND p.source_kind='external_material' AND p.domain_ref=ANY($3) AND ($6::uuid IS NULL OR p.subject_ref=(SELECT subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$6))
 UNION ALL
 SELECT p.*,d.name,NULL
 FROM insights_note_semantic_profile p JOIN observation_domain d USING(domain_ref)
 JOIN insights_publications s ON s.publication_ref=p.subject_ref AND s.domain_ref=p.domain_ref AND s.identity_state='own'
 JOIN linggan_ops_publication o ON o.publication_ref=p.subject_ref LEFT JOIN linggan_ops_account a ON a.account_ref=o.account_ref
 WHERE p.visible AND p.source_kind='own_publication' AND p.domain_ref=ANY($3) AND d.status='active'
 AND linggan_ops_publication_visible(o,a,$2::uuid[],$1) AND ($6::uuid IS NULL OR p.subject_ref=(SELECT subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$6))
), representative AS (
 SELECT DISTINCT ON(source_kind,subject_ref) l.*,q,
 jsonb_agg(jsonb_build_object('name',domain_name,'domain_ref',domain_ref,'role',role,'external_tier', CASE WHEN $6 IS NOT NULL THEN (SELECT facts->>'external_tier' FROM insights_semantic_evaluation x WHERE x.evaluation_ref=l.evaluation_ref) END)) OVER (PARTITION BY source_kind,subject_ref) AS domains
 FROM live l CROSS JOIN params
 WHERE ($6 IS NOT NULL OR domain_ref=current_domain OR
 (q->>'scope'='authorized' AND source_kind='external_material'))
 AND (NOT coalesce((q->>'cross_industry')::boolean,false) OR (domain_ref<>current_domain AND source_kind='external_material'))
 AND (coalesce(q->>'source_kind','all')='all' OR source_kind=q->>'source_kind')
 ORDER BY source_kind,subject_ref,(profile_ref=$6) DESC,(domain_ref=current_domain) DESC,role,domain_ref
), visible_evaluations AS (
 SELECT l.*,e.facts,e.computed_at,e.rule_version,e.previous_evaluation_ref,b.bookmarked_at,
 CASE WHEN l.q->>'sort'='published' THEN extract(epoch FROM coalesce((e.facts->>'published_at')::timestamptz,
 (e.facts->>'published_business_date')::date::timestamp AT TIME ZONE 'Asia/Shanghai'))
 WHEN coalesce(l.q->>'sort','event')='event' THEN extract(epoch FROM l.event_at)
 ELSE (e.facts->>(l.q->>'sort'))::numeric END AS position
 FROM representative l JOIN insights_semantic_evaluation e USING(evaluation_ref)
 LEFT JOIN insights_member_bookmark b ON b.member_ref=$1 AND b.source_kind=l.source_kind AND b.subject_ref=l.subject_ref AND b.removed_at IS NULL
 WHERE ($6 IS NULL OR l.profile_ref=$6) AND e.computed_at<=$5::timestamptz AND (NOT coalesce((q->>'bookmarked')::boolean,false) OR b.bookmarked_at IS NOT NULL)
 AND (NOT coalesce((q->>'featured')::boolean,false) OR (facts->>'featured')::boolean)
 AND (q->>'from' IS NULL OR l.event_at>=(q->>'from')::date::timestamp AT TIME ZONE 'Asia/Shanghai')
 AND (q->>'to' IS NULL OR l.event_at<(q->>'to')::date::timestamp AT TIME ZONE 'Asia/Shanghai')
 AND NOT EXISTS(SELECT FROM unnest(ARRAY['external_tier','own_perf_tier','cover_ctr_tier','diagnosis','hook_check_state']) k
 WHERE q->>k IS NOT NULL AND NOT coalesce((facts->>k)=ANY(string_to_array(q->>k,',')),false))
), filtered AS (
 SELECT s.* FROM visible_evaluations s WHERE nullif(q->>'q','') IS NULL OR EXISTS(
 SELECT FROM insights_reading r WHERE r.profile_ref=s.profile_ref AND strpos(lower(r.title),lower(q->>'q'))>0)
)
