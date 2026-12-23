-- Identity survives reassignment, merge and revocation. No names, prose or author guesses.
CREATE TABLE insights_ownership_history (
 platform text NOT NULL, native_id text NOT NULL, publication_ref uuid NOT NULL,
 confirmed_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY(platform,native_id,publication_ref)
);
INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
 SELECT platform,btrim(platform_content_id),publication_ref FROM linggan_ops_publication
 WHERE nullif(btrim(platform_content_id),'') IS NOT NULL;
CREATE FUNCTION insights_remember_publication() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF nullif(btrim(NEW.platform_content_id),'') IS NOT NULL THEN
 INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
 VALUES(NEW.platform,btrim(NEW.platform_content_id),NEW.publication_ref) ON CONFLICT DO NOTHING;
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER insights_publication_identity AFTER INSERT OR UPDATE OF platform_content_id,platform
 ON linggan_ops_publication FOR EACH ROW EXECUTE FUNCTION insights_remember_publication();

CREATE VIEW insights_owned_content AS
 SELECT c.public_ref AS content_public_ref FROM insights_ownership_history h
 JOIN linggan_material_content c ON c.platform=h.platform AND c.content_external_id=h.native_id
 UNION ALL SELECT content_public_ref FROM linggan_ops_publication_material_projection;

CREATE VIEW insights_first_party_author AS
 SELECT platform,platform_user_id FROM linggan_ops_account WHERE nullif(btrim(platform_user_id),'') IS NOT NULL
 UNION ALL SELECT platform,author_external_id FROM (
 SELECT DISTINCT ON(domain_ref,platform,author_external_id) * FROM linggan_topic_map_own_creator
 ORDER BY domain_ref,platform,author_external_id,created_at DESC,membership_ref DESC) current_author WHERE active;

CREATE VIEW insights_unavailable_content AS
 SELECT content_public_ref FROM insights_owned_content
 UNION ALL SELECT content_public_ref FROM collection_material_retirement
 UNION ALL SELECT d.content_public_ref FROM linggan_material_content_detail d
 JOIN linggan_material_content c ON c.public_ref=d.content_public_ref
 JOIN insights_first_party_author a ON a.platform=c.platform AND a.platform_user_id=d.author_external_id
 WHERE nullif(btrim(a.platform_user_id),'') IS NOT NULL
 UNION ALL SELECT f.content_public_ref FROM linggan_material_discovery_finding f
 -- Bind each profile package to its task before joining authors. Otherwise
 -- the planner can read the same task once for every account on the platform.
 JOIN LATERAL (
    SELECT p.platform,t.task_spec#>>'{target,authorExternalId}' AS author_id
    FROM linggan_runtime_capture_package p JOIN linggan_runtime_task t USING(task_id)
    WHERE p.package_ref=f.package_ref AND p.package_kind='profile_discovery'
    OFFSET 0
 ) profile ON true
 JOIN insights_first_party_author a ON a.platform=profile.platform AND a.platform_user_id=profile.author_id
 WHERE nullif(btrim(a.platform_user_id),'') IS NOT NULL;

-- Shared live gate for existing selection, packet assembly and result readers.
CREATE VIEW insights_research_usage AS
 SELECT u.* FROM linggan_material_domain_usage u JOIN observation_domain d USING(domain_ref)
 WHERE u.use_kind='domain_research' AND d.status='active'
 AND NOT EXISTS(SELECT FROM insights_unavailable_content x WHERE x.content_public_ref=u.content_public_ref);
CREATE VIEW insights_external_scope AS
 SELECT u.content_public_ref,u.domain_ref,min(u.role) AS role,min(u.created_at) AS first_seen_at
 FROM insights_research_usage u JOIN linggan_material_content c ON c.public_ref=u.content_public_ref
 WHERE c.platform='xhs' AND nullif(btrim(c.content_external_id),'') IS NOT NULL
 GROUP BY u.content_public_ref,u.domain_ref;

CREATE VIEW insights_publications AS
 WITH live AS (
 SELECT p.publication_ref,p.platform_content_id,p.native_version,
 coalesce(a.domain_ref,p.native_business_domain_ref) AS domain_ref,
 count(*) OVER(PARTITION BY btrim(p.platform_content_id)) AS matched
 FROM linggan_ops_publication p LEFT JOIN linggan_ops_account a USING(account_ref)
 WHERE p.platform='xhs' AND linggan_ops_publication_visible(p,a,NULL,NULL)
 ), projected AS (
 SELECT m.publication_ref,c.content_external_id,c.platform FROM linggan_ops_publication_material_projection m
 JOIN linggan_material_content c ON c.public_ref=m.content_public_ref
 JOIN live l ON l.publication_ref=m.publication_ref AND l.native_version IS NOT DISTINCT FROM m.publication_version
 )
 SELECT l.publication_ref,l.domain_ref,
 CASE WHEN l.domain_ref IS NULL THEN 'domain_pending'
 WHEN (nullif(btrim(l.platform_content_id),'') IS NOT NULL AND l.matched>1)
 OR EXISTS(SELECT FROM projected m WHERE m.publication_ref=l.publication_ref AND
   (m.platform<>'xhs' OR m.content_external_id<>btrim(l.platform_content_id)))
 OR EXISTS(SELECT FROM projected m JOIN projected other USING(content_external_id)
   WHERE m.publication_ref=l.publication_ref AND other.publication_ref<>l.publication_ref)
 THEN 'pending' ELSE 'own' END AS identity_state
 FROM live l;
-- An old decision remains auditable. Its underlying support and mixed totals are live views.
CREATE OR REPLACE VIEW linggan_comment_current_research AS
 SELECT DISTINCT ON(r.domain_ref,c.content_public_ref,c.comment_external_id)
  r.request_ref,r.domain_ref,c.content_public_ref AS work_ref,c.comment_external_id,
  content.platform,NULLIF(btrim(c.author_external_id),'') AS author_external_id,r.created_at
 FROM linggan_comment_research_request r
 JOIN linggan_comment_research_result res ON res.request_ref=r.request_ref AND res.result IS NOT NULL
 JOIN linggan_material_comment c ON c.material_ref=r.source_ref
 JOIN linggan_material_content content ON content.public_ref=c.content_public_ref
 WHERE r.method_version='comment-understanding.v1'
  AND EXISTS(SELECT FROM insights_research_usage u WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=c.content_public_ref AND u.role='primary')
  AND NOT EXISTS(SELECT 1 FROM linggan_material_comment_restriction x
   WHERE x.content_public_ref=c.content_public_ref AND x.comment_external_id=c.comment_external_id)
 ORDER BY r.domain_ref,c.content_public_ref,c.comment_external_id,r.created_at DESC,r.request_ref DESC;

CREATE OR REPLACE VIEW linggan_comment_problem_withdrawn_source AS
 SELECT d.problem_ref,d.definition_ref FROM linggan_comment_problem_definition d
 JOIN linggan_comment_research_request r ON r.request_ref=d.source_request_ref
 JOIN linggan_material_comment c ON c.material_ref=r.source_ref
 WHERE d.origin_invocation_ref IS NOT NULL AND (
 NOT EXISTS(SELECT FROM insights_research_usage u WHERE u.domain_ref=d.domain_ref AND u.content_public_ref=c.content_public_ref AND u.role='primary')
 OR EXISTS(SELECT FROM linggan_material_comment_restriction x
 WHERE x.content_public_ref=c.content_public_ref AND x.comment_external_id=c.comment_external_id));
