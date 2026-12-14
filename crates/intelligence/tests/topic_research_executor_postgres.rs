//! One complete topic workflow, owned PostgreSQL and synthetic loopback calls only.
#[path = "../../evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;
#[path = "support/ai_writing_fixture.rs"]
mod setup;
#[path = "support/ai_writing_endpoint.rs"]
mod wire;
use linggan_intelligence::ai_foundation::{
    TaskKey, control::BudgetPolicy,
    control_store::ControlScope,
    provider_store::MaterialClass,
    task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    topic_research as research,
};
use uuid::Uuid;
#[path = "support/topic_catalog_fixture.rs"]
mod catalog_fixture;
#[path = "support/topic_core_fixture.rs"]
mod core_fixture;
#[path = "support/content_understanding_fixture.rs"]
mod l1_setup;
#[path = "support/research_method_fixture.rs"]
mod method;
#[path = "support/late_ai_receipt.rs"]
mod late;

#[tokio::test]
#[ignore = "isolated native PostgreSQL and gated synthetic provider"]
async fn newly_published_topics_invalidate_even_an_empty_dispatch_catalog() {
    exercise("catalog_empty_then_added").await;
    exercise("catalog_extended").await;
}

#[tokio::test]
#[ignore = "isolated native PostgreSQL and synthetic provider"]
async fn invalid_research_points_keep_verified_author_assignments() {
    exercise("invalid_research_quote").await;
}

#[tokio::test]
#[ignore = "isolated native PostgreSQL and synthetic provider"]
async fn current_research_points_supply_angles_and_opportunities_with_exact_references() {
    exercise("points_success").await;
}

#[tokio::test]
#[ignore = "owned PostgreSQL and gated loopback only"]
async fn returned_topic_response_after_unknown_reuses_original_attempt_and_meter() {
    exercise("late_after_unknown").await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn topic_single_pass_publishes_one_analysis_and_assignment_per_window() {
    exercise("normal").await;
}
#[tokio::test]
#[ignore = "isolated PostgreSQL, local WeMM stub and synthetic loopback only"]
async fn topic_g4_ranks_official_author_windows_without_new_dispatches() {
    exercise("shadow").await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn topic_single_pass_invalid_response_writes_no_result_or_assignment() {
    exercise("invalid_output").await;
}
#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn unmatched_units_keep_candidates_without_creating_a_topic() {
    exercise("empty_catalog").await;
}
#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn topic_single_pass_forbids_single_work_topic_creation() {
    exercise("invalid_creation").await;
}
#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn returned_topic_response_survives_blocked_publication_and_executor_restart() {
    exercise("recover_publication").await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn returned_topic_response_can_finish_after_its_original_lease_interval() {
    exercise("slow_publication").await;
}

