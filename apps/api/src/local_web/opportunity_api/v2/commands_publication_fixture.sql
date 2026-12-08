-- All rows live in the owned PostgreSQL proof schema. Publish revision one, then
-- leave an edited live draft whose ideaRef differs from the linked revision.
INSERT INTO linggan_ops_account
    (account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,
     status,is_retained,profile_link_state,review_status,native_record_state,native_version,
     native_created_by_member_ref,native_updated_by_member_ref)
SELECT md5('a4-ops-account')::uuid,'linggan_native',md5('a4-ops-account')::uuid::text,
       d.domain_ref,'native_active','xhs','Synthetic account','active',true,'missing','confirmed','active',1,
       d.actor_member_ref,d.actor_member_ref
FROM linggan_opportunity_v2_decision d WHERE d.result='corrected'
ORDER BY decided_at DESC LIMIT 1;

INSERT INTO linggan_ops_publication
    (publication_ref,source_system,source_record_id,account_ref,platform,publication_url,canonical_url,
     content_id_state,published_at,published_date_state,entry_source,review_status,native_record_state,
     native_version,native_publisher_member_ref,native_registered_by_member_ref,native_business_domain_ref,
     native_published_on,native_published_precision,native_revoked_at,native_revoked_by_member_ref,native_revocation_reason)
SELECT md5('a4-recoverable-publication')::uuid,'linggan_native',md5('a4-recoverable-publication')::uuid::text,
       account_ref,'xhs','https://example.test/post/1','https://example.test/post/1','pending_match',
       '2026-10-23T00:00:00+08:00','as_recorded','linggan_ops_manual','confirmed','revoked',2,
       native_created_by_member_ref,native_created_by_member_ref,domain_ref,
       '2026-10-23','instant',now(),native_created_by_member_ref,'synthetic reversal'
FROM linggan_ops_account WHERE account_ref=md5('a4-ops-account')::uuid;

INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by)
SELECT md5('a4-linked-work')::uuid,domain_ref,'local_machine' FROM linggan_ops_account
WHERE account_ref=md5('a4-ops-account')::uuid;

INSERT INTO linggan_creation_revision(revision_ref,work_ref,revision_number,document,document_sha256)
SELECT md5('a4-linked-revision')::uuid,md5('a4-linked-work')::uuid,1,
       jsonb_build_object('ideaRef',creation_idea_ref,'accountRef',md5('a4-ops-account')::uuid),repeat('a',64)
FROM linggan_opportunity_v2_decision
WHERE result='backfilled' ORDER BY decided_at DESC LIMIT 1;

INSERT INTO linggan_creation_revision
    (revision_ref,work_ref,revision_number,previous_revision_ref,document,document_sha256)
VALUES (md5('a4-live-revision')::uuid,md5('a4-linked-work')::uuid,2,md5('a4-linked-revision')::uuid,'{}',repeat('b',64));

UPDATE linggan_creation_work SET current_revision_ref=md5('a4-live-revision')::uuid
WHERE work_ref=md5('a4-linked-work')::uuid;

INSERT INTO linggan_creation_assets_request(request_ref,kind,command_sha256)
VALUES (md5('a4-publication-link-request')::uuid,'publication_link',repeat('c',64));

INSERT INTO linggan_creation_publication_link
    (link_ref,request_ref,work_ref,revision_ref,publication_ref,linked_by)
VALUES (md5('a4-publication-link')::uuid,md5('a4-publication-link-request')::uuid,
        md5('a4-linked-work')::uuid,md5('a4-linked-revision')::uuid,md5('a4-recoverable-publication')::uuid,'local_machine');
