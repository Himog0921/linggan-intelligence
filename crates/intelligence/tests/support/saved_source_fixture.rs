#![allow(dead_code, unused_imports)]
//! Canonical synthetic content/comment fixtures against an owned PostgreSQL.
//! Accepted decisions below are explicit SYNTHETIC fixtures, never provider output.
#[path = "../../../evidence/tests/support/research_dossier_fixture.rs"]
pub(crate) mod dossier_fixture;
pub(crate) use dossier_fixture::fixture;
use linggan_storage_postgres::Database;
use serde_json::json;
use uuid::Uuid;

pub(crate) const D: Uuid = dossier_fixture::DOMAIN;

pub(crate) async fn setup(name: &str) -> (Database, Uuid) {
    let db = fixture::proof_database(name).await;
    let (connection, version, model, config) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    sqlx::query("INSERT INTO linggan_model_connection(connection_ref,revision) VALUES($1,1)")
        .bind(connection)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_model_connection_version(version_ref,connection_ref,revision,name,api,base_url,local_endpoint,secret_ref) VALUES($1,$2,1,'SYNTHETIC reader fixture','openai-completions','http://127.0.0.1:1',true,$3)")
        .bind(version).bind(connection).bind(Uuid::new_v4()).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin) VALUES($1,$2,'synthetic-saved-source','manual')")
        .bind(model).bind(version).execute(db.pool()).await.unwrap();
    let capability = seed_capacity(&db, model).await;
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts) VALUES($1,$2,$3,65536,1000,30,1)")
        .bind(config).bind(model).bind(capability).execute(db.pool()).await.unwrap();
    (db, config)
}

pub(crate) async fn seed_capacity(db: &Database, model: Uuid) -> Uuid {
    let capability = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_capability(capability_ref,identity_ref,endpoint_ref,source_kind,source_version,context_tokens,max_output_tokens,max_timeout_seconds,thinking_levels,compat,thinking_level_map,output_mode) SELECT $1,identity.identity_ref,endpoint.endpoint_ref,'manual','SYNTHETIC saved-reader fixture, not provider qualification',131072,8192,60,'[\"off\",\"high\"]','{}','{}','prompt_only' FROM linggan_model_entry model JOIN linggan_model_connection_version connection ON connection.version_ref=model.connection_version_ref JOIN linggan_ai_model_identity identity ON identity.connection_ref=connection.connection_ref AND identity.model_id=model.model_id JOIN linggan_ai_connection_endpoint endpoint ON endpoint.version_ref=connection.version_ref WHERE model.model_ref=$2")
        .bind(capability).bind(model).execute(db.pool()).await.unwrap();
    capability
}

pub(crate) async fn work(db: &Database, id: &str, body: &str) -> Uuid {
    work_at(db, id, "", body, 10, "2026-08-28T10:00:00Z").await
}

pub(crate) async fn work_at(
    db: &Database,
    id: &str,
    title: &str,
    body: &str,
    likes: i64,
    observed: &str,
) -> Uuid {
    let package = fixture::submit_package_at(
        db,
        "content_detail",
        json!({"contentExternalId":id}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":title,"bodyText":body,"authorId":"synthetic-creator","likes":likes}}),
        observed,
    )
    .await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4) ON CONFLICT DO NOTHING")
        .bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    work
}

pub(crate) mod comments {
    use super::*;
    async fn insert(
        db: &Database,
        note: &str,
        id: &str,
        parent: Option<&str>,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        let kind = if parent.is_some() { "reply" } else { "comment" };
        let capability = if parent.is_some() {
            "replies"
        } else {
            "comments"
        };
        let mut payload = json!({"commentId":id,"noteId":note,"text":body});
        if let Some(parent) = parent {
            payload["rootCommentId"] = json!(parent);
            payload["parentCommentId"] = json!(parent);
        }
        if let Some(author) = author {
            payload["authorId"] = json!(author);
        }
        let package = fixture::submit_package_at(
            db,
            capability,
            json!({"contentExternalId":note}),
            json!({"kind":kind,"sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":payload}),
            observed,
        )
        .await;
        sqlx::query_scalar("SELECT material_ref FROM linggan_material_comment WHERE package_ref=$1")
            .bind(package)
            .fetch_one(db.pool())
            .await
            .unwrap()
    }
    pub(crate) async fn comment_with_author(
        db: &Database,
        note: &str,
        id: &str,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        insert(db, note, id, None, body, author, observed).await
    }
    pub(crate) async fn reply_with_author(
        db: &Database,
        note: &str,
        id: &str,
        parent: &str,
        body: &str,
        author: Option<&str>,
        observed: &str,
    ) -> Uuid {
        insert(db, note, id, Some(parent), body, author, observed).await
    }
}

pub(crate) async fn reference_only_work(db: &Database, id: &str) -> Uuid {
    let package = fixture::submit_package(
        db,
        "content_detail",
        json!({"contentExternalId":id}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},
            "payload":{"title":"","bodyText":"","authorId":"synthetic-creator"}}),
    )
    .await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'reference','legacy_domain_migration',$4)")
        .bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    work
}
