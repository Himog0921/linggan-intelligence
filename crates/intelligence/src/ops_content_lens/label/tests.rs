use super::*;
use crate::{
    ai_foundation::{
        capability::ModelLimits,
        control::BudgetPolicy,
        control_store::ControlScope,
        executor::ExecutorSession,
        provider_store::MaterialClass,
        store::FoundationError,
        task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    },
    ops_content_lens::{load_taxonomy_file, taxonomy::tests::synthetic_taxonomy},
    ops_ledger::{apply_ops_import, preview_ops_import},
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use serde_json::{Value, json};
use std::path::PathBuf;
use uuid::Uuid;
#[path = "../../../../../apps/api/src/local_web/full_schema_fixture.rs"]
mod fixture;
#[path = "../../../tests/support/ops_export_fixture.rs"]
mod ops;
#[path = "../../../tests/support/ai_writing_fixture.rs"]
mod setup;
#[path = "../../../tests/support/ai_writing_endpoint.rs"]
mod wire;

#[test]
fn blind_payload_and_atomic_output_contract() {
    let taxonomy = synthetic_taxonomy();
    let titles = [
        Title {
            title_key: "one".into(),
            title: "标题".into(),
        },
        Title {
            title_key: "two".into(),
            title: "另一个标题".into(),
        },
    ];
    let input = payload(&taxonomy, &titles);
    assert_eq!(input.as_object().unwrap().len(), 2);
    assert_eq!(input["titles"][0], json!({"titleKey":"one","title":"标题"}));
    let row = |k: &str| json!({"titleKey":k,"moment":"other","situation":"other","offer":"other","audience":"other","confidence":"low"});
    let accept = |rows: Value| {
        accepted_labels(&json!({"labels":rows}).to_string(), &taxonomy, &titles).is_some()
    };
    assert!(accept(json!([row("two"), row("one")])));
    for bad in [
        json!([row("one")]),
        json!([row("one"), row("three")]),
        json!([row("one"), row("one")]),
    ] {
        assert!(!accept(bad));
    }
    let mut bad = row("two");
    bad["offer"] = json!("no_such_value");
    assert!(!accept(json!([row("one"), bad])));
}

async fn import(db: &Database, titles: &[&str]) {
    let mut export = ops::first_export();
    export.daily.clear();
    export.publications = titles
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let date = "2026-09-03T05:00:00.000Z";
            let mut p = ops::publication(
                &format!("lens-{i}"),
                Some(("acc-1", "SYNTHETIC 账号甲")),
                "xhs",
                &ops::xhs_note(&format!("{:024x}", i + 1)),
                date,
                Some(987654),
            );
            p["title"] = json!(title);
            p
        })
        .collect();
    let request = export.request("2026-10-12T22:43:00+08:00");
    let preview = preview_ops_import(db, &request).await.unwrap();
    apply_ops_import(db, &request, &preview.preview_hash)
        .await
        .unwrap();
}

async fn taxonomy(db: &Database) {
    let mut body = synthetic_taxonomy();
    body["moment"][0]["example_ids"] = json!(["T0001"]);
    let dir = std::env::temp_dir().join(format!("ops-lens-example-{}", Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("taxonomy.json");
    std::fs::write(&path, body.to_string()).unwrap();
    std::fs::write(
        dir.join("titles.jsonl"),
        json!({"id":"T0001","title":"样例 A!"}).to_string(),
    )
    .unwrap();
    let receipt = load_taxonomy_file(db, &path).await.unwrap();
    let stored:bool=sqlx::query_scalar("SELECT body->'moment'->0->'example_ids'->>0=linggan_ops_lens_title_key('样例A') FROM linggan_ops_lens_definition WHERE definition_ref=$1")
        .bind(receipt.definition_ref).fetch_one(db.pool()).await.unwrap();
    assert!(stored);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "owned PostgreSQL and local loopback provider"]
async fn own_titles_stay_review_only_even_with_endpoint_permission() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let db = isolated_proof_schema(&url, "ops_lens_label", fixture::FULL_MIGRATIONS)
        .await
        .unwrap();
    taxonomy(&db).await;
    // Exercise a multi-shard plan without changing the v1 seed.
    sqlx::raw_sql("WITH v AS (INSERT INTO linggan_ops_lens_definition(definition_ref,kind,version,body,created_by)
      SELECT gen_random_uuid(),'metric',2,body || '{\"label_batch_size\":2}'::jsonb,'synthetic' FROM linggan_ops_lens_definition WHERE kind='metric' AND version=1 RETURNING definition_ref)
      UPDATE linggan_ops_lens_definition_current SET definition_ref=v.definition_ref FROM v WHERE kind='metric'").execute(db.pool()).await.unwrap();
    let initial = ["样例 A!", "样例A", "合成乙", "合成丙"];
    import(&db, &initial).await;
    let endpoint = wire::Endpoint::start(false).await;
    let adapter = PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap().into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut owner = ExecutorSession::acquire(&db, "synthetic-label-configuration", 4)
        .await
        .unwrap();
    let model = setup::prepare_with_actual_probe(&db, &endpoint.url, &owner, &adapter).await;
    owner.request_drain().await.unwrap();
    owner.complete_drain().await.unwrap();
    drop(owner);
    let revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='ops_title_label'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    save_task_config(
        &db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TASK,
            expected_revision: revision,
            model: Some(ModelSelection {
                model_ref: model.model,
                capability_ref: model.capability,
                limits: ModelLimits {
                    input_tokens: 24576,
                    ..model.limits
                },
            }),
            skill_version_ref: None,
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    setup::enable(&db, ControlScope::Task(TASK)).await;
    let plan = plan(&db).await.unwrap();
    assert_eq!(
        (plan.total_titles, plan.pending_titles, plan.shards),
        (3, 3, 2)
    );
    let probe_count = endpoint.requests.lock().unwrap().len();
    assert!(probe_count > 0);
    let command = Uuid::new_v4();
    for permitted in [false, true] {
        if permitted {
            setup::allow(&db, model.endpoint, TASK, MaterialClass::OwnPublishedTitle).await;
        }
        assert!(matches!(
            start(&db, command).await,
            Err(FoundationError::AdmissionDenied(reasons))
                if reasons == ["own_publication_review_only"]
        ));
        let persisted: (bool, bool, bool) = sqlx::query_as(
            "SELECT EXISTS(SELECT FROM linggan_ai_command WHERE command_ref=$1),
                    EXISTS(SELECT FROM linggan_ai_batch WHERE task_key='ops_title_label'),
                    EXISTS(SELECT FROM linggan_ops_lens_label_run)",
        )
        .bind(command)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(persisted, (false, false, false));
        assert_eq!(endpoint.requests.lock().unwrap().len(), probe_count);
    }
    endpoint.finish().await;
}