#[tokio::test]
#[ignore = "isolated postgres and loopback provider"]
async fn partial_window_exposes_one_assignment_and_one_rejection() {
    exercise("partial_assignment").await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn queued_retired_topic_prompt_skips_before_provider_dispatch() {
    exercise("retired_method").await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback only"]
async fn queued_v6_author_research_is_retired_without_an_attempt() {
    exercise("retired_author_v6").await;
}

async fn exercise(variant: &'static str) {
    let changing_catalog = matches!(variant, "catalog_empty_then_added" | "catalog_extended");
    let points_trial = matches!(variant, "points_success" | "invalid_research_quote");
    let invalid = changing_catalog || matches!(variant, "invalid_output" | "invalid_creation");
    let db = dossier::fixture::proof_database("topic_execution").await;
    let work = dossier::work(&db).await;
    let existing=if matches!(variant,"empty_catalog"|"catalog_empty_then_added") {None} else {Some(catalog_fixture::seed(&db,dossier::DOMAIN).await)};
    dossier::current_image_reading_with_bytes(&db, Some(core_fixture::bytes())).await;
    let late = variant == "late_after_unknown";
    let mut endpoint = wire::Endpoint::variant(late || changing_catalog, variant).await;
    let adapter = linggan_intelligence::pi_adapter::PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap().into(),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut owner = linggan_intelligence::ai_foundation::executor::ExecutorSession::acquire(
        &db,
        "synthetic-topic-probe",
        4,
    )
    .await
    .unwrap();
    let mut configured =
        setup::prepare_with_actual_probe(&db, &endpoint.url, &owner, &adapter).await;
    let l1_config = l1_setup::configure_high(&db, &configured).await;
    configured.capability = sqlx::query_scalar("SELECT m.capability_ref FROM linggan_ai_task_config t JOIN linggan_model_config m ON m.config_ref=t.model_config_ref WHERE t.task_config_ref=$1").bind(l1_config).fetch_one(db.pool()).await.unwrap();
    for control in [ControlScope::Global, ControlScope::Executor] {
        setup::enable(&db, control).await;
    }
    core_fixture::prepare(&db, work, &owner, core_fixture::CoreStorage::Direct).await;
    // Two separately stored Cores can independently match the same pre-existing definition.
    let second = if variant == "normal" {
        let package = dossier::fixture::submit_package(&db,"content_detail",serde_json::json!({"contentExternalId":"second-topic-note"}),serde_json::json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"second-topic-note"},"payload":{"title":"另一合格作品","bodyText":"另一作者的正文。结尾不能丢失🙂","authorId":"another-author"}})).await;
        let second:Uuid=sqlx::query_scalar("SELECT public_ref FROM linggan_material_content WHERE content_external_id='second-topic-note'").fetch_one(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4)").bind(Uuid::new_v4()).bind(second).bind(dossier::DOMAIN).bind(package).execute(db.pool()).await.unwrap();
        core_fixture::image(&db, "second-topic-note").await;
        core_fixture::prepare(&db, second, &owner, core_fixture::CoreStorage::Recovered).await;
        Some(second)
    } else {
        None
    };
    owner.request_drain().await.unwrap();
    owner.complete_drain().await.unwrap();
    drop(owner);
    let points_task = points_trial.then_some(TaskKey::TopicWorkResearchPoints);
    for task in research::CURRENT_TASKS.into_iter().chain(points_task) {
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
                .bind(task.as_str())
                .fetch_one(db.pool())
                .await
                .unwrap();
        save_task_config(
            &db,
            &SaveTaskConfig {
                command_ref: Uuid::new_v4(),
                task_key: task,
                expected_revision: revision,
                model: Some(ModelSelection {
                    model_ref: configured.model,
                    capability_ref: configured.capability,
                    limits: linggan_intelligence::ai_foundation::capability::ModelLimits {
                        input_tokens: 24576,
                        ..configured.limits.clone()
                    },
                }),
                skill_version_ref: None,
                material_columns: Default::default(),
                budget: BudgetPolicy::Unlimited,
            },
        )
        .await
        .unwrap();
        setup::enable(&db, ControlScope::Task(task)).await;
        setup::allow(&db, configured.endpoint, task, MaterialClass::NoteMaterial).await;
        if task == TaskKey::TopicResearch {
            setup::allow(&db, configured.endpoint, task, MaterialClass::CommentMaterial).await;
        }
    }
    for control in [ControlScope::Global, ControlScope::Executor] {
        setup::enable(&db, control).await;
    }
    let mut versions = Vec::new();
    for task in research::CURRENT_TASKS {
        versions.push(method::assign(&db, &adapter, task, "V1", None).await);
    }
    let unavailable = Uuid::new_v4();
    let mixed_selection = variant == "normal";
    if variant == "retired_method" {
        // Reproduce the historical setting before 0250. Starting freezes that
        // configuration; the ordinary V2 settings change below cannot rewrite the batch.
        sqlx::raw_sql("WITH copied AS (
          INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,skill_version_ref,execution_contract,
            material_columns,budget_mode,daily_token_limit,allowed_tools,origin,prompt_version_ref)
          SELECT gen_random_uuid(),c.task_key,c.model_config_ref,c.skill_version_ref,c.execution_contract,c.material_columns,
            c.budget_mode,c.daily_token_limit,c.allowed_tools,'seed',p.version_ref
          FROM linggan_ai_task_setting s JOIN linggan_ai_task_config c ON s.current_config_ref=c.task_config_ref
          JOIN linggan_ai_prompt_version p ON p.task_key=c.task_key AND p.version_no=1 WHERE s.task_key='topic_research'
          RETURNING task_config_ref
        ) UPDATE linggan_ai_task_setting SET current_config_ref=copied.task_config_ref,revision=revision+1,
          updated_at=scope_001_now() FROM copied WHERE task_key='topic_research'")
          .execute(db.pool()).await.unwrap();
    }
    let request = research::Start {
        command_ref: Uuid::new_v4(),
        domain_ref: dossier::DOMAIN,
        work_refs: if mixed_selection { vec![work, unavailable] } else { vec![work] },
    };
    let automatic_retry = matches!(variant, "invalid_output" | "catalog_empty_then_added");
    use linggan_intelligence::ai_foundation::topic_research_automation as automation;
    let (run_ref, stage_count) = if automatic_retry {
        let settings = automation::read(&db, dossier::DOMAIN).await.unwrap();
        automation::change(&db, &automation::Change {
            command_ref: Uuid::new_v4(), domain_ref: dossier::DOMAIN,
            expected_revision: settings.revision, enabled: true,
        }).await.unwrap();
        assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 1);
        (sqlx::query_scalar("SELECT run_ref FROM linggan_topic_research_run").fetch_one(db.pool()).await.unwrap(), 1)
    } else {
        let receipt = research::start(&db, &request).await.unwrap();
        assert_eq!(research::start(&db, &request).await.unwrap().run_ref, receipt.run_ref);
        if mixed_selection {
            let eligibility = research::read_eligibility(&db, dossier::DOMAIN, &[work, unavailable]).await.unwrap();
            assert!(eligibility[0].reason.is_none());
            assert_eq!(eligibility[1].reason.as_deref(), Some("ai_source_unavailable"));
            assert_eq!(receipt.skipped_works.len(), 1);
            assert_eq!(receipt.skipped_works[0].work_ref, unavailable);
        }
        (receipt.run_ref, receipt.stage_count)
    };
    assert_eq!(stage_count, 1);
    if variant == "retired_author_v6" {
        // Reconstruct the old persisted discriminator and manifest on the frozen
        // unattempted item. Keep the compatible prompt configuration.
        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role=replica")
            .execute(&mut *tx).await.unwrap();
        sqlx::query(
            "UPDATE linggan_ai_batch_item item
             SET input_ref=jsonb_build_object('kind','topic_research',
                     'windowRef',w.window_ref,'stageNumber',0)
             FROM linggan_topic_research_stage stage
             JOIN linggan_topic_research_window w USING(window_ref)
             WHERE stage.item_ref=item.item_ref AND w.run_ref=$1",
        ).bind(run_ref).execute(&mut *tx).await.unwrap();
        sqlx::query(
            "UPDATE linggan_topic_research_window SET input_refs=jsonb_set(
                input_refs,'{methodVersion}',to_jsonb($2::text))
             WHERE run_ref=$1",
        ).bind(run_ref).bind(linggan_intelligence::topic_map_research_analysis::METHOD_VERSION)
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
    }
    if points_trial {
        let settings = automation::read(&db, dossier::DOMAIN).await.unwrap();
        automation::change(&db, &automation::Change {
            command_ref: Uuid::new_v4(), domain_ref: dossier::DOMAIN,
            expected_revision: settings.revision, enabled: true,
        }).await.unwrap();
        assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 1);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_topic_research_result")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );
    for (i, task) in research::CURRENT_TASKS.into_iter().enumerate() {
        method::assign(&db, &adapter, task, "V2", Some(versions[i])).await;
    }
    let drain = linggan_intelligence::model_worker_drain::ModelWorkerDrain::new();
    let mut gate = if matches!(variant, "recover_publication" | "slow_publication") {
        let mut connection = db.pool().acquire().await.unwrap().detach();
        sqlx::raw_sql("CREATE FUNCTION hold_publication() RETURNS trigger LANGUAGE plpgsql AS $$
          BEGIN PERFORM pg_advisory_xact_lock(19198, 247); RETURN NEW; END $$;
          CREATE TRIGGER slow_publication BEFORE INSERT ON linggan_topic_research_stage_result
          FOR EACH ROW EXECUTE FUNCTION hold_publication();
          SELECT pg_advisory_lock(19198,247);").execute(&mut connection).await.unwrap();
        Some(connection)
    } else { None };
    let start_worker = || {
        let future = linggan_intelligence::ai_foundation::executor::service::run(
            db.clone(), "synthetic-topic-service", 4,
            std::sync::Arc::new(linggan_intelligence::model_secrets::SyntheticModelSecrets),
            adapter.clone(), drain.clone(),
        );
        tokio::spawn(async move {
            let outcome = future.await;
            if let Err(error) = &outcome { eprintln!("topic executor stopped: {error:?}"); }
            outcome
        })
    };
    if late { late::short_attempt_lease(&db).await; }
    let mut running = start_worker();
    if changing_catalog {
        endpoint.seen.take().unwrap().await.unwrap();
        catalog_fixture::seed(&db,dossier::DOMAIN).await;
        endpoint.release.take().unwrap().send(()).unwrap();
    }
    if late {
        endpoint.seen.take().unwrap().await.unwrap();
        late::wait_unknown(&db).await;
        endpoint.release.take().unwrap().send(()).unwrap();
        late::wait_reconciled(&db).await;
    }
    if let Some(connection) = gate.as_mut() {
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_ai_returned_response) AND EXISTS(
                    SELECT 1 FROM pg_locks WHERE locktype='advisory' AND classid=19198 AND objid=247 AND NOT granted)")
                    .fetch_one(&mut *connection).await.unwrap();
                if blocked { break; }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        }).await.expect("response committed before the held business projection");
        let restart = variant == "recover_publication";
        let held_seconds = if restart { 16 } else { 32 };
        tokio::time::sleep(std::time::Duration::from_secs(held_seconds)).await;
        assert!(!running.is_finished(), "business projection outlives the transport receipt deadline");
        if restart {
            running.abort();
            assert!(running.await.unwrap_err().is_cancelled());
            sqlx::query("SELECT pg_advisory_unlock(19198,247)").execute(&mut *connection).await.unwrap();
            running = start_worker();
        } else {
            sqlx::query("SELECT pg_advisory_unlock(19198,247)").execute(&mut *connection).await.unwrap();
        }
    }
    let run = wait_for(&db, run_ref, &running).await;
    if matches!(variant, "retired_method" | "retired_author_v6") {
        assert_eq!(run["stages"][0]["failureCode"], "task_retired");
        let attempts: i32 = sqlx::query_scalar(
            "SELECT c.attempt_count FROM linggan_ai_batch_item_control c
             JOIN linggan_topic_research_stage stage USING(item_ref)
             JOIN linggan_topic_research_window w USING(window_ref) WHERE w.run_ref=$1",
        ).bind(run_ref).fetch_one(db.pool()).await.unwrap();
        assert_eq!(attempts, 0);
        let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_topic_research_dispatch")
            .fetch_one(db.pool()).await.unwrap();
        assert_eq!(calls,0);
        drain.request();
        running.await.unwrap().unwrap();
        return;
    }
    assert_eq!(run["executionMode"], "single_pass");
    assert_eq!(run["windowCount"], 1);
    assert_eq!(
        run["succeededStageCount"],
        if invalid { 0 } else { 1 }
    );
    assert_eq!(run["failedStageCount"], if invalid { 1 } else { 0 });
    if changing_catalog {
        assert_eq!(run["stages"][0]["failureCode"],"topic_catalog_changed");
    }
    if variant == "invalid_creation" {
        assert_eq!(run["stages"][0]["failureCode"], "topic_assignment_source_invalid");
    }
    assert_eq!(
        run["stages"].as_array().unwrap().iter().map(|s| s["stageNumber"].as_i64().unwrap()).collect::<Vec<_>>(),
        vec![0]
    );
    let results: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_topic_research_result")
            .fetch_one(db.pool())
            .await
            .unwrap();
    let assignments: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_topic_map_unit_assignment")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(results, if invalid { 0 } else { 1 });
    if variant == "partial_assignment" { assert_eq!(run["stages"][0]["rejectedUnitCount"], 1); }
    let has_assignment = matches!(variant, "invalid_research_quote" | "points_success" | "partial_assignment" | "normal" | "shadow" | "recover_publication" | "slow_publication" | "late_after_unknown");
    assert_eq!(assignments, i64::from(has_assignment));
    let points_reference = if points_trial {
        let (reference, failure) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            loop {
                let result: Option<(Uuid, Option<String>)> = sqlx::query_as(
                    "SELECT request_ref,failure_code FROM linggan_topic_work_research_points_result",
                ).fetch_optional(db.pool()).await.unwrap();
                if let Some(result) = result { break result; }
                assert!(!running.is_finished(), "worker stopped before research points settled");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }).await.unwrap();
        assert_eq!(failure.as_deref(), (variant == "invalid_research_quote").then_some("topic_work_research_points_invalid"));
        Some(reference)
    } else {
        None
    };
    let query = serde_json::from_value(serde_json::json!({"domainRef":dossier::DOMAIN})).unwrap();
    let graph = linggan_intelligence::topic_map::read_topic_map(&db, &query)
        .await
        .unwrap();
    assert_eq!(graph.topics.len(),usize::from(existing.is_some()) + usize::from(changing_catalog),"research must not create a topic");
    if let Some(existing)=existing { assert!(graph.topics.iter().any(|topic|topic.topic_ref==existing)); }
    if !invalid {
        let research=graph.works.iter().find(|w|w.work_ref==work).unwrap().research.as_ref().unwrap();
        if variant == "normal" {
            let stored_roles: Vec<String> = sqlx::query_scalar(
                "SELECT evidence_role FROM linggan_topic_map_discussion_unit WHERE work_public_ref=$1",
            )
            .bind(work).fetch_all(db.pool()).await.unwrap();
            assert!(!stored_roles.is_empty());
            assert!(stored_roles.iter().all(|role| role == "unassessed"));
            assert_eq!(graph.topics[0].core["evidenceRoles"],
                serde_json::json!({"support":0,"challenge":0,"context":0,"unassessed":1}));
        }
        let has_points = variant == "points_success";
        if points_trial {
            let status = graph.works.iter().find(|w| w.work_ref == work).unwrap()
                .author_research_status.as_ref().unwrap();
            assert!(!status.assignment_pending);
            assert_eq!(status.research_points_pending, !has_points);
            let progress = research::read(&db, dossier::DOMAIN).await.unwrap();
            assert_eq!(progress["progress"]["workResearchPoints"]["completedReceiptCount"],
                usize::from(has_points));
            use linggan_intelligence::ai_foundation::invocation_read::{HistoryQuery, read_history};
            for task in [TaskKey::TopicResearch, TaskKey::TopicWorkResearchPoints] {
                let history = read_history(&db, &HistoryQuery {
                    task_key: Some(task), ..Default::default()
                }).await.unwrap();
                let records = history["items"].as_array().unwrap();
                assert_eq!(records.len(), 1);
                assert_eq!(records[0]["taskKey"], task.as_str());
                assert_eq!(records[0]["sourceCount"], 1);
            }
        }
        for field in ["angles", "productOpportunities", "scenes"] {
            assert_eq!(research["output"][field].as_array().unwrap().len(),usize::from(has_points),"{field}");
        }
        assert_eq!(research["output"]["journey"]["mainStage"], if has_points { "begin_practice" } else { "unclear" });
        if has_points {
            assert_research_points_references(&db, work, existing.unwrap(), points_reference.unwrap(), research).await;
        }
        if variant=="empty_catalog" {
            assert_eq!(graph.candidates.len(),1);
            assert_eq!(graph.candidates[0]["unitCount"],2);
            assert_eq!(graph.candidates[0]["workRefs"],serde_json::json!([work]));
            let supports = graph.candidates[0]["supports"].as_array().unwrap();
            assert_eq!(supports.len(),2);
            for support in supports {
                assert_eq!(support["workRef"], serde_json::json!(work));
                let citation = &support["evidence"][0];
                let fragment = research["fragments"].as_array().unwrap().iter().find(|f| f["fragmentId"] == citation["fragmentId"]).unwrap();
                let start = citation["start"].as_u64().unwrap() - fragment["start"].as_u64().unwrap();
                let length = citation["end"].as_u64().unwrap() - citation["start"].as_u64().unwrap();
                let quote: String = fragment["text"].as_str().unwrap().chars().skip(start as usize).take(length as usize).collect();
                assert_eq!(quote,"结尾不能丢失🙂");
            }
            assert!(research["core"]["units"].as_array().unwrap().iter().all(|u| u["status"]=="unmatched" && u["candidateLabel"]=="正文末尾的核对方法"));
        }
    }
    if variant == "empty_catalog" {
        let state = automation::read(&db,dossier::DOMAIN).await.unwrap();
        automation::change(&db,&automation::Change{command_ref:Uuid::new_v4(),domain_ref:dossier::DOMAIN,expected_revision:state.revision,enabled:true}).await.unwrap();
        catalog_fixture::seed(&db,dossier::DOMAIN).await;
        let mut cursor = None;
        automation::tick(&db,&mut cursor).await.unwrap();
        let next: Uuid = sqlx::query_scalar("SELECT w.run_ref FROM linggan_topic_research_window w WHERE w.input_refs ? 'definitionReassessment'").fetch_one(db.pool()).await.unwrap();
        let repaired=wait_for(&db,next,&running).await;
        let reasons: Vec<Option<String>> = sqlx::query_scalar("SELECT result->>'validationReason' FROM linggan_model_invocation WHERE task_key='topic_research' ORDER BY created_at").fetch_all(db.pool()).await.unwrap();
        assert_eq!(repaired["succeededStageCount"],1,"{repaired}; {reasons:?}");
        assert_eq!(automation::tick(&db,&mut cursor).await.unwrap(),0);
        let refreshed=linggan_intelligence::topic_map::read_topic_map(&db,&query).await.unwrap();
        let work=refreshed.works.iter().find(|w|w.work_ref==work).unwrap();
        let units=work.research.as_ref().unwrap()["core"]["units"].as_array().unwrap();
        assert_eq!(units.len(),2);
        assert!(units.iter().any(|u|u["sourceUnitId"]=="u1" && u["status"]=="matched"));
        assert_eq!(refreshed.candidates[0]["unitCount"],1);
    }
    if automatic_retry {
        let retry_ref = tokio::time::timeout(std::time::Duration::from_secs(85), async {
            loop {
                let retry: Option<Uuid> = sqlx::query_scalar("SELECT run_ref FROM linggan_topic_research_run WHERE run_ref<>$1")
                    .bind(run_ref).fetch_optional(db.pool()).await.unwrap();
                if let Some(retry) = retry {
                    break retry;
                }
                assert!(!running.is_finished(), "AI worker stopped before the retry cycle");
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }).await.expect("the worker should create a retry after the backoff");
        let retry = wait_for(&db, retry_ref, &running).await;
        if changing_catalog {
            assert_eq!(retry["succeededStageCount"], 1);
            let fresh: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_topic_map_unit_assignment").fetch_one(db.pool()).await.unwrap();
            assert_eq!(fresh,1);
        } else {
            assert_eq!(retry["failedStageCount"],1);
            tokio::time::sleep(std::time::Duration::from_secs(66)).await;
        }
        let invocations: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation WHERE task_key='topic_research'")
            .fetch_one(db.pool()).await.unwrap();
        assert_eq!(invocations, 2, "the invalid output permits a single auditable retry");
    }
    if let Some(second) = second {
        // A recovered-only L1 must pass the automatic scan, source qualification
        // and frozen-window restore using its original analysis identity.
        use linggan_intelligence::ai_foundation::topic_research_automation as automation;
        let settings = automation::read(&db, dossier::DOMAIN).await.unwrap();
        automation::change(&db, &automation::Change {
            domain_ref: dossier::DOMAIN,
            enabled: true,
            expected_revision: settings.revision,
            command_ref: Uuid::new_v4(),
        }).await.unwrap();
        let mut cursor = None;
        automation::tick(&db, &mut cursor).await.unwrap();
        let (second_run, core_ref): (Uuid, String) = sqlx::query_as(
            "SELECT run_ref,input_refs#>>'{coverage,coreRef}' FROM linggan_topic_research_window WHERE work_ref=$1"
        ).bind(second).fetch_one(db.pool()).await.unwrap();
        let recovered: Uuid = sqlx::query_scalar(
            "SELECT request_ref FROM linggan_content_understanding_offline_recovery WHERE work_ref=$1"
        ).bind(second).fetch_one(db.pool()).await.unwrap();
        assert_eq!(core_ref, recovered.to_string());
        assert_eq!(automation::tick(&db, &mut cursor).await.unwrap(), 0);
        let run = wait_for(&db, second_run, &running).await;
        assert_eq!(run["succeededStageCount"], 1);
        assert_eq!(run["failedStageCount"], 0);
        let topics: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_topic_workspace w JOIN LATERAL(SELECT domain_ref FROM linggan_topic_map_binding WHERE topic_ref=w.topic_ref ORDER BY version DESC LIMIT 1)b ON true WHERE b.domain_ref=$1",
        )
        .bind(dossier::DOMAIN)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(topics, 1, "a second work must match the accepted topic");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM linggan_topic_map_unit_assignment"
            )
            .fetch_one(db.pool())
            .await
            .unwrap(),
            2
        );
    }
    if matches!(variant, "recover_publication" | "slow_publication") {
        let charges: Vec<i64> = sqlx::query_scalar("SELECT charged_tokens FROM linggan_model_invocation WHERE task_key='topic_research'")
            .fetch_all(db.pool()).await.unwrap();
        assert_eq!(charges, vec![26], "one returned provider usage record across local persistence retries");
    }
    if variant == "shadow" {
        assert_topic_g4_author(&db, existing.unwrap()).await;
    }
    let requests = endpoint.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), if matches!(variant,"normal"|"empty_catalog") || automatic_retry || points_trial { 3 } else { 2 });
    let first_topic = requests.iter().find(|r| wire::text(r, "system").contains("SKILL V1"))
        .expect("the original author assignment uses its frozen Skill");
    let system = wire::text(first_topic, "system");
    assert!(!system.contains("METHOD V2") && !system.contains("SKILL V2"));
    let packet: serde_json::Value = serde_json::from_str(&wire::text(first_topic, "user")).unwrap();
    assert_eq!(packet["packet"]["contract"], "topic-map.assignment-unit.v1");
    if matches!(variant, "normal" | "empty_catalog") || automatic_retry {
        let system = wire::text(&requests[2], "system");
        assert!(system.contains("SKILL V2"), "{system}");
        assert!(!system.contains("METHOD V1") && !system.contains("SKILL V1"));
    }
    drain.request();
    running.await.unwrap().unwrap();
    endpoint.finish().await;
}

