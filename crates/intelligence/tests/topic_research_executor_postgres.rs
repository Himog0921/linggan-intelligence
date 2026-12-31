//! The shared topic model key remains configurable for Insights.
#[allow(unused_imports)]
use crate::research_dossier_fixture as dossier;

#[tokio::test]
#[ignore = "isolated PostgreSQL only"]
async fn only_single_pass_topic_research_is_active_after_migration() {
    let db = dossier::fixture::proof_database("single_topic_task").await;
    let tasks: Vec<(String, String)> = sqlx::query_as(
        "SELECT task_key,lifecycle FROM linggan_ai_task WHERE task_key LIKE 'topic_research%' ORDER BY task_key",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(tasks, [
        ("topic_research".into(), "active".into()),
        ("topic_research_extract_review".into(), "retired".into()),
        ("topic_research_resolve".into(), "retired".into()),
        ("topic_research_resolve_review".into(), "retired".into()),
    ]);
}
