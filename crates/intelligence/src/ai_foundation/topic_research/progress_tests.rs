use super::*;
use linggan_storage_postgres::testing::isolated_proof_schema;

#[tokio::test]
#[ignore = "requires disposable PostgreSQL proof"]
async fn progress_limits_details_not_counts_and_preserves_per_window_outcomes() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").expect("disposable proof URL");
    let db = isolated_proof_schema(&url, "topic_progress", include_str!("progress_fixture.sql"))
        .await
        .unwrap();
    let reply = read(&db, Uuid::from_u128(1)).await.unwrap();
    let runs = reply["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 30);
    assert_eq!(runs[0]["runRef"], json!(Uuid::from_u128(31)));
    assert_eq!(runs[29]["runRef"], json!(Uuid::from_u128(2)));
    assert_eq!(runs[0]["stages"][0]["sourceCount"], 2);
    assert_eq!(runs[0]["stages"][0]["state"], "failed");
    assert_eq!(runs[1]["stages"][0]["state"], "succeeded");
    assert_eq!(runs[1]["stages"][0]["researchFailure"], "partial");
    assert_eq!(runs[1]["stages"][0]["rejectedUnitCount"], 2);
    assert_eq!(
        reply["summary"],
        json!({
            "pendingStageCount":1, "succeededStageCount":27, "failedStageCount":2
        })
    );
    assert_eq!(reply["progress"]["assignments"], reply["summary"]);
    assert_eq!(
        reply["progress"]["workResearchPoints"],
        json!({
            "pendingStageCount":1, "succeededStageCount":0,
            "failedStageCount":0, "completedReceiptCount":1
        })
    );
    let empty = read(&db, Uuid::nil()).await.unwrap();
    assert_eq!(empty["runs"], json!([]));
    assert_eq!(empty["summary"]["succeededStageCount"], 0);
}
