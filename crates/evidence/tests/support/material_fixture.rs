#![allow(dead_code, unused_imports)]
use linggan_contracts::{
    parse_producer_attempt, parse_producer_submission, parse_producer_task_spec,
};
use linggan_evidence::{
    RuntimeAttemptOutcome, RuntimeSubmissionOutcome, RuntimeTaskOutcome, create_producer_task,
    start_producer_attempt, submit_producer_package,
};
use linggan_storage_postgres::Database;

pub use linggan_test_support::schema::{
    FULL_MIGRATIONS as MIGRATIONS, make_creator_context_only, proof_database, set_usage_role,
};

pub fn coverage_layer(capability: &str, acquired: i64) -> serde_json::Value {
    serde_json::json!({
        "capability":capability,"observed":acquired,"attempted":acquired,"acquired":acquired,
        "verified":0,"failed":0,"notAttempted":0,"unknown":0,"stoppedReason":"fixture_complete"
    })
}

pub async fn submit_package(
    database: &Database,
    capability: &str,
    target: serde_json::Value,
    record: serde_json::Value,
) -> uuid::Uuid {
    submit_package_at(database, capability, target, record, "2026-08-28T10:00:00Z").await
}

pub async fn submit_package_at(
    database: &Database,
    capability: &str,
    target: serde_json::Value,
    record: serde_json::Value,
    observed_at: &str,
) -> uuid::Uuid {
    let coverage = serde_json::json!({
        "target":target.clone(),
        "layers":[coverage_layer(capability,1)]
    });
    submit_custom_package_at(
        database,
        "xhs",
        &[capability],
        target,
        capability,
        "xhs",
        coverage,
        vec![record],
        observed_at,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub async fn submit_custom_package(
    database: &Database,
    task_platform: &str,
    capabilities: &[&str],
    task_target: serde_json::Value,
    package_kind: &str,
    package_platform: &str,
    coverage: serde_json::Value,
    records: Vec<serde_json::Value>,
) -> uuid::Uuid {
    submit_custom_package_at(
        database,
        task_platform,
        capabilities,
        task_target,
        package_kind,
        package_platform,
        coverage,
        records,
        "2026-08-28T10:00:00Z",
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn submit_custom_package_at(
    database: &Database,
    task_platform: &str,
    capabilities: &[&str],
    task_target: serde_json::Value,
    package_kind: &str,
    package_platform: &str,
    coverage: serde_json::Value,
    records: Vec<serde_json::Value>,
    observed_at: &str,
) -> uuid::Uuid {
    let task_id = uuid::Uuid::new_v4();
    let producer_instance_id = uuid::Uuid::new_v4();
    let attempt_id = uuid::Uuid::new_v4();
    let task = serde_json::json!({
        "contractVersion":"linggan.producer.task-spec.v2","taskId":task_id,"source":"manual",
        "platform":task_platform,"pageType":"synthetic_material_proof","target":task_target,
        "capabilitiesRequested":capabilities,"maximumQuota":records.len().max(1),
        "commentLimit":"not_requested","acquireMedia":"not_requested",
        "riskPolicy":"local_trusted_user_initiated","stopConditions":["maximum_quota"]
    });
    let task = parse_producer_task_spec(&task.to_string()).expect("bounded task validates");
    assert!(matches!(
        create_producer_task(database, &task).await,
        Ok(RuntimeTaskOutcome::Created { .. })
    ));
    let attempt = serde_json::json!({
        "contractVersion":"linggan.producer.attempt.v1","producerInstanceId":producer_instance_id,
        "taskId":task_id,"attemptId":attempt_id
    });
    let attempt = parse_producer_attempt(&attempt.to_string()).expect("attempt validates");
    assert!(matches!(
        start_producer_attempt(database, &attempt).await,
        Ok(RuntimeAttemptOutcome::Started { .. })
    ));
    let package_ref = uuid::Uuid::new_v4();
    let package = serde_json::json!({
        "contractVersion":"linggan.producer.capture-package.v1","packageRef":package_ref,
        "packageKind":package_kind,"platform":package_platform,
        "observedAt":observed_at,"capturedAt":observed_at,
        "coverage":coverage,"records":records
    });
    let submission = serde_json::json!({
        "contractVersion":"linggan.producer.capture-package.v1",
        "producerInstanceId":producer_instance_id,"taskId":task_id,"attemptId":attempt_id,
        "submissionId":uuid::Uuid::new_v4(),"capturePackage":package
    });
    let submission =
        parse_producer_submission(&submission.to_string()).expect("submission validates");
    let outcome = submit_producer_package(database, &submission).await;
    assert!(
        matches!(outcome, Ok(RuntimeSubmissionOutcome::Acknowledged { .. })),
        "material fixture submission must be acknowledged: {outcome:?}"
    );
    package_ref
}

#[allow(dead_code)]
pub async fn proof_database_before_domain_cleanup(schema: &str) -> Database {
    linggan_test_support::schema::proof_database_before(
        schema,
        include_str!("../../../../database/migrations/0104_unified_domain_schema_cleanup.sql"),
    )
    .await
}
