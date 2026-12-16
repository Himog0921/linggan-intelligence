-- A single share has an external identity before it has any accepted material.
ALTER TABLE collection_run DROP CONSTRAINT collection_run_source_kind_check;
ALTER TABLE collection_run ADD CONSTRAINT collection_run_source_kind_check CHECK (
 source_kind IN ('temporary_keyword','observation_target','selected_works','archive','patrol',
                  'supplement','creator_preview','creator_selected_works','direct_note'));
CREATE TABLE collection_direct_note (
 work_order_ref uuid PRIMARY KEY REFERENCES collection_work_order,
 run_ref uuid NOT NULL UNIQUE REFERENCES collection_run,
 content_external_id text NOT NULL CHECK (content_external_id ~ '^[0-9a-f]{24}$'),
 locator_url text NOT NULL CHECK (locator_url LIKE 'https://www.xiaohongshu.com/%xsec_token=%')
);
CREATE TRIGGER collection_direct_note_frozen BEFORE UPDATE OR DELETE ON collection_direct_note
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
ALTER TABLE collection_detail_page_session DROP CONSTRAINT collection_detail_page_session_one_source_object;
ALTER TABLE collection_detail_page_session ADD COLUMN direct_order_ref uuid UNIQUE REFERENCES collection_direct_note,
 ADD CONSTRAINT collection_detail_page_session_one_source_object CHECK (
 num_nonnulls(content_public_ref,ops_publication_ref,direct_order_ref)=1 AND
 (direct_order_ref IS NULL OR direct_order_ref=work_order_ref));

ALTER TABLE linggan_material_domain_usage DROP CONSTRAINT linggan_material_domain_usage_basis_kind_check,
 DROP CONSTRAINT linggan_material_domain_usage_check;
ALTER TABLE linggan_material_domain_usage ADD CONSTRAINT linggan_material_domain_usage_check CHECK (
 (basis_kind IN ('accepted_discovery','accepted_direct_detail') AND request_ref IS NOT NULL
  AND work_order_ref IS NOT NULL AND package_ref IS NOT NULL AND record_ordinal IS NOT NULL)
 OR (basis_kind='admission_reuse' AND request_ref IS NOT NULL AND work_order_ref IS NULL
     AND package_ref IS NOT NULL AND record_ordinal IS NULL)
 OR (basis_kind='legacy_domain_migration' AND request_ref IS NULL AND work_order_ref IS NULL
     AND package_ref IS NOT NULL AND record_ordinal IS NULL));
CREATE UNIQUE INDEX material_direct_detail_once ON linggan_material_domain_usage(work_order_ref)
 WHERE basis_kind='accepted_direct_detail';

CREATE TABLE linggan_note_job (
 job_ref uuid PRIMARY KEY,
 actor_ref uuid NOT NULL REFERENCES linggan_ops_member,
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 request_id uuid NOT NULL,
 fingerprint text NOT NULL,
 intent jsonb NOT NULL,
 run_ref uuid REFERENCES collection_run,
 work_ref uuid REFERENCES linggan_material_content(public_ref),
 command_ref uuid NOT NULL,
 l1_input jsonb,
 l1_request uuid REFERENCES linggan_content_understanding_request(request_ref),
 status text NOT NULL CHECK(status IN ('accepted','waiting','blocked','partial','succeeded','failed','unknown')),
 progress jsonb NOT NULL,
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 updated_at timestamptz NOT NULL DEFAULT scope_001_now(),
 UNIQUE(actor_ref,request_id)
);
CREATE INDEX note_job_pending ON linggan_note_job(updated_at) WHERE status IN ('accepted','waiting');
-- A retried target command returns its original effect, including the original domain role.
CREATE TABLE linggan_target_add_receipt (
 actor_ref uuid NOT NULL REFERENCES linggan_ops_member,
 request_id uuid NOT NULL,
 fingerprint text NOT NULL,
 result jsonb NOT NULL,
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY(actor_ref,request_id)
);
