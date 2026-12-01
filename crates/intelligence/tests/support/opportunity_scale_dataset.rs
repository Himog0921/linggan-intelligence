//! Synthetic scale overlay for the §8.2 playbook dataset. It adds many works, creators,
//! studied comments and Problems with deterministic identifiers, so projection cost and
//! incremental/full equivalence can be measured on a disposable database.

use linggan_storage_postgres::Database;
use sqlx::AssertSqlSafe;

#[derive(Debug, Clone, Copy)]
pub struct Scale {
    pub works: u32,
    pub comments_per_work: u32,
    pub creators: u32,
    pub problems: u32,
    /// Every `study_every`-th comment has a comment-understanding result and one membership.
    pub study_every: u32,
}

impl Scale {
    /// Small enough for every CI proof run, large enough for several projection batches.
    pub const SMALL: Self = Self {
        works: 24,
        comments_per_work: 12,
        creators: 6,
        problems: 20,
        study_every: 2,
    };

    /// The live ADHD domain on 2026-11-30: 414 Problems and about 154k creator rows.
    pub const LIVE: Self = Self {
        works: 1_500,
        comments_per_work: 40,
        creators: 372,
        problems: 414,
        study_every: 5,
    };
}

/// Run after the playbook seed and before the first mention sync.
pub async fn build(db: &Database, scale: Scale) -> Result<(), sqlx::Error> {
    // Only integer parameters are interpolated into this static fixture.
    let sql = SCALE_SQL
        .replace("{works}", &scale.works.to_string())
        .replace("{comments}", &scale.comments_per_work.to_string())
        .replace("{creators}", &scale.creators.to_string())
        .replace("{problems}", &scale.problems.to_string())
        .replace("{study_every}", &scale.study_every.to_string());
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(db.pool()).await?;
    Ok(())
}

const SCALE_SQL: &str = r#"
CREATE TEMP TABLE scale_work AS
SELECT n, md5('scale-work:' || n)::uuid AS work_ref,
 'author-scale-' || (n % {creators}) AS author_external_id,
 timestamptz '2026-11-08T00:00:00Z' - make_interval(days => n % 84) AS published_at
FROM generate_series(1, {works}) n;
CREATE TEMP TABLE scale_package AS
SELECT work.n, kind.name AS kind,
 md5('scale-package:' || work.n || ':' || kind.name)::uuid AS package_ref,
 md5('scale-task:' || work.n || ':' || kind.name)::uuid AS task_id,
 md5('scale-attempt:' || work.n || ':' || kind.name)::uuid AS attempt_id,
 work.published_at + CASE kind.name WHEN 'detail' THEN interval '30 minutes' ELSE interval '1 hour' END
  AS accepted_at
FROM scale_work work CROSS JOIN (VALUES ('detail'), ('comments')) kind(name);

INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type,created_at)
SELECT task_id, md5(task_id::text) || md5(task_id::text || 'task'), '{}'::jsonb,
 'manual', 'xhs', 'seed', '2026-01-01T00:00:00Z' FROM scale_package;
INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id,started_at)
SELECT attempt_id, task_id, md5('scale-producer:' || attempt_id::text)::uuid, '2026-01-01T00:00:00Z'
FROM scale_package;
INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,
 package_kind,platform,package_hash,observed_at,captured_at,coverage,payload,accepted_at)
SELECT package_ref, attempt_id, task_id, md5('scale-producer:' || attempt_id::text)::uuid,
 CASE kind WHEN 'detail' THEN 'content_detail' ELSE 'comments' END, 'xhs',
 md5(package_ref::text) || md5(package_ref::text || 'package'),
 to_char(accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
 to_char(accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
 '{}'::jsonb, '{}'::jsonb, accepted_at
FROM scale_package;
INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
SELECT package_ref, 0, 'accepted_for_library_content', 'scale', '2026-01-01T00:00:00Z'
FROM scale_package WHERE kind = 'detail';
INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at)
SELECT package_ref, c, 'accepted_for_library_content', 'scale', '2026-01-01T00:00:00Z'
FROM scale_package CROSS JOIN generate_series(1, {comments}) c WHERE kind = 'comments';

INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref,created_at)
SELECT 'xhs', 'scale-work-' || work.n, work.work_ref, package.package_ref, '2026-01-01T00:00:00Z'
FROM scale_work work JOIN scale_package package ON package.n = work.n AND package.kind = 'detail';
INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,
 observed_at,title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
 published_at_source_text,published_at_source_text_state,searchable_text,author_external_id,
 published_at,published_at_source_field,published_at_source_kind,published_at_precision,
 published_at_parser_version,created_at)
SELECT md5('scale-detail:' || work.n)::uuid, work.work_ref, package.package_ref, 0,
 to_char(package.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
 'scale title', 'KNOWN', NULL, 'UNKNOWN', NULL, 'UNKNOWN', NULL, 'UNKNOWN', 'scale',
 work.author_external_id, work.published_at, 'seedPublishTime', 'platform_epoch', 'second', 'seed-v1',
 '2026-01-01T00:00:00Z'
FROM scale_work work JOIN scale_package package ON package.n = work.n AND package.kind = 'detail';
INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,
 basis_kind,package_ref,record_ordinal,created_at)
