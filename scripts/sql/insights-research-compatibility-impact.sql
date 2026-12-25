-- Internal read-only preview for a declared incompatible method/component.
-- psql -v domain=... -v producer=core -v method=... -v component=construction -f ...
-- A model/Skill update alone does not declare any method incompatible.
-- Enumerate only recorded bindings. This does not forecast untracked works.
\set ON_ERROR_STOP on
BEGIN READ ONLY;
WITH affected AS (
 SELECT DISTINCT n.work_ref,n.need_ref,n.question_key,b.supplier_request_ref,
        p.revision_ref,p.invocation_ref,
        CASE WHEN i.revision_ref IS NOT NULL THEN 'current_projection'
             WHEN n.state IN ('superseded','cancelled','blocked') THEN 'history'
             WHEN p.revision_ref IS NOT NULL THEN 'prior_revision'
             ELSE 'pending_or_unpublished' END AS exposure
 FROM insights_research_need n
 JOIN insights_research_binding b USING(need_ref)
 LEFT JOIN insights_research_provenance p USING(binding_ref)
 LEFT JOIN insights_research_brief_item i
   ON i.revision_ref=p.revision_ref AND i.profile_ref=n.profile_ref
 WHERE n.domain_ref=:'domain'::uuid AND b.producer_kind=:'producer'
   AND b.method=:'method' AND n.question_key=:'component'
)
SELECT exposure,question_key,count(DISTINCT work_ref) AS works,
       count(DISTINCT need_ref) AS needs,count(DISTINCT supplier_request_ref) AS requests,
       count(DISTINCT revision_ref) AS revisions,count(DISTINCT invocation_ref) AS attempts
FROM affected GROUP BY exposure,question_key ORDER BY exposure,question_key;
COMMIT;
