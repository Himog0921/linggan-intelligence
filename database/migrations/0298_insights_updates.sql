-- A key is acknowledged in the same transaction as its projection and plan.
CREATE FUNCTION insights_mark_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE item uuid; kind text:=TG_ARGV[0];
BEGIN
 IF kind='external_material' THEN item:=coalesce(NEW.content_public_ref,OLD.content_public_ref);
 ELSE item:=coalesce(NEW.publication_ref,OLD.publication_ref); END IF;
 INSERT INTO insights_dirty VALUES(kind,item,scope_001_now())
 ON CONFLICT(source_kind,subject_ref) DO UPDATE SET changed_at=excluded.changed_at;
 RETURN NULL;
END $$;
DO $$
DECLARE tbl text;
BEGIN
 FOREACH tbl IN ARRAY ARRAY['linggan_material_content_detail','linggan_material_discovery_finding',
 'linggan_material_comment','linggan_material_comment_restriction','linggan_material_domain_usage',
 'collection_material_retirement','linggan_ops_publication_material_projection'] LOOP
 EXECUTE format('CREATE TRIGGER insights_dirty_material AFTER INSERT OR UPDATE OR DELETE ON %I
 FOR EACH ROW EXECUTE FUNCTION insights_mark_dirty(''external_material'')',tbl);
 END LOOP;
 FOREACH tbl IN ARRAY ARRAY['linggan_ops_publication','linggan_ops_publication_field_adoption',
 'linggan_ops_publication_material_projection','linggan_ops_publication_operator_change',
 'linggan_ops_view_report','linggan_ops_cover_click_rate_report'] LOOP
 EXECUTE format('CREATE TRIGGER insights_dirty_publication AFTER INSERT OR UPDATE OR DELETE ON %I
 FOR EACH ROW EXECUTE FUNCTION insights_mark_dirty(''own_publication'')',tbl);
 END LOOP;
END $$;
CREATE FUNCTION insights_identity_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 INSERT INTO insights_dirty
 SELECT 'external_material',c.public_ref,scope_001_now() FROM linggan_material_content c
 WHERE c.platform=NEW.platform AND c.content_external_id IN (NEW.platform_content_id,OLD.platform_content_id)
 UNION
 SELECT 'own_publication',p.publication_ref,scope_001_now() FROM linggan_ops_publication p
 WHERE p.platform=NEW.platform AND p.platform_content_id IN (NEW.platform_content_id,OLD.platform_content_id)
 ON CONFLICT(source_kind,subject_ref) DO UPDATE SET changed_at=excluded.changed_at;
 RETURN NULL;
END $$;
CREATE TRIGGER insights_recheck_identity AFTER INSERT OR UPDATE OF platform_content_id,merged_into_ref,missing_since_batch_ref,native_record_state
 ON linggan_ops_publication FOR EACH ROW EXECUTE FUNCTION insights_identity_changed();

CREATE FUNCTION insights_scope_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 INSERT INTO insights_projection_run(mode,domain_ref) VALUES('full',NULL);
 RETURN NULL;
END $$;
CREATE TRIGGER insights_domain_status AFTER UPDATE OF status ON observation_domain
 FOR EACH STATEMENT EXECUTE FUNCTION insights_scope_changed();
CREATE TRIGGER insights_ownership_change AFTER UPDATE OF platform_user_id,domain_ref ON linggan_ops_account
 FOR EACH STATEMENT EXECUTE FUNCTION insights_scope_changed();
CREATE FUNCTION insights_request_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 INSERT INTO insights_dirty SELECT source_kind,subject_ref,scope_001_now() FROM insights_note_semantic_profile
 WHERE profile_ref=NEW.profile_ref ON CONFLICT(source_kind,subject_ref) DO UPDATE SET changed_at=excluded.changed_at;
 RETURN NULL;
END $$;
CREATE TRIGGER insights_nomination AFTER INSERT OR UPDATE OF status ON insights_research_request
 FOR EACH ROW EXECUTE FUNCTION insights_request_changed();

CREATE VIEW insights_accepted_record AS
 SELECT d.package_ref,d.record_ordinal,p.accepted_at,r.receipt_ref FROM linggan_runtime_record_disposition d
 JOIN linggan_runtime_capture_package p USING(package_ref)
 JOIN linggan_runtime_submission_receipt r ON r.attempt_id=p.attempt_id
 WHERE r.material_admission='ACCEPTED' AND d.disposition<>'quarantined';

CREATE VIEW insights_image AS
 SELECT DISTINCT ON(o.content_public_ref,o.slot_key) o.content_public_ref,o.slot_key,o.purpose,o.display_ordinal,
 m.materialization_ref,m.blob_sha256,o.source_generation
 FROM linggan_material_media_origin o
 JOIN linggan_media_download_attempt a ON a.media_observation_ref=o.observation_ref
 JOIN linggan_media_materialization m USING(download_attempt_ref)
 JOIN linggan_media_blob b ON b.sha256=m.blob_sha256
 WHERE o.purpose IN ('cover','body_image','live_photo') AND b.mime_type IN ('image/jpeg','image/png','image/webp')
 AND NOT EXISTS(SELECT FROM linggan_current_material_media_disposition d WHERE d.slot_key=o.slot_key
 OR d.materialization_ref=m.materialization_ref OR d.blob_sha256=m.blob_sha256)
 ORDER BY o.content_public_ref,o.slot_key,o.source_generation DESC,m.verified_at DESC,m.materialization_ref DESC;
INSERT INTO insights_projection_run(mode) VALUES('full');
CREATE VIEW insights_reading AS
 SELECT p.profile_ref,coalesce(d.title,f.title) AS title,d.body_text AS body,d.creator_display_name AS author_name,
 'https://www.xiaohongshu.com/explore/'||c.content_external_id AS original_url
 FROM insights_note_semantic_profile p JOIN linggan_material_content c ON c.public_ref=p.subject_ref
 JOIN insights_semantic_evaluation e USING(evaluation_ref)
 LEFT JOIN linggan_material_content_detail d ON d.material_ref=(e.facts->>'detail_ref')::uuid
 LEFT JOIN LATERAL (SELECT title FROM linggan_material_discovery_finding f
 JOIN insights_accepted_record a USING(package_ref,record_ordinal) WHERE f.content_public_ref=p.subject_ref AND d.title IS NULL
 ORDER BY linggan_material_observed_at(f.observed_at) DESC NULLS LAST,f.created_at DESC,f.material_ref DESC LIMIT 1) f ON true
 WHERE p.source_kind='external_material'
 UNION ALL
 SELECT p.profile_ref,CASE WHEN edit.field_overrides?'title' THEN edit.field_overrides->>'title' ELSE adopted.title END,
 adopted.body,NULL,NULL
 FROM insights_note_semantic_profile p JOIN linggan_ops_publication o ON o.publication_ref=p.subject_ref
 LEFT JOIN linggan_ops_publication_operator_current edit USING(publication_ref)
 LEFT JOIN LATERAL (
 SELECT max(value_text) FILTER(WHERE field_name='title' AND disposition='adopted') title,
 max(value_text) FILTER(WHERE field_name='body' AND disposition='adopted') body FROM (
 SELECT DISTINCT ON(field_name) field_name,value_text,disposition
 FROM linggan_ops_publication_field_adoption x WHERE x.publication_ref=o.publication_ref
 AND field_name IN ('title','body') AND (x.publication_version IS NOT DISTINCT FROM o.native_version OR x.source_kind='native_registration')
 ORDER BY field_name,(x.publication_version IS NOT DISTINCT FROM o.native_version) DESC,
 observed_at::timestamptz DESC,created_at DESC,adoption_ref DESC) a
 ) adopted ON true WHERE p.source_kind='own_publication';

CREATE TRIGGER insights_creator_change AFTER INSERT ON linggan_topic_map_own_creator
 FOR EACH STATEMENT EXECUTE FUNCTION insights_scope_changed();
CREATE TRIGGER insights_account_identity AFTER INSERT ON linggan_ops_account
 FOR EACH ROW WHEN (NEW.platform_user_id IS NOT NULL) EXECUTE FUNCTION insights_scope_changed();