SELECT md5('scale-usage:' || work.n)::uuid, work.work_ref, '00000000-0000-4000-8000-000000000001',
 'primary', 'domain_research', 'legacy_domain_migration', package.package_ref, NULL, '2026-01-01T00:00:00Z'
FROM scale_work work JOIN scale_package package ON package.n = work.n AND package.kind = 'detail';

INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,
 comment_external_id,root_comment_external_id,parent_comment_external_id,parent_identity_source_field,
 is_reply,body_text,body_state,author_external_id,observed_at,created_at)
SELECT md5('scale-comment:' || work.n || ':' || c)::uuid, work.work_ref, package.package_ref, c,
 'scale-c-' || work.n || '-' || c, 'scale-c-' || work.n || '-' || c, NULL, NULL, false,
 'SYNTHETIC 原声 ' || work.n || '-' || c, 'KNOWN',
 'scale-commenter-' || ((work.n * 7919 + c) % ({works} * {comments} / 3 + 1)),
 to_char(package.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'), '2026-01-01T00:00:00Z'
FROM scale_work work JOIN scale_package package ON package.n = work.n AND package.kind = 'comments'
CROSS JOIN generate_series(1, {comments}) c;
INSERT INTO linggan_comment_clean_cache(source_ref,cleaner_version,raw_sha256,research_text,clean_state,
 clean_reasons,created_at)
SELECT material_ref, 'comment-clean.v2', repeat('a',64), body_text, 'direct', '[]'::jsonb, '2026-11-09T00:00:00Z'
FROM linggan_material_comment WHERE comment_external_id LIKE 'scale-c-%' AND record_ordinal % {study_every} = 0;
INSERT INTO linggan_material_comment_engagement(material_ref,like_count,like_count_state,parser_version,created_at)
SELECT material_ref, record_ordinal, 'KNOWN', 'comment-like.v1', '2026-11-09T00:00:00Z'
FROM linggan_material_comment WHERE comment_external_id LIKE 'scale-c-%' AND record_ordinal % {study_every} = 0;

CREATE TEMP TABLE scale_membership AS
SELECT comment.material_ref, comment.content_public_ref, comment.comment_external_id,
 1 + abs(hashtext(comment.comment_external_id)) % {problems} AS problem_number
FROM linggan_material_comment comment
WHERE comment.comment_external_id LIKE 'scale-c-%' AND comment.record_ordinal % {study_every} = 0;

ALTER TABLE linggan_comment_research_request DISABLE TRIGGER ALL;
INSERT INTO linggan_comment_research_request(request_ref,command_ref,domain_ref,work_ref,source_ref,
 observation_role,knowledge_cutoff,input_hash,input_fingerprint,task_config_ref,batch_ref,method_version,created_at)
SELECT md5('scale-request:' || seed.comment_external_id)::uuid,
 md5('scale-command:' || seed.comment_external_id)::uuid, '00000000-0000-4000-8000-000000000001',
 seed.content_public_ref, seed.material_ref, 'primary', '2026-11-05T00:00:00Z', repeat('b',64), repeat('c',64),
 setting.current_config_ref, md5('scale-batch:' || seed.comment_external_id)::uuid,
 'comment-understanding.v1', '2026-11-05T00:00:00Z'
FROM scale_membership seed CROSS JOIN linggan_ai_task_setting setting
WHERE setting.task_key = 'comment_understanding';
ALTER TABLE linggan_comment_research_request ENABLE TRIGGER ALL;
INSERT INTO linggan_comment_research_result(request_ref,invocation_ref,result,created_at)
SELECT md5('scale-request:' || comment_external_id)::uuid, '00000000-0000-4000-8000-000000004003', '{}',
 '2026-11-05T00:00:00Z'
FROM scale_membership;
ALTER TABLE linggan_comment_problem_definition DISABLE TRIGGER ALL;
INSERT INTO linggan_comment_problem_definition(definition_ref,problem_ref,domain_ref,identity_hash,label,
 actor,goal,barrier,source_request_ref,source_signal_ordinal,origin_invocation_ref,created_at)
SELECT md5('scale-definition:' || problem.n)::uuid, md5('scale-problem:' || problem.n)::uuid,
 '00000000-0000-4000-8000-000000000001', md5('scale-identity:' || problem.n) || md5('scale-hash:' || problem.n),
 'synthetic scale P' || problem.n, 'actor', 'goal', 'barrier',
 md5('scale-request:' || source.comment_external_id)::uuid, 0,
 '00000000-0000-4000-8000-000000004003', '2026-11-05T00:00:00Z'
FROM generate_series(1, {problems}) problem(n)
CROSS JOIN LATERAL (SELECT comment_external_id FROM scale_membership
 ORDER BY comment_external_id OFFSET problem.n - 1 LIMIT 1) source;
ALTER TABLE linggan_comment_problem_definition ENABLE TRIGGER ALL;
INSERT INTO linggan_comment_problem_membership(request_ref,signal_ordinal,definition_ref,origin_invocation_ref,created_at)
SELECT md5('scale-request:' || seed.comment_external_id)::uuid, 0,
 md5('scale-definition:' || seed.problem_number)::uuid, '00000000-0000-4000-8000-000000004003',
 '2026-11-05T00:00:00Z'
FROM scale_membership seed;
"#;
