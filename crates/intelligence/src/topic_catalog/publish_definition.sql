-- A reviewed definition describes the classification boundary. The empty pack
-- records that no work memberships or machine observations were adjudicated here.
WITH definition AS (
 INSERT INTO linggan_topic_definition(definition_ref,topic_ref,version,display_name,definition_text,lifecycle_state)
 VALUES($1,$2,$3,$4,$5,'provisional') RETURNING definition_ref
), run AS (
 INSERT INTO linggan_topic_classification_run(classification_run_ref,definition_ref,run_kind,run_state,adjudication_note)
 SELECT gen_random_uuid(),definition_ref,'human_adjudicated','completed','采用已评审的分类定义和纳入排除条件。' FROM definition
 RETURNING classification_run_ref,definition_ref
), pack AS (
 INSERT INTO linggan_topic_material_pack(material_pack_ref,classification_run_ref,source_boundary)
 SELECT gen_random_uuid(),classification_run_ref,'本次发布仅采用目录定义，未裁定任何作品归属。' FROM run
 RETURNING material_pack_ref,classification_run_ref
), imported AS (
 INSERT INTO linggan_topic_import_receipt(receipt_ref,idempotency_key,request_sha256,topic_ref,definition_ref,classification_run_ref,material_pack_ref)
 SELECT gen_random_uuid(),'catalog-definition:'||run.definition_ref::text,$11,$2,run.definition_ref,run.classification_run_ref,pack.material_pack_ref
 FROM run JOIN pack USING(classification_run_ref)
), rule AS (
 INSERT INTO linggan_topic_map_concept_rule(definition_ref,domain_ref,identity_hash,inclusion_criteria,exclusion_criteria,method_version,catalog_receipt_ref)
 SELECT definition_ref,$7,$8,$9,$10,'topic-map.curated-catalog.v1',$6 FROM definition
), binding_receipt AS (
 INSERT INTO linggan_topic_map_receipt(receipt_ref,idempotency_key,request_sha256,action,subject_ref)
 SELECT gen_random_uuid(),'catalog-binding:'||definition_ref::text,$11,'catalogBinding',$2 FROM definition WHERE $3=1
 RETURNING receipt_ref
)
INSERT INTO linggan_topic_map_binding(binding_ref,topic_ref,domain_ref,version,receipt_ref)
SELECT gen_random_uuid(),$2,$7,1,receipt_ref FROM binding_receipt
