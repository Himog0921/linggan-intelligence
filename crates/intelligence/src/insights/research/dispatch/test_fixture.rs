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
               model_config_ref,connection_version_ref,price_ref,max_call_pico_usd,history_refs,allow_new)
             SELECT $1,$2,$3,s.task_key,s.current_config_ref,cfg.model_config_ref,v.version_ref,price.price_ref,$5::bigint,$6,$7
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
        ).bind(approval).bind(lane.key()).bind(method).bind(lane.task().as_str()).bind(cap_pico_usd).bind(works).bind(max_new_works>0)
            .execute(&mut *tx).await.unwrap();
        assert_eq!(result.rows_affected(), 1);
    }
    tx.commit().await.unwrap();
    approval
}

/// Recreate the persisted packet and receipt in an isolated test with no adapter,
/// probe, claimed item, or provider. The simulated call has no egress or cost.
pub(crate) async fn mock_unreturned(
    tx: &mut sqlx::PgConnection,
    job: &super::Job,
    approval: Uuid,
) -> Uuid {
    let batch = Uuid::new_v4();
    let item = Uuid::new_v4();
    let digest = super::packet_digest(job);
    sqlx::query(
        "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
         VALUES($1,'insights_research_test_fixture','{}','{}')",
    )
    .bind(job.job_ref)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
         SELECT $1,task_key,task_config_ref,'automatic',$2,1,$3
         FROM insights_research_dispatch_task WHERE approval_ref=$4 AND lane=$5",
    )
    .bind(batch)
    .bind(&digest)
    .bind(job.job_ref)
    .bind(approval)
    .bind(job.lane.key())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
         VALUES($1,$2,0,$3,'{}')",
    )
    .bind(item)
    .bind(batch)
    .bind(job.job_ref.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO insights_research_dispatch_job(job_ref,approval_ref,lane,domain_ref,work_ref,
           policy_revision,method,input_fingerprint,request_digest,system_prompt,user_prompt,
           response_schema,evidence,batch_ref,item_ref)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
    )
    .bind(job.job_ref)
    .bind(approval)
    .bind(job.lane.key())
    .bind(job.domain)
    .bind(job.work)
    .bind(job.policy_revision as i32)
    .bind(&job.method)
    .bind(&job.fingerprint)
    .bind(&digest)
    .bind(&job.system)
    .bind(&job.prompt)
    .bind(serde_json::json!(job.schema))
    .bind(&job.evidence)
    .bind(batch)
    .bind(item)
    .execute(&mut *tx)
    .await
    .unwrap();
    item
}

pub(crate) async fn mock_returned(
    tx: &mut sqlx::PgConnection,
    job: Uuid,
    item: Uuid,
    model: &Configured,
    output: serde_json::Value,
) -> Uuid {
    let invocation = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,
           operation,request_hash,state,reserved_tokens,charged_tokens,dispatch_state,result,finished_at)
         VALUES($1,$2,$3,'analyze',repeat('0',64),'succeeded',0,0,'not_dispatched',
                '{\"syntheticResearchReceiptFixture\":true}',scope_001_now())",
    )
    .bind(invocation)
    .bind(model.version)
    .bind(model.model)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_ai_batch_item_control SET invocation_ref=$2 WHERE item_ref=$1")
        .bind(item)
        .bind(invocation)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO insights_research_dispatch_reservation(invocation_ref,job_ref,egress_event_refs,reserved_pico_usd)
         VALUES($1,$2,ARRAY[$1],0)",
    )
    .bind(invocation)
    .bind(job)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO insights_research_dispatch_receipt(job_ref,invocation_ref,state,output)
         VALUES($1,$2,'returned',$3)",
    )
    .bind(job)
    .bind(invocation)
    .bind(output)
    .execute(&mut *tx)
    .await
    .unwrap();
    invocation
}
