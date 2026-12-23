//! Synthetic station and producer receipts for isolated collection proofs.
use linggan_contracts::{parse_producer_attempt, parse_producer_submission};
use linggan_evidence::{
    AccountEligibilityObservation, DispatchDecision, activate_installation_credential,
    bind_observation_account, decide_dispatch, report_account_eligibility,
    rotate_installation_credential, set_station_accepting, start_producer_attempt,
    submit_producer_package,
};
use serde_json::json;
use uuid::Uuid;

pub async fn station(db: &linggan_storage_postgres::Database) -> (Uuid, String) {
    let install = Uuid::new_v4();
    let station = Uuid::new_v4();
    sqlx::query("INSERT INTO execution_station(station_ref,display_name,daily_work_quota) VALUES($1,'合成测试工位',10000)").bind(station).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO plugin_installation(installation_ref,install_key,station_ref,claim_kind,claimed_at,plugin_version,capabilities) VALUES($1,$2,$3,'person',scope_001_now(),'0.8.61','[\"discovery_search\",\"author_profile\",\"profile_discovery\",\"content_detail\",\"comments\",\"replies\",\"media_slots\",\"xhs.pageAccess\",\"collection.single_run.v1\",\"collection.all_public.v1\"]'::jsonb)").bind(install).bind(install.to_string()).bind(station).execute(db.pool()).await.unwrap();
    set_station_accepting(db, station, true, "person")
        .await
        .unwrap();
    let grant = rotate_installation_credential(db, install).await.unwrap();
    let credential = grant.raw_credential.expose_once().to_owned();
    activate_installation_credential(db, install, grant.credential_ref, &credential)
        .await
        .unwrap();
    let account = report_account_eligibility(
        db,
        install,
        &credential,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "collection-single-run-synthetic-account",
        },
        Some(b"collection-single-run-fixture-digest-32-bytes"),
    )
    .await
    .unwrap();
    bind_observation_account(db, account.account_ref.unwrap(), install, "person")
        .await
        .unwrap();
    (install, credential)
}
pub async fn deliver(
    db: &linggan_storage_postgres::Database,
    install: Uuid,
    spec: &serde_json::Value,
    kind: &str,
    records: Vec<serde_json::Value>,
    target: serde_json::Value,
) -> serde_json::Value {
    let attempt = Uuid::new_v4();
    let count = records.len();
    let command=parse_producer_attempt(&json!({"contractVersion":"linggan.producer.attempt.v1","taskId":spec["taskId"],"attemptId":attempt,"producerInstanceId":install}).to_string()).unwrap();
    start_producer_attempt(db, &command).await.unwrap();
    let package = json!({"contractVersion":"linggan.producer.capture-package.v1","packageRef":Uuid::new_v4(),"packageKind":kind,"platform":"xhs","observedAt":"2026-10-13T09:00:00Z","capturedAt":"2026-10-13T09:00:01Z","coverage":{"target":target,"layers":[{"capability":kind,"observed":count,"attempted":count,"acquired":count,"verified":0,"failed":0,"notAttempted":0,"unknown":0,"stoppedReason":"surface_ended"}]},"records":records});
    let submission=parse_producer_submission(&json!({"contractVersion":"linggan.producer.capture-package.v1","taskId":spec["taskId"],"attemptId":attempt,"producerInstanceId":install,"submissionId":Uuid::new_v4(),"capturePackage":package}).to_string()).unwrap();
    submit_producer_package(db, &submission).await.unwrap();
    package
}

pub async fn next(
    db: &linggan_storage_postgres::Database,
    install: Uuid,
    credential: &str,
) -> serde_json::Value {
    match decide_dispatch(db, &install.to_string(), credential)
        .await
        .unwrap()
    {
        DispatchDecision::Dispatch { task_spec, .. } => task_spec,
        other => panic!("expected a frozen synthetic lane, got {other:?}"),
    }
}
