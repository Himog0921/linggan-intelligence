//! A pre-existing reviewed definition; the test starts with no work assigned to it.
pub async fn seed(db: &linggan_storage_postgres::Database, domain: uuid::Uuid) -> uuid::Uuid {
    let topic = uuid::Uuid::new_v4();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_workspace(topic_ref,domain_key,canonical_key) VALUES($1,'synthetic',$2)").bind(topic).bind(format!("reviewed-{topic}")).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_definition(definition_ref,topic_ref,version,display_name,definition_text,lifecycle_state) VALUES(gen_random_uuid(),$1,1,'正文完整保留','保留正文中明确存在的末尾内容。','provisional')").bind(topic).execute(&mut *tx).await.unwrap();
    let receipt = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_topic_map_receipt(receipt_ref,idempotency_key,request_sha256,action) VALUES($1,$2,$3,'synthetic')").bind(receipt).bind(receipt.to_string()).bind("a".repeat(64)).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_map_binding(binding_ref,topic_ref,domain_ref,version,receipt_ref) VALUES(gen_random_uuid(),$1,$2,1,$3)").bind(topic).bind(domain).bind(receipt).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    topic
}
