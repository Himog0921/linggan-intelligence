//! Synthetic setup shared by isolated AI model probe proofs. Declaration does not imply a real probe.
#![allow(dead_code)] // Integration binaries intentionally use different subsets of this fixture.
use linggan_intelligence::{
    ai_foundation::{
        TaskKey,
        capability::{Capability, ModelLimits},
        control::BudgetPolicy,
        control_store::{Actor, ChangeControl, ControlScope, change_control},
        provider_store::{
            CapabilitySource, ChangeEgress, MaterialClass, OutputMode, SaveCapability,
            change_egress, save_capability,
        },
        task_config::{SaveTaskConfig, save_task_config},
    },
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::json;
use uuid::Uuid;

pub struct Configured {
    pub connection: Uuid,
    pub version: Uuid,
    pub model: Uuid,
    pub endpoint: Uuid,
    pub capability: Uuid,
    pub limits: ModelLimits,
}

pub async fn declare(db: &Database, url: &str) -> Configured {
    declare_with_timeout(db, url, 30).await
}

pub async fn declare_with_timeout(db: &Database, url: &str, timeout_seconds: u64) -> Configured {
    declare_profile(db, url, timeout_seconds, OutputMode::PromptOnly).await
}

async fn declare_profile(
    db: &Database,
    url: &str,
    timeout_seconds: u64,
    output_mode: OutputMode,
) -> Configured {
    let connection = Uuid::new_v4();
    let version = Uuid::new_v4();
    let model = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_connection(connection_ref,revision) VALUES($1,1)")
        .bind(connection)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_model_connection_version(version_ref,connection_ref,revision,name,api,base_url,local_endpoint,secret_ref) VALUES($1,$2,1,'Synthetic proof only','openai-completions',$3,true,$4)")
        .bind(version).bind(connection).bind(url).bind(Uuid::new_v4()).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin) VALUES($1,$2,'synthetic-writing','manual')")
        .bind(model).bind(version).execute(db.pool()).await.unwrap();
    let endpoint = sqlx::query_scalar(
        "SELECT endpoint_ref FROM linggan_ai_connection_endpoint WHERE version_ref=$1",
    )
    .bind(version)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let identity = sqlx::query_scalar(
        "SELECT identity_ref FROM linggan_ai_model_identity WHERE connection_ref=$1 AND model_id='synthetic-writing'",
    )
    .bind(connection)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_model_price(price_ref,identity_ref,endpoint_ref,source_kind,source_version,input_micro_usd_per_million,output_micro_usd_per_million,cached_read_micro_usd_per_million,cached_write_micro_usd_per_million) VALUES($1,$2,$3,'manual','synthetic-writing-price',1000000,1000000,1000000,1000000)")
        .bind(Uuid::new_v4()).bind(identity).bind(endpoint).execute(db.pool()).await.unwrap();
    let cap = save_capability(
        db,
        &SaveCapability {
            command_ref: Uuid::new_v4(),
            identity_ref: identity,
            endpoint_ref: endpoint,
            expected_capability_ref: None,
            source: CapabilitySource::Manual,
            source_version: "synthetic-writing-declaration".into(),
            probe_invocation_ref: None,
            limits: Capability {
                context_tokens: 32768,
                max_output_tokens: 8192,
                max_timeout_seconds: 60,
                thinking_levels: ["off".into()].into(),
            },
            compat: json!({"maxTokensField":"max_tokens"}),
            thinking_level_map: json!({}),
            output_mode,
            strict_schema: false,
        },
    )
    .await
    .unwrap();
    let limits = ModelLimits {
        input_tokens: 8192,
        output_tokens: 1000,
        timeout_seconds,
        attempts: 1,
        thinking_level: "off".into(),
    };
    Configured {
        connection,
        version,
        model,
        endpoint,
        capability: cap.revision_ref,
        limits,
    }
}

pub async fn enable(db: &Database, scope: ControlScope) {
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
        .bind(scope.key())
        .fetch_one(db.pool())
        .await
        .unwrap();
    change_control(
        db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope,
            expected_revision: revision,
            enabled: true,
            reason: "Synthetic isolated proof intent".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
}

pub async fn allow(db: &Database, endpoint: Uuid, task: TaskKey, material: MaterialClass) {
    change_egress(
        db,
        &ChangeEgress {
            command_ref: Uuid::new_v4(),
            endpoint_ref: endpoint,
            task_key: task,
            material_class: material,
            expected_event_ref: None,
            allowed: true,
            reason: "Synthetic owned loopback proof only".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
}

/// One real SDK probe against a caller-owned loopback endpoint. No fabricated callability row.
pub async fn prepare_with_actual_probe(
    db: &Database,
    url: &str,
    owner: &linggan_intelligence::ai_foundation::executor::ExecutorSession,
    adapter: &PiAdapter,
) -> Configured {
    prepare_with_probe_profile(db, url, owner, adapter, OutputMode::PromptOnly).await
}

pub async fn prepare_with_probe_profile(
    db: &Database,
    url: &str,
    owner: &linggan_intelligence::ai_foundation::executor::ExecutorSession,
    adapter: &PiAdapter,
    output_mode: OutputMode,
) -> Configured {
    use linggan_intelligence::ai_foundation::{
        batch_store::{self, BatchInput, BatchKind, CreateBatch, InputRef, ProbeOperation},
        executor::{probe::execute_probe, queue::claim_next},
    };
    let model = declare_profile(db, url, 30, output_mode).await;
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(TaskKey::ModelProbe),
    ] {
        enable(db, scope).await;
    }
    allow(
        db,
        model.endpoint,
        TaskKey::ModelProbe,
        MaterialClass::SyntheticProbe,
    )
    .await;
    let current_probe_revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='model_probe'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let config = save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::ModelProbe,
            expected_revision: current_probe_revision,
            model: None,
            skill_version_ref: None,
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    batch_store::create_batch(
        db,
        &CreateBatch {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::ModelProbe,
            expected_task_revision: config.revision,
            task_config_ref: config.task_config_ref,
            kind: BatchKind::Probe,
            items: vec![BatchInput {
                item_key: "synthetic-current-key".into(),
                input: InputRef::Probe {
                    sample_ref: Uuid::new_v4(),
                    connection_version_ref: model.version,
                    model_ref: Some(model.model),
                    operation: ProbeOperation::Probe,
                    profile: None,
                },
            }],
        },
    )
    .await
    .unwrap();
    let item = claim_next(db, owner.fence()).await.unwrap().unwrap();
    execute_probe(
        db,
        &item,
        &linggan_intelligence::model_secrets::SyntheticModelSecrets,
        adapter,
    )
    .await
    .unwrap();
    model
}
