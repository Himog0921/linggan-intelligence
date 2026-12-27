use super::Lane;
use crate::ai_foundation::{
    control::BudgetPolicy,
    control_store::ControlScope,
    provider_store::MaterialClass,
    task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    writing_fixture::{self, Configured},
};
use linggan_storage_postgres::Database;
use uuid::Uuid;

pub(crate) async fn configure_comment_lane(db: &Database, model: &Configured, lane: Lane) {
    assert!(matches!(lane, Lane::CommentUnit | Lane::CommentDiscovery));
    let task = lane.task();
    let revision =
        sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
            .bind(task.as_str())
            .fetch_one(db.pool())
            .await
            .unwrap();
    save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_revision: revision,
            model: Some(ModelSelection {
                model_ref: model.model,
                capability_ref: model.capability,
                limits: model.limits.clone(),
            }),
            skill_version_ref: None,
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    writing_fixture::enable(db, ControlScope::Task(task)).await;
    for material in [MaterialClass::NoteMaterial, MaterialClass::CommentMaterial] {
        writing_fixture::allow(db, model.endpoint, task, material).await;
    }
}

pub(crate) async fn approve(
    db: &Database,
    domain: Uuid,
    works: &[Uuid],
    max_new_works: i32,
    cap_pico_usd: i64,
    lanes: &[(Lane, &str)],
) -> Uuid {
    let mut tx = db.pool().begin().await.unwrap();
    let approval = sqlx::query_scalar(
        "INSERT INTO insights_research_dispatch_approval(domain_ref,policy_revision,work_refs,max_new_works,
           approved_by,starts_at,ends_at,max_pico_usd,reason)
         SELECT active.domain_ref,active.policy_revision,$2,$3,p.actor_ref,
           coalesce((SELECT min(first_seen_at)-interval '1 second' FROM insights_note_semantic_profile
                    WHERE domain_ref=$1 AND subject_ref=ANY($2)),clock_timestamp()-interval '1 second'),
           clock_timestamp()+interval '1 hour',$4::bigint,'isolated loopback research proof'
         FROM insights_research_active_scope active JOIN insights_research_policy_revision p USING(domain_ref)
         WHERE active.domain_ref=$1 AND p.revision=active.policy_revision RETURNING approval_ref",
    )
    .bind(domain).bind(works).bind(max_new_works).bind(cap_pico_usd)
    .fetch_one(&mut *tx).await.unwrap();
    for &(lane, method) in lanes {
        let result = sqlx::query(
            "INSERT INTO insights_research_dispatch_task(approval_ref,lane,method,task_key,task_config_ref,
               model_config_ref,connection_version_ref,price_ref,max_call_pico_usd)
             SELECT $1,$2,$3,s.task_key,s.current_config_ref,cfg.model_config_ref,v.version_ref,price.price_ref,$5::bigint
             FROM linggan_ai_task_setting s JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=s.current_config_ref
             JOIN linggan_model_config model ON model.config_ref=cfg.model_config_ref
             JOIN linggan_model_capability cap ON cap.capability_ref=model.capability_ref
             JOIN linggan_ai_model_identity identity ON identity.identity_ref=cap.identity_ref
             JOIN LATERAL (SELECT version_ref FROM linggan_model_connection_version
                 WHERE connection_ref=identity.connection_ref ORDER BY revision DESC LIMIT 1) v ON true
             JOIN LATERAL (SELECT price_ref FROM linggan_model_price
                 WHERE identity_ref=identity.identity_ref AND endpoint_ref=cap.endpoint_ref
                 ORDER BY revision_sequence DESC LIMIT 1) price ON true
             WHERE s.task_key=$4",
        ).bind(approval).bind(lane.key()).bind(method).bind(lane.task().as_str()).bind(cap_pico_usd)
            .execute(&mut *tx).await.unwrap();
        assert_eq!(result.rows_affected(), 1);
    }
    tx.commit().await.unwrap();
    approval
}