async fn assert_topic_g4_author(db: &linggan_storage_postgres::Database, topic: Uuid) {
    use linggan_intelligence::{
        ai_foundation::topic_g4_shadow::{Selection, WorkQueue, receipt, run_once, status},
        pi_adapter::PiAdapter,
    };
    use serde_json::{json, to_value};

    let selection = Selection {
        domain: dossier::DOMAIN,
        since: None,
        max_windows: 1,
    };
    let adapter = PiAdapter::configured_with_test_embedding(
        "/usr/bin/python3".into(),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/wemm_stub.py"),
    );
    let window: Uuid = sqlx::query_scalar("SELECT window_ref FROM linggan_topic_research_result")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let original: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('result',r.core_json,'dispatch',d.context)
         FROM linggan_topic_research_result r JOIN linggan_topic_research_dispatch d USING(invocation_ref)",
    ).fetch_one(db.pool()).await.unwrap();
    let before = to_value(status(db, &selection).await.unwrap()).unwrap();
    assert_eq!(before["missingVectors"], 1);
    assert_eq!(before["pendingWindows"], 1);
    let generation = WorkQueue::pending(db, dossier::DOMAIN).await.unwrap().unwrap();
    assert!(generation >= 2, "both catalog publication and acceptance enqueue work");
    assert_eq!(
        receipt(db, dossier::DOMAIN, window).await.unwrap()["outcome"],
        "not_observed"
    );
    let failed = to_value(
        run_once(
            db,
            &adapter.clone().with_test_wemm_model("fail".into()),
            &selection,
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(failed["outcome"], "encoder_unavailable");
    assert_eq!(
        to_value(status(db, &selection).await.unwrap()).unwrap(),
        before
    );

    let applied = to_value(run_once(db, &adapter, &selection).await.unwrap()).unwrap();
    assert_eq!(applied["vectorsWritten"], 1);
    assert_eq!(applied["rankedWritten"], 1);
    let proof = receipt(db, dossier::DOMAIN, window).await.unwrap();
    assert_eq!(proof["sourceKind"], "author");
    assert_eq!(proof["catalogSize"], 1);
    assert_eq!(proof["rankings"][0]["recordedStatus"], "matched");
    assert_eq!(proof["rankings"][0]["ranking"]["recordedMatchRank"], 1);
    assert_eq!(
        proof["rankings"][0]["ranking"]["catalogOrder"][0]["topicRef"],
        json!(topic)
    );

    let reapplied = to_value(run_once(db, &adapter, &selection).await.unwrap()).unwrap();
    assert_eq!(reapplied["vectorsWritten"], 0);
    assert_eq!(reapplied["rankedWritten"], 0);
    assert_eq!(receipt(db, dossier::DOMAIN, window).await.unwrap(), proof);
    let after: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('result',r.core_json,'dispatch',d.context)
         FROM linggan_topic_research_result r JOIN linggan_topic_research_dispatch d USING(invocation_ref)",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(after, original);

    catalog_fixture::seed(db, dossier::DOMAIN).await;
    let newer_generation = WorkQueue::pending(db, dossier::DOMAIN).await.unwrap().unwrap();
    assert!(newer_generation > generation);
    WorkQueue::acknowledge(db, dossier::DOMAIN, generation).await.unwrap();
    assert_eq!(WorkQueue::pending(db, dossier::DOMAIN).await.unwrap(), Some(newer_generation));
    let stale = receipt(db, dossier::DOMAIN, window).await.unwrap();
    assert_eq!(stale["outcome"], "catalog_changed");
    assert!(stale["rankings"].is_null());
}

async fn assert_research_points_references(
    db: &linggan_storage_postgres::Database,
    work: Uuid,
    topic: Uuid,
    reference: Uuid,
    research: &serde_json::Value,
) {
    use linggan_intelligence::topic_map::{TopicMapCommand, read_saved_alternative, save_topic_map_command};
    let definition = sqlx::query_scalar(
        "SELECT definition_ref FROM linggan_topic_definition WHERE topic_ref=$1 ORDER BY version DESC LIMIT 1",
    ).bind(topic).fetch_one(db.pool()).await.unwrap();
    for (key, product) in [("angles", false), ("productOpportunities", true)] {
        let item = &research["output"][key][0];
        assert_eq!(item["researchPointsRef"], serde_json::json!(reference));
        assert!(item.get("researchResultRef").is_none());
        let command = TopicMapCommand::SaveAlternative {
            idempotency_key: format!("synthetic-research-points-{key}"),
            domain_ref: dossier::DOMAIN,
            topic_ref: Some(topic),
            definition_ref: Some(definition),
            title: "合成来源验证".into(),
            angle: "验证旧新引用分别可读".into(),
            rationale: "合成测试使用精确作品研究要点来源".into(),
            evidence_work_refs: vec![work],
            method_version: item["researchMethodVersion"].as_str().unwrap().into(),
            research_result_ref: None,
            research_points_ref: Some(reference),
            research_angle_index: (!product).then_some(0),
            research_opportunity_index: product.then_some(0),
        };
        let mut missing_source = command.clone();
        if let TopicMapCommand::SaveAlternative {
            research_points_ref, research_angle_index, research_opportunity_index, ..
        } = &mut missing_source {
            *research_points_ref = None;
            *research_angle_index = None;
            *research_opportunity_index = None;
        }
        assert!(save_topic_map_command(db, &missing_source).await.is_err());
        let receipt = save_topic_map_command(db, &command).await.unwrap();
        let saved = read_saved_alternative(db, dossier::DOMAIN, receipt.subject_ref.unwrap()).await.unwrap();
        assert_eq!(saved.research_manifest["researchPointsRef"], serde_json::json!(reference));
        assert_eq!(saved.kind, if product { "product_research" } else { "angle" });
        assert_eq!(saved.source_state, "available");
        assert!(saved.fragments.iter().any(|f| f.work_ref == work && !f.cited_ranges.is_empty()));
    }
}

async fn wait_for(
    db: &linggan_storage_postgres::Database,
    run_ref: Uuid,
    running: &tokio::task::JoinHandle<
        Result<linggan_intelligence::ai_foundation::executor::service::DrainReceipt, linggan_intelligence::ai_foundation::executor::ExecutorError>,
    >,
) -> serde_json::Value {
    tokio::time::timeout(std::time::Duration::from_secs(25), async {
        loop {
            let progress = research::read(db, dossier::DOMAIN).await.unwrap();
            let run = progress["runs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|run| run["runRef"] == run_ref.to_string())
                .unwrap()
                .clone();
            if run["pendingStageCount"] == 0 {
                return run;
            }
            assert!(!running.is_finished(), "executor stopped");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

#[test]
#[ignore = "synthetic endpoint contract fixture only"]
fn synthetic_topic_response_matches_comment_and_reassignment_units() {
    let prompt = |mode: &str, definitions: serde_json::Value, units: serde_json::Value| {
        serde_json::json!({"packet":{"contract":"topic-map.assignment.v2","input":{
            "mode":mode,"definitions":definitions,"units":units}}})
        .to_string()
    };
    let candidate = serde_json::json!([{"topicRef":"topic-1","definitionRef":"definition-1"}]);
    let units = serde_json::json!([
        {"discussionIndex":3,"evidence":[{"fragmentId":"fragment-1"}]},
        {"discussionIndex":7,"evidence":[]}
    ]);
    for mode in ["comment", "reassignment"] {
        let output =
            wire::topic_response(&prompt(mode, candidate.clone(), units.clone())).unwrap();
        assert_eq!(output["contract"], "topic-map.assignment.v2");
        assert_eq!(output["research"], serde_json::Value::Null);
        let decisions = output["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 2, "{mode}");
        assert_eq!(
            (
                decisions[0]["discussionIndex"].as_i64(),
                decisions[0]["status"].as_str()
            ),
            (Some(3), Some("matched")),
            "{mode}"
        );
        assert_eq!(decisions[0]["matches"][0]["topicRef"], "topic-1");
        assert_eq!(
            (
                decisions[1]["discussionIndex"].as_i64(),
                decisions[1]["status"].as_str()
            ),
            (Some(7), Some("uncertain")),
            "{mode}"
        );
        assert!(decisions
            .iter()
            .all(|decision| decision["candidateLabel"].is_null()));
    }
    let unmatched =
        wire::topic_response(&prompt("comment", serde_json::json!([]), units)).unwrap();
    assert_eq!(unmatched["decisions"][0]["status"], "unmatched");
    assert!(unmatched["decisions"][0]["candidateLabel"].is_string());
    assert_eq!(unmatched["decisions"][1]["status"], "uncertain");
    assert_eq!(
        wire::topic_response(&prompt("author", candidate, serde_json::json!([]))),
        None
    );
}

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

#[path = "support/topic_resolution_order.rs"]
mod resolution_order;
