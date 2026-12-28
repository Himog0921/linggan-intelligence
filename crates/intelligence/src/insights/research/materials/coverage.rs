use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Visible {
    pub keys: BTreeSet<String>,
    pub speakers: BTreeSet<String>,
}
impl Visible {
    pub fn add(&mut self, item: &Value, graph: &read_graph::Graph<'_>) {
        for q in item["quotes"].as_array().into_iter().flatten() {
            if let Ok(id) = serde_json::from_value::<Uuid>(q["evidence_ref"].clone())
                && let Some(comment) = graph
                    .evidence
                    .get(&id)
                    .and_then(|e| e.source.comment.as_ref())
            {
                self.keys.insert(comment.stable_key.clone());
                if let Some(speaker) = &comment.speaker_key {
                    self.speakers.insert(speaker.clone());
                }
            }
        }
    }
}
pub(super) async fn read(
    conn: &mut PgConnection,
    profile: Uuid,
    visible: &Visible,
) -> sqlx::Result<Value> {
    let mut value: Value = sqlx::query_scalar(include_str!("coverage.sql"))
        .bind(profile)
        .bind(crate::comment_cleaning::CLEANER_VERSION)
        .fetch_one(conn)
        .await?;
    if !visible.keys.is_empty() || value["reviewed"].as_i64().is_some_and(|n| n > 0) {
        value["usable"] = json!(visible.keys.len());
        value["recognizable_readers"] = json!(visible.speakers.len());
    }
    Ok(value)
}
