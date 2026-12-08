//! Owned PostgreSQL and loopback Pi proof for the manual three-image OCR path.
#![recursion_limit = "256"]
#[path = "support/ocr_audit_endpoint.rs"]
mod endpoint;
#[path = "../../../crates/intelligence/tests/support/content_workbench_fixture.rs"]
mod fixture;
#[path = "ocr_recognition_postgres/human_review.rs"]
mod human_review;
#[path = "support/ocr_image_fixture.rs"]
mod ocr;
#[path = "../../../crates/intelligence/tests/support/ai_writing_fixture.rs"]
mod setup;
use linggan_intelligence::{
    ai_foundation::{
        TaskKey,
        batch_control::{CancelBatch, cancel_batch},
        control::BudgetPolicy,
        control_store::ControlScope,
        executor::{ExecutorSession, ocr_recognition, queue},
        ocr_recognition::{StartRun, read_run, start_run},
        prompt::{self, ActivatePrompt, SavePrompt},
        provider_store::MaterialClass,
        skill_binding::{ActivateSkill, activate_skill},
        skill_package::{Encoding, SkillPackage, UploadFile},
        skill_store::{ImportSkill, import_skill},
        task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    },
    model_secrets::SyntheticModelSecrets,
    pi_adapter::PiAdapter,
};
use std::path::PathBuf;
use uuid::Uuid;
fn adapter() -> PiAdapter {
    PiAdapter::configured_with_test_command(
        PathBuf::from(std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap()),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../pi-adapter/src/adapter.mjs"),
    )
}
fn selected_slots(ready: &serde_json::Value) -> Vec<String> {
    ready["scope"]["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|image| image["slotKey"].as_str().unwrap().to_owned())
        .collect()
}
fn image(seed: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[seed, 0, 0, 0, seed, 0, 0, 0, seed, seed, seed, seed])
        .unwrap();
    drop(writer);
    out
}
async fn configure_recognition(
    db: &linggan_storage_postgres::Database,
    endpoint: &str,
    owner: &ExecutorSession,
    adapter: &PiAdapter,
) -> setup::Configured {
    let model = setup::prepare_with_actual_probe(db, endpoint, owner, adapter).await;
    let revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='ocr_recognition'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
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
    setup::enable(db, ControlScope::Task(TaskKey::OcrRecognition)).await;
    setup::allow(
        db,
        model.endpoint,
        TaskKey::OcrRecognition,
        MaterialClass::ManualOcrImage,
    )
    .await;
    model
}
#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn ocr_prompt_and_skill_versions_are_frozen_and_independently_switchable() {
    let db = fixture::db("ocr_prompt_switch").await;
    let first_work = ocr::admit(&db, "ocr-prompt-first", 1, &image(21), "image/png").await;
    let second_work = ocr::admit(&db, "ocr-prompt-second", 1, &image(22), "image/png").await;
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-prompt-switch", 4)
        .await
        .unwrap();
    let model = configure_recognition(&db, &wire.url, &owner, &adapter).await;
    let initial = prompt::read(&db, TaskKey::OcrRecognition).await.unwrap();
    let initial_prompt: Uuid = initial["activeVersionRef"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let skill = import_skill(&db, &adapter, &ImportSkill {
        command_ref: Uuid::new_v4(), expected_version_ref: None,
        package: SkillPackage { directory: "ocr-method".into(), files: vec![UploadFile {
            path: "SKILL.md".into(), encoding: Encoding::Utf8,
            content: "---\nname: ocr-method\ndescription: Synthetic OCR method\n---\nSYNTHETIC OCR SKILL\n".into(),
        }] },
    }).await.unwrap();
    let revision = initial["revision"].as_i64().unwrap();
    let candidate = save_task_config(
        &db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_revision: revision,
            model: Some(ModelSelection {
                model_ref: model.model,
                capability_ref: model.capability,
                limits: model.limits.clone(),
            }),
            skill_version_ref: Some(skill.version_ref),
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    let binding = activate_skill(
        &db,
        &ActivateSkill {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_task_revision: revision,
            expected_binding_revision: 0,
            candidate_config_ref: candidate.task_config_ref,
            trial_comparison_ref: None,
            reason: "synthetic OCR method".into(),
        },
    )
    .await
    .unwrap();
    let ready = read_run(&db, first_work).await.unwrap();
    start_run(
        &db,
        first_work,
        &StartRun {
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
            slot_keys: selected_slots(&ready),
        },
    )
    .await
    .unwrap();
    let saved = prompt::save(
        &db,
        &SavePrompt {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_task_revision: binding.task_revision,
            system_text: "SYNTHETIC SYSTEM V2".into(),
            instruction_text: "SYNTHETIC INSTRUCTION V2".into(),
        },
    )
    .await
    .unwrap();
    let activated = prompt::activate(
        &db,
        &ActivatePrompt {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_task_revision: binding.task_revision,
            version_ref: saved.version_ref,
        },
    )
    .await
    .unwrap();
    let ready = read_run(&db, second_work).await.unwrap();
    start_run(
        &db,
        second_work,
        &StartRun {
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
            slot_keys: selected_slots(&ready),
        },
    )
    .await
    .unwrap();
    for _ in 0..2 {
        let item = queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .unwrap();
        ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
            .await
            .unwrap();
    }
    let requests = wire.requests.lock().unwrap().clone();
    let visuals: Vec<_> = requests
        .iter()
        .filter(|request| {
            endpoint::text(request, "user")
                .contains(linggan_intelligence::ocr_recognition_schema::CONTRACT)
        })
        .collect();
    assert_eq!(visuals.len(), 2);
    assert!(endpoint::text(visuals[0], "system").contains("SYNTHETIC OCR SKILL"));
    assert!(!endpoint::text(visuals[0], "system").contains("SYNTHETIC SYSTEM V2"));
    assert!(endpoint::text(visuals[1], "system").contains("SYNTHETIC OCR SKILL"));
    assert!(endpoint::text(visuals[1], "system").contains("SYNTHETIC SYSTEM V2"));
    assert!(endpoint::text(visuals[1], "user").contains("SYNTHETIC INSTRUCTION V2"));
    let skill_after_prompt = activate_skill(
        &db,
        &ActivateSkill {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_task_revision: activated.task_revision,
            expected_binding_revision: binding.binding_revision,
            candidate_config_ref: candidate.task_config_ref,
            trial_comparison_ref: None,
            reason: "reuse old skill candidate".into(),
        },
    )
    .await
    .unwrap();
    let retained_prompt: Uuid = sqlx::query_scalar(
        "SELECT prompt_version_ref FROM linggan_ai_task_config WHERE task_config_ref=$1",
    )
    .bind(skill_after_prompt.task_config_ref)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        retained_prompt, saved.version_ref,
        "switching skill must not restore an old prompt"
    );
    let rollback = prompt::activate(
        &db,
        &ActivatePrompt {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
            expected_task_revision: skill_after_prompt.task_revision,
            version_ref: initial_prompt,
        },
    )
    .await
    .unwrap();
    let preserved: Option<Uuid> = sqlx::query_scalar(
        "SELECT skill_version_ref FROM linggan_ai_task_config WHERE task_config_ref=$1",
    )
    .bind(rollback.task_config_ref)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(preserved, Some(skill.version_ref));
    wire.finish().await;
}
#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn manual_ocr_three_synthetic_images_are_frozen_sequential_and_readable() {
    let db = fixture::db("ocr_recognition_owned").await;
    let work_key = "ocr-recognition-three-synthetic";
    let work = ocr::admit(&db, work_key, 1, &image(1), "image/png").await;
    ocr::admit(&db, work_key, 2, &image(2), "image/png").await;
    ocr::admit(&db, work_key, 3, &image(3), "image/png").await;
    let unconfigured = read_run(&db, work).await.unwrap();
    assert_eq!(unconfigured["state"], "unavailable");
    assert_eq!(
        unconfigured["unavailableReason"], "图片文字识别尚未配置可用模型或端点。",
        "an empty model selection is configuration state, not a database read failure"
    );
    let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(calls, 0, "reading unconfigured OCR never calls a model");
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let mut owner = ExecutorSession::acquire(&db, "synthetic-manual-ocr", 4)
        .await
        .unwrap();
    let model = setup::prepare_with_actual_probe(&db, &wire.url, &owner, &adapter).await;
    let revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='ocr_recognition'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let configured = save_task_config(
        &db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::OcrRecognition,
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
    let disabled = read_run(&db, work).await.unwrap();
    assert_eq!(disabled["state"], "unavailable");
    assert!(
        disabled["unavailableReason"]
            .as_str()
            .unwrap()
            .contains("开关"),
        "GET must expose the current disabled task switch before offering a start action"
    );
    setup::enable(&db, ControlScope::Task(TaskKey::OcrRecognition)).await;
    setup::allow(
        &db,
        model.endpoint,
        TaskKey::OcrRecognition,
        MaterialClass::ManualOcrImage,
    )
    .await;
    let ready = read_run(&db, work).await.unwrap();
    assert_eq!(ready["state"], "ready");
    let scope = ready["scope"]["sha256"].as_str().unwrap().to_owned();
    assert!(
        matches!(
            start_run(
                &db,
                work,
                &StartRun {
                    command_ref: Uuid::new_v4(),
                    expected_scope_sha256: scope.clone(),
                    slot_keys: vec![],
                }
            )
            .await,
            Err(linggan_intelligence::ai_foundation::store::FoundationError::Invalid)
        ),
        "an empty selection cannot silently widen to all images"
    );
    let request = StartRun {
        slot_keys: selected_slots(&ready),
        command_ref: Uuid::new_v4(),
        expected_scope_sha256: scope,
    };
    let receipt = start_run(&db, work, &request).await.unwrap();
    assert_eq!(
        start_run(&db, work, &request).await.unwrap(),
        receipt,
        "same command only replays"
    );
    assert_eq!(read_run(&db, work).await.unwrap()["completedImages"], 0);
    for expected in 0..3 {
        let item = queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .expect("next sequential item");
        assert_eq!(item.task_key, TaskKey::OcrRecognition);
        assert_eq!(item.position, expected);
        ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
            .await
            .unwrap();
        let progress = read_run(&db, work).await.unwrap();
        assert_eq!(progress["completedImages"], expected + 1);
        assert_eq!(progress["totalImages"], 3);
        assert_eq!(
            progress["state"],
            if expected == 2 {
                "succeeded"
            } else {
                "running"
            },
            "100% is observable only after the third receipt transaction"
        );
    }
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none()
    );
    let run = read_run(&db, work).await.unwrap();
    assert_eq!(run["state"], "succeeded");
    assert_eq!(run["completedImages"], 3);
    assert_eq!(run["totalImages"], 3);
    assert_eq!(run["images"].as_array().unwrap().len(), 3);
    assert!(run.get("coverTitle").is_none());
    let images = run["images"].as_array().unwrap();
    assert!(
        images[1]["ordinal"].is_null(),
        "a partial observation does not invent a page number"
    );
    assert!(
        images[1]["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["text"] == "42")
    );
    assert!(
        images[1]["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["issues"].as_array().is_none_or(|i| i.is_empty())),
        "clear body/brand/action regions do not manufacture uncertainty"
    );
    let current_count:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_material_unit WHERE content_public_ref=$1 AND kind='image' AND current_reading_ref IS NOT NULL").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        current_count, 3,
        "successful cloud recognition publishes actual canonical readings"
    );
    assert!(
        images
            .iter()
            .all(|image| image["readingRef"].is_string() && image["isCurrent"] == true)
    );
    let dossier = linggan_evidence::research_dossier::read(&db, work)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        dossier
            .materials
            .iter()
            .filter(|u| u["kind"] == "image" && u["currentRevisionRef"].is_string())
            .count(),
        3
    );
    let context = linggan_evidence::research_dossier::context_sources(&dossier);
    let context_json = serde_json::to_string(&context).unwrap();
    assert!(context_json.contains("image_visual_description"));
    assert!(context_json.contains("合成图形位于文字右侧"));
    assert!(context_json.contains("合成图片边缘已裁切，范围未知"));
    assert!(
        dossier
            .materials
            .iter()
            .filter(|m| m["kind"] == "image")
            .all(|m| {
                m["blocks"].as_array().unwrap().iter().any(|b| {
                    b["contentType"] == "visual_description"
                        && b["speaker"] == "unconfirmed"
                        && b["regionLabel"] == "合成图片中部"
                })
            })
    );
    linggan_evidence::ensure_media_processing_work(&db)
        .await
        .unwrap();
    let rescheduled:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_media_processing_work work JOIN linggan_media_processing_job job USING(job_ref) WHERE job.processor_version LIKE 'cloud-manual-%'").fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        rescheduled, 0,
        "completed manual vision jobs never become automatic local OCR jobs"
    );
    assert_eq!(
        run["scope"]["images"].as_array().unwrap().len(),
        3,
        "terminal results expose a fresh scope for an explicit new run"
    );
    assert!(
        run["images"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["rawJson"].is_string() && i["usage"]["measuredTokens"].is_number())
    );
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        4,
        "one provider probe plus exact three images"
    );
    let raw_paths:Vec<String>=sqlx::query_scalar("SELECT storage_key FROM linggan_media_derivative WHERE storage_key LIKE 'ocr/manual/%' ORDER BY storage_key").fetch_all(db.pool()).await.unwrap();
    assert_eq!(raw_paths.len(), 3);
    for path in raw_paths {
        let raw: serde_json::Value = serde_json::from_slice(
            &std::fs::read(
                PathBuf::from(std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT").unwrap()).join(path),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            raw["regions"].is_array(),
            "raw provider JSON is actually persisted"
        );
    }
    let layouts:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_media_ocr_layout WHERE engine='cloud_manual' AND content_public_ref=$1").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(layouts, 3);
    assert_eq!(configured.task_key, TaskKey::OcrRecognition);
    if let Some(binary) = std::env::var_os("OCR_AUDIT_BROWSER_PROOF_BINARY") {
        let out = PathBuf::from(std::env::var_os("OCR_AUDIT_PROOF_OUTPUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        let release = out.join("release-second");
        let _ = std::fs::remove_file(&release);
        let browser_wire = endpoint::Endpoint::start_browser_second_gate(release).await;
        let browser_work_key = "ocr-recognition-browser-synthetic";
        let browser_work =
            ocr::admit_with_slot_role(&db, browser_work_key, 1, &image(11), "image/png", "cover")
                .await;
        ocr::admit(&db, browser_work_key, 2, &image(12), "image/png").await;
        ocr::admit(&db, browser_work_key, 3, &image(13), "image/png").await;
        let browser_package: Uuid = sqlx::query_scalar(
            "SELECT package_ref FROM linggan_material_media_origin
             WHERE content_public_ref=$1 ORDER BY source_generation DESC LIMIT 1",
        )
        .bind(browser_work)
        .fetch_one(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
             VALUES($1,$2,$3,'primary','legacy_domain_migration',$4)",
        )
        .bind(Uuid::new_v4())
        .bind(browser_work)
        .bind(fixture::dossier::DOMAIN)
        .bind(browser_package)
        .execute(db.pool())
        .await
        .unwrap();
        // The model is reprobed against this new loopback endpoint; it is still entirely
        // synthetic, and it proves the browser's settings save does not create the OCR run.
        let browser_model =
            setup::prepare_with_actual_probe(&db, &browser_wire.url, &owner, &adapter).await;
        let revision: i64 = sqlx::query_scalar(
            "SELECT revision FROM linggan_ai_task_setting WHERE task_key='ocr_recognition'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        save_task_config(
            &db,
            &SaveTaskConfig {
                command_ref: Uuid::new_v4(),
                task_key: TaskKey::OcrRecognition,
                expected_revision: revision,
                model: Some(ModelSelection {
                    model_ref: browser_model.model,
                    capability_ref: browser_model.capability,
                    limits: browser_model.limits.clone(),
                }),
                skill_version_ref: None,
                material_columns: Default::default(),
                budget: BudgetPolicy::Unlimited,
            },
        )
        .await
        .unwrap();
        setup::allow(
            &db,
            browser_model.endpoint,
            TaskKey::OcrRecognition,
            MaterialClass::ManualOcrImage,
        )
        .await;
        assert_eq!(read_run(&db, browser_work).await.unwrap()["state"], "ready");
        std::fs::write(
            out.join("recognition-fixture.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "schema":"ocr_recognition_owned",
                "domain":fixture::dossier::DOMAIN,
                "workRef":browser_work,
            }))
            .unwrap(),
        )
        .unwrap();
        let worker_db = db.clone();
        let worker_fence = owner.fence();
        let worker_adapter = adapter.clone();
        let mut worker = tokio::spawn(async move {
            for position in 0..3 {
                let item = loop {
                    if let Some(item) = queue::claim_next(&worker_db, worker_fence).await.unwrap() {
                        break item;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                };
                assert_eq!(item.position, position);
                ocr_recognition::execute(
                    &worker_db,
                    &item,
                    &SyntheticModelSecrets,
                    &worker_adapter,
                )
                .await
                .unwrap();
            }
        });
        let proof = "local_web::ocr_recognition_browser_tests::owned_manual_ocr_real_ui";
        let listed = tokio::process::Command::new(&binary)
            .args([proof, "--ignored", "--exact", "--list"])
            .output()
            .await
            .expect("list owned manual OCR browser proof");
        assert!(
            listed.status.success()
                && String::from_utf8_lossy(&listed.stdout)
                    .lines()
                    .any(|line| line == format!("{proof}: test")),
            "the API binary must contain the exact owned manual OCR browser proof"
        );
        let mut browser = tokio::process::Command::new(binary)
            .arg(proof)
            .arg("--ignored")
            .arg("--exact")
            .arg("--nocapture")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let waited = tokio::time::timeout(std::time::Duration::from_secs(90), async {
            loop {
                if let Some(status) = browser.try_wait().unwrap() {
                    return status;
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                owner.heartbeat().await.unwrap();
            }
        })
        .await;
        let status = match waited {
            Ok(status) if status.success() => status,
            Ok(status) => {
                worker.abort();
                let _ = worker.await;
                panic!("owned OCR browser proof failed: {status}");
            }
            Err(_) => {
                let _ = browser.kill().await;
                let _ = browser.wait().await;
                worker.abort();
                let _ = worker.await;
                panic!("owned OCR browser proof timed out before release");
            }
        };
        assert!(status.success());
        let worker_result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                tokio::select! {
                    result = &mut worker => return result,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => owner.heartbeat().await.unwrap(),
                }
            }
        }).await;
        match worker_result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => panic!("owned OCR browser executor join failed: {error}"),
            Err(_) => {
                worker.abort();
                let _ = worker.await;
                panic!("owned OCR browser executor timed out");
            }
        }
        assert_eq!(
            read_run(&db, browser_work).await.unwrap()["completedImages"],
            3
        );
        // The current UI exposes OCR and reading, but no human-edit form. The browser
        // proof uses the actual correction HTTP API and declares that narrower coverage.
        let browser_report: serde_json::Value = serde_json::from_slice(
            &std::fs::read(out.join("recognition-browser-result.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(browser_report["result"], "PASS");
        assert_eq!(browser_report["manualCorrection"]["transport"], "http-api");
        assert_eq!(browser_report["manualCorrection"]["uiEntryPoint"], false);
        let reviews = browser_report["reviewCommands"].as_array().unwrap();
        assert_eq!(reviews.len(), 3);
        for (review, status) in reviews.iter().zip([200, 200, 409]) {
            assert_eq!(review["transport"], "http-api");
            assert_eq!(review["status"], status);
            assert_eq!(review["command"]["action"], "edit");
        }
        let corrected_unit: Uuid =
            serde_json::from_value(browser_report["manualCorrection"]["unitRef"].clone()).unwrap();
        let correction_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_material_reading_command
             WHERE unit_ref=$1",
        )
        .bind(corrected_unit)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(
            correction_count, 1,
            "replay and stale CAS create no extra edit"
        );
        let corrected_reading: Uuid = sqlx::query_scalar(
            "SELECT current_reading_ref FROM linggan_material_unit
             WHERE unit_ref=$1 AND content_public_ref=$2",
        )
        .bind(corrected_unit)
        .bind(browser_work)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(
            serde_json::json!(corrected_reading),
            browser_report["manualCorrection"]["currentRevisionRef"]
        );
        let corrected_blocks: serde_json::Value =
            sqlx::query_scalar("SELECT blocks FROM linggan_material_reading WHERE reading_ref=$1")
                .bind(corrected_reading)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert!(corrected_blocks.as_array().unwrap().iter().any(|block| {
            block["text"] == "合成浏览器人工修正文：完整保留数字 42、否定与来源。"
        }));
        browser_wire.finish().await;
    }
    let first_materialization: Uuid = sqlx::query_scalar(
        "SELECT materialization_ref FROM linggan_ocr_recognition_item
         WHERE item_ref=$1",
    )
    .bind(serde_json::from_value::<Uuid>(run["images"][0]["imageRef"].clone()).unwrap())
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_media_disposition_event(event_ref,materialization_ref,state,authority_ref,reason,effective_at) VALUES($1,$2,'WITHDRAWN_OR_RESTRICTED','synthetic-manual-ocr-proof','synthetic materialization withdrawal',clock_timestamp())")
        .bind(Uuid::new_v4()).bind(first_materialization).execute(db.pool()).await.unwrap();
    let withdrawn = read_run(&db, work).await.unwrap();
    assert!(withdrawn["coverTitle"].is_null());
    assert_eq!(withdrawn["images"][0]["state"], "unknown");
    assert!(withdrawn["images"][0]["originalUrl"].is_null());
    assert!(withdrawn["images"][0]["rawJson"].is_null());
    assert_eq!(withdrawn["images"][0]["blocks"], serde_json::json!([]));
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn second_image_schema_failure_stops_without_sending_the_third_image() {
    let db = fixture::db("ocr_recognition_second_failure_owned").await;
    let work_key = "ocr-recognition-second-failure";
    let work = ocr::admit(&db, work_key, 1, &image(31), "image/png").await;
    ocr::admit(&db, work_key, 2, &image(32), "image/png").await;
    ocr::admit(&db, work_key, 3, &image(33), "image/png").await;
    let wire = endpoint::Endpoint::start_second_image_schema_failure().await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-manual-ocr-failure", 4)
        .await
        .unwrap();
    configure_recognition(&db, &wire.url, &owner, &adapter).await;
    let ready = read_run(&db, work).await.unwrap();
    let scope = ready["scope"]["sha256"].as_str().unwrap().to_owned();
    let receipt = start_run(
        &db,
        work,
        &StartRun {
            slot_keys: selected_slots(&ready),
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: scope,
        },
    )
    .await
    .unwrap();
    for position in 0..2 {
        let item = queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .expect("only the first two images may be claimed");
        assert_eq!(item.position, position);
        ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
            .await
            .unwrap();
    }
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none(),
        "the third source cannot be dispatched after the second receipt fails"
    );
    let run = read_run(&db, work).await.unwrap();
    assert_eq!(run["state"], "stopped");
    assert_eq!(run["completedImages"], 1);
    assert_eq!(run["failureCode"], "ocr_visual_schema_invalid");
    let images = run["images"].as_array().unwrap();
    assert_eq!(images[0]["state"], "succeeded");
    assert_eq!(images[1]["state"], "failed");
    assert_eq!(images[2]["state"], "unattempted");
    assert!(images[1]["rawJson"].as_str().unwrap().contains("malformed"));
    let raw_ref = images[1]["rawResultRef"].as_str().unwrap();
    assert!(
        PathBuf::from(std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT").unwrap())
            .join(raw_ref)
            .is_file(),
        "even schema-invalid bytes are retained as an inspectable raw receipt"
    );
    let skipped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_ai_batch_item_control c JOIN linggan_ai_batch_item i USING(item_ref)
         WHERE i.batch_ref=$1 AND c.state='skipped' AND c.failure_code='ocr_prior_item_failed'",
    )
    .bind(serde_json::from_value::<Uuid>(receipt["batchRef"].clone()).unwrap())
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(skipped, 1);
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        3,
        "one actual loopback probe plus two images; no third egress"
    );
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn manual_ocr_cancel_and_attempted_lease_recovery_are_read_without_resend() {
    let db = fixture::db("ocr_recognition_control_projection_owned").await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-manual-ocr-control", 4)
        .await
        .unwrap();

    // Cancellation touches only the unified batch controls. The work read must reflect it
    // without manufacturing an OCR receipt or attempting any image.
    let cancelled_work =
        ocr::admit(&db, "ocr-recognition-cancelled", 1, &image(41), "image/png").await;
    ocr::admit(&db, "ocr-recognition-cancelled", 2, &image(42), "image/png").await;
    ocr::admit(&db, "ocr-recognition-cancelled", 3, &image(43), "image/png").await;
    let cancellation_wire = endpoint::Endpoint::start(false).await;
    configure_recognition(&db, &cancellation_wire.url, &owner, &adapter).await;
    let ready = read_run(&db, cancelled_work).await.unwrap();
    let scope = ready["scope"]["sha256"].as_str().unwrap().to_owned();
    let receipt = start_run(
        &db,
        cancelled_work,
        &StartRun {
            slot_keys: selected_slots(&ready),
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: scope,
        },
    )
    .await
    .unwrap();
    let batch: Uuid = serde_json::from_value(receipt["batchRef"].clone()).unwrap();
    let cancelled = cancel_batch(
        &db,
        &CancelBatch {
            replacement_task_config_ref: None,
            command_ref: Uuid::new_v4(),
            batch_ref: batch,
            expected_revision: 0,
            reason: "synthetic cancellation proof".into(),
        },
    )
    .await
    .unwrap();
    assert!(cancelled.cancel_requested);
    let read_cancelled = read_run(&db, cancelled_work).await.unwrap();
    assert_eq!(read_cancelled["state"], "stopped");
    assert_eq!(read_cancelled["cancelRequested"], true);
    assert!(
        read_cancelled["images"]
            .as_array()
            .unwrap()
            .iter()
            .all(|image| image["state"] == "unattempted"),
        "cancelled control rows must not leave a queued or running image in the reader"
    );
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none()
    );
    let resumed = start_run(
        &db,
        cancelled_work,
        &StartRun {
            slot_keys: selected_slots(&read_cancelled),
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: read_cancelled["scope"]["sha256"]
                .as_str()
                .unwrap()
                .to_owned(),
        },
    )
    .await
    .unwrap();
    assert_ne!(resumed["runRef"], receipt["runRef"]);
    let resumed_batch: Uuid = serde_json::from_value(resumed["batchRef"].clone()).unwrap();
    cancel_batch(
        &db,
        &CancelBatch {
            replacement_task_config_ref: None,
            command_ref: Uuid::new_v4(),
            batch_ref: resumed_batch,
            expected_revision: 0,
            reason: "synthetic rerun cleanup".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        cancellation_wire.requests.lock().unwrap().len(),
        1,
        "only model probe reaches the loopback endpoint; cancellation sends no source image"
    );
    cancellation_wire.finish().await;

    // Once an invocation is durably marked attempted, expiry is unknown rather than retryable:
    // the executor cannot prove that a provider did not receive the image.
    let recovery_work =
        ocr::admit(&db, "ocr-recognition-recovery", 1, &image(51), "image/png").await;
    ocr::admit(&db, "ocr-recognition-recovery", 2, &image(52), "image/png").await;
    ocr::admit(&db, "ocr-recognition-recovery", 3, &image(53), "image/png").await;
    let mut recovery_wire = endpoint::Endpoint::start(true).await;
    configure_recognition(&db, &recovery_wire.url, &owner, &adapter).await;
    let recovery_ready = read_run(&db, recovery_work).await.unwrap();
    let recovery_scope = recovery_ready["scope"]["sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    start_run(
        &db,
        recovery_work,
        &StartRun {
            slot_keys: selected_slots(&recovery_ready),
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: recovery_scope,
        },
    )
    .await
    .unwrap();
    let first = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .expect("first recovery image claim");
    let execute_db = db.clone();
    let execute_adapter = adapter.clone();
    let execution = tokio::spawn(async move {
        ocr_recognition::execute(
            &execute_db,
            &first,
            &SyntheticModelSecrets,
            &execute_adapter,
        )
        .await
    });
    recovery_wire
        .seen
        .take()
        .expect("first image must reach the owned endpoint")
        .await
        .expect("endpoint observed first image request");
    let mut expire = db.pool().begin().await.unwrap();
    sqlx::query(
        "SELECT set_config('linggan.ai_executor_instance',$1,true),
                set_config('linggan.ai_executor_generation',$2,true),
                set_config('linggan.ai_executor_recovery','false',true)",
    )
    .bind(owner.fence().instance_ref().to_string())
    .bind(owner.fence().generation().to_string())
    .execute(&mut *expire)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE linggan_ai_batch_item_control SET lease_expires_at=clock_timestamp()-interval '1 second'
         WHERE state='running' AND invocation_ref IS NOT NULL",
    )
    .execute(&mut *expire)
    .await
    .unwrap();
    expire.commit().await.unwrap();
    assert_eq!(queue::recover_expired(&db, owner.fence()).await.unwrap(), 1);
    let unknown = read_run(&db, recovery_work).await.unwrap();
    assert_eq!(unknown["state"], "unknown");
    assert_eq!(unknown["failureCode"], "ai_dispatch_unknown");
    assert_eq!(unknown["completedImages"], 0);
    assert_eq!(unknown["images"][0]["state"], "unknown");
    assert_eq!(unknown["images"][1]["state"], "pending");
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none(),
        "a later image must remain blocked after an uncertain earlier dispatch"
    );
    recovery_wire
        .release
        .take()
        .expect("gate release sender")
        .send(())
        .expect("release first synthetic response");
    assert!(
        execution.await.unwrap().is_err(),
        "the expired executor cannot settle a receipt after recovery claimed it unknown"
    );
    assert_eq!(
        recovery_wire.requests.lock().unwrap().len(),
        2,
        "one probe and one first image; neither recovery nor queue retry dispatches later images"
    );
    recovery_wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn manual_ocr_freezes_only_explicit_current_work_images_not_context_or_history() {
    let db = fixture::db("ocr_recognition_source_scope_owned").await;
    let work_key = "ocr-recognition-source-scope";
    let work = ocr::admit(&db, work_key, 1, &image(61), "image/png").await;
    // The same slot receives a newer verified replica. The prior blob must never enter a
    // later manual OCR run merely because it remains in immutable media history.
    ocr::admit(&db, work_key, 1, &image(62), "image/png").await;
    ocr::admit(&db, work_key, 2, &image(63), "image/png").await;
    ocr::admit_with_slot_role(&db, work_key, 3, &image(64), "image/png", "avatar").await;
    ocr::admit_with_slot_role(&db, work_key, 4, &image(65), "image/png", "comment_image").await;
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-manual-ocr-source-scope", 4)
        .await
        .unwrap();
    configure_recognition(&db, &wire.url, &owner, &adapter).await;
    let ready = read_run(&db, work).await.unwrap();
    assert_eq!(ready["state"], "ready");
    assert_eq!(ready["scope"]["imageCount"], 2);
    let scope = ready["scope"]["sha256"].as_str().unwrap().to_owned();
    start_run(
        &db,
        work,
        &StartRun {
            slot_keys: vec![format!("xhs:{work_key}:image:1")],
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: scope,
        },
    )
    .await
    .unwrap();
    let frozen: Vec<(String, String)> = sqlx::query_as(
        "SELECT slot_key,blob_sha256 FROM linggan_ocr_recognition_item
         WHERE run_ref=(SELECT run_ref FROM linggan_ocr_recognition_run
                        WHERE content_public_ref=$1 ORDER BY created_at DESC LIMIT 1)
         ORDER BY position",
    )
    .bind(work)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(frozen.len(), 1);
    assert_eq!(frozen[0].0, format!("xhs:{work_key}:image:1"));
    assert!(
        frozen
            .iter()
            .all(|(slot, _)| !slot.ends_with(":3") && !slot.ends_with(":4"))
    );
    assert!(
        frozen
            .iter()
            .all(|(_, blob)| blob != &linggan_evidence::ocr_source::content_hash(&image(61))),
        "a historical replica for the same slot is outside the frozen dispatch source set"
    );
    for expected in 0..1 {
        let item = queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .expect("only current eligible work images are claimed");
        assert_eq!(item.position, expected);
        ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
            .await
            .unwrap();
    }
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        2,
        "one probe plus exactly one explicitly selected current image; unselected image, avatar, comment image, and old replica stay local"
    );
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL and loopback Pi only"]
async fn ocr_readiness_reports_only_latest_current_model_probe_diagnostics() {
    let db = fixture::db("ocr_readiness_diagnostic").await;
    let work = ocr::admit(&db, "ocr-readiness-diagnostic", 1, &image(41), "image/png").await;
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-readiness", 4)
        .await
        .unwrap();
    let model = configure_recognition(&db, &wire.url, &owner, &adapter).await;
    assert_eq!(read_run(&db, work).await.unwrap()["state"], "ready");
    // Immutable synthetic receipts exercise the read projection, not provider transport.
    async fn receipt(
        db: &linggan_storage_postgres::Database,
        version: Uuid,
        model: Uuid,
        state: &str,
        result: serde_json::Value,
    ) {
        sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,operation,request_hash,state,reserved_tokens,charged_tokens,result,finished_at) VALUES($1,$2,$3,'probe','synthetic-readiness-diagnostic',$4,0,0,$5,clock_timestamp())")
            .bind(Uuid::new_v4()).bind(version).bind(model).bind(state).bind(result).execute(db.pool()).await.unwrap();
    }
    let other_model = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_entry(model_ref,connection_version_ref,model_id,origin) VALUES($1,$2,'unselected-model','manual')")
        .bind(other_model).bind(model.version).execute(db.pool()).await.unwrap();
    receipt(
        &db,
        model.version,
        other_model,
        "failed",
        serde_json::json!({"ok":false,"diagnostic":{"httpStatus":503}}),
    )
    .await;
    assert_eq!(
        read_run(&db, work).await.unwrap()["state"],
        "ready",
        "another model's 503 is unrelated"
    );
    receipt(
        &db,
        model.version,
        model.model,
        "failed",
        serde_json::json!({"ok":false,"modelCallable":false,"diagnostic":{"httpStatus":503}}),
    )
    .await;
    let unavailable = read_run(&db, work).await.unwrap();
    assert_eq!(unavailable["state"], "unavailable");
    assert_eq!(
        unavailable["unavailableReason"],
        "最近一次模型验证遇到识别服务暂时不可用（HTTP 503），请稍后重新验证。"
    );
    receipt(
        &db,
        model.version,
        model.model,
        "failed",
        serde_json::json!({"ok":false,"modelCallable":false,"failureCode":"provider_timeout"}),
    )
    .await;
    let reason = read_run(&db, work).await.unwrap();
    assert_eq!(
        reason["unavailableReason"],
        "当前模型尚未通过可用性验证，请查看模型验证结果。"
    );
    receipt(
        &db,
        model.version,
        model.model,
        "succeeded",
        serde_json::json!({"ok":true,"modelCallable":true}),
    )
    .await;
    assert_eq!(
        read_run(&db, work).await.unwrap()["state"],
        "ready",
        "older 503 must not override the latest success"
    );
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        1,
        "readiness never sends model requests"
    );
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL, synthetic images and loopback Pi only"]
async fn identical_image_bytes_share_one_invocation_but_keep_every_slot_reading() {
    use serde_json::json;
    use sqlx::Row;
    let db = fixture::db("ocr_same_bytes_aliases").await;
    let bytes = image(81);
    let unknown_key = "ocr-unknown-cover-aliases";
    let unknown =
        ocr::admit_with_slot_role(&db, unknown_key, 1, &bytes, "image/png", "cover").await;
    ocr::admit(&db, unknown_key, 2, &bytes, "image/png").await;
    ocr::admit(&db, unknown_key, 3, &bytes, "image/png").await;
    let known_key = "ocr-known-page-aliases";
    let known = ocr::admit_known_pages(&db, known_key, 3, &bytes, "image/png").await;
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-alias-readings", 4)
        .await
        .unwrap();
    configure_recognition(&db, &wire.url, &owner, &adapter).await;
    for (work, known_order) in [(unknown, false), (known, true)] {
        let ready = read_run(&db, work).await.unwrap();
        assert_eq!(
            ready["scope"]["imageCount"], 1,
            "three occurrences of identical bytes need one request"
        );
        assert_eq!(
            ready["scope"]["images"][0]["ordinal"],
            if known_order { json!(1) } else { json!(null) }
        );
        start_run(
            &db,
            work,
            &StartRun {
                command_ref: Uuid::new_v4(),
                expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
                slot_keys: selected_slots(&ready),
            },
        )
        .await
        .unwrap();
        let queued = read_run(&db, work).await.unwrap();
        assert_eq!(queued["images"][0]["aliases"].as_array().unwrap().len(), 3);
        let item = queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .unwrap();
        ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
            .await
            .unwrap();
        let done = read_run(&db, work).await.unwrap();
        assert_eq!(done["state"], "succeeded");
        assert_eq!(done["completedImages"], 1);
        assert_eq!(done["images"][0]["aliases"], queued["images"][0]["aliases"]);
        assert!(
            queue::claim_next(&db, owner.fence())
                .await
                .unwrap()
                .is_none()
        );
        let units = sqlx::query("SELECT u.unit_ref,u.source_version,u.slot_key,u.page_ordinal,u.current_reading_ref,r.producer_kind,r.source_location,r.blocks,d.content_hash,d.storage_key FROM linggan_material_unit u JOIN linggan_material_reading r ON r.reading_ref=u.current_reading_ref JOIN linggan_media_derivative d ON d.derivative_ref=r.derivative_ref WHERE u.content_public_ref=$1 AND u.kind='image' ORDER BY u.page_ordinal NULLS LAST,u.slot_key")
            .bind(work).fetch_all(db.pool()).await.unwrap();
        assert_eq!(
            units.len(),
            3,
            "each actual slot retains its own reading provenance"
        );
        let hash: String = units[0].get("content_hash");
        let storage: String = units[0].get("storage_key");
        for (index, unit) in units.iter().enumerate() {
            assert_eq!(
                unit.get::<Option<i32>, _>("page_ordinal"),
                known_order.then_some(index as i32 + 1)
            );
            assert_eq!(unit.get::<String, _>("producer_kind"), "cloud_vision");
            assert_eq!(unit.get::<String, _>("content_hash"), hash);
            assert_eq!(
                unit.get::<String, _>("storage_key"),
                storage,
                "one immutable raw response is shared"
            );
            let source: serde_json::Value = unit.get("source_location");
            assert_eq!(source["slotKey"], unit.get::<String, _>("slot_key"));
            assert!(
                source["originalUrl"]
                    .as_str()
                    .unwrap()
                    .starts_with("/api/local/media/")
            );
            assert!(
                !unit
                    .get::<serde_json::Value, _>("blocks")
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        let dossier = linggan_evidence::research_dossier::read(&db, work)
            .await
            .unwrap()
            .unwrap();
        let displayed: Vec<_> = dossier
            .materials
            .iter()
            .filter(|unit| {
                unit["kind"] == "image"
                    && unit["blocks"]
                        .as_array()
                        .is_some_and(|blocks| !blocks.is_empty())
            })
            .collect();
        assert_eq!(
            displayed.len(),
            if known_order { 3 } else { 1 },
            "unknown duplicate occurrences collapse; actual known pages retain their positions"
        );
        if known_order {
            assert_eq!(
                displayed
                    .iter()
                    .map(|unit| unit["page"].as_u64().unwrap())
                    .collect::<Vec<_>>(),
                vec![1, 2, 3]
            );
        } else {
            assert!(displayed[0]["page"].is_null());
        }
        let source_versions: std::collections::HashSet<String> = units
            .iter()
            .map(|unit| unit.get("source_version"))
            .collect();
        assert_eq!(
            source_versions.len(),
            3,
            "each slot retains its independently materialized source version"
        );
        let previous_readings: Vec<Uuid> = sqlx::query_scalar(
            "SELECT reading_ref FROM linggan_material_reading WHERE content_public_ref=$1",
        )
        .bind(work)
        .fetch_all(db.pool())
        .await
        .unwrap();
        if known_order {
            // A non-representative alias can be human edited independently. An explicit
            // rerun replaces its frozen current revision while retaining human history.
            use linggan_evidence::material_reading::{ReviewReadingRequest, review_reading};
            let alias = &units[2];
            let unit: Uuid = alias.get("unit_ref");
            let mut blocks = alias
                .get::<serde_json::Value, _>("blocks")
                .as_array()
                .unwrap()
                .clone();
            blocks
                .iter_mut()
                .find(|block| block["kind"] == "paragraph")
                .unwrap()["text"] = json!("第三页独立人工核对原文。");
            let edited = review_reading(
                &db,
                unit,
                &ReviewReadingRequest {
                    command_ref: Uuid::new_v4(),
                    unit_ref: unit.to_string(),
                    source_version: alias.get("source_version"),
                    expected_current_revision_ref: alias.get("current_reading_ref"),
                    action: "edit".into(),
                    actor: "synthetic-alias-reviewer".into(),
                    reason: "核对第三页合成图片".into(),
                    edited_blocks: Some(blocks),
                    verified: true,
                    resolved_issue_keys: vec![],
                },
            )
            .await
            .unwrap();
            let ready = read_run(&db, work).await.unwrap();
            start_run(
                &db,
                work,
                &StartRun {
                    command_ref: Uuid::new_v4(),
                    expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
                    slot_keys: selected_slots(&ready),
                },
            )
            .await
            .unwrap();
            let item = queue::claim_next(&db, owner.fence())
                .await
                .unwrap()
                .unwrap();
            ocr_recognition::execute(&db, &item, &SyntheticModelSecrets, &adapter)
                .await
                .unwrap();
            let current: Uuid = sqlx::query_scalar(
                "SELECT current_reading_ref FROM linggan_material_unit WHERE unit_ref=$1",
            )
            .bind(unit)
            .fetch_one(db.pool())
            .await
            .unwrap();
            assert_ne!(
                json!(current),
                edited["currentRevisionRef"],
                "explicit recognition replaces the selected alias revision frozen at dispatch"
            );
            let human_history: serde_json::Value = sqlx::query_scalar(
                "SELECT blocks FROM linggan_material_reading WHERE reading_ref=$1",
            )
            .bind(Uuid::parse_str(edited["currentRevisionRef"].as_str().unwrap()).unwrap())
            .fetch_one(db.pool())
            .await
            .unwrap();
            assert!(
                human_history
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|block| block["text"] == "第三页独立人工核对原文。"),
                "the superseded human alias remains immutable history"
            );
            let producer: String = sqlx::query_scalar(
                "SELECT producer_kind FROM linggan_material_reading WHERE reading_ref=$1",
            )
            .bind(current)
            .fetch_one(db.pool())
            .await
            .unwrap();
            assert_eq!(producer, "cloud_vision");
        }
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_material_reading WHERE reading_ref=ANY($1)",
        )
        .bind(&previous_readings)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(
            remaining as usize,
            previous_readings.len(),
            "all prior immutable reading rows remain present"
        );
    }
    let order_key = "ocr-producer-order";
    let order_work = ocr::admit(&db, order_key, 10, &image(83), "image/png").await;
    ocr::admit(&db, order_key, 2, &image(84), "image/png").await;
    let order = read_run(&db, order_work).await.unwrap();
    assert_eq!(
        selected_slots(&order),
        vec![
            format!("xhs:{order_key}:image:2"),
            format!("xhs:{order_key}:image:10")
        ],
        "use observed producer order, not lexical slot keys"
    );
    assert!(
        order["scope"]["images"]
            .as_array()
            .unwrap()
            .iter()
            .all(|source| source["ordinal"].is_null()),
        "producer order never becomes an asserted platform page"
    );
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        4,
        "one probe plus three explicit runs; aliases never multiply calls"
    );
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL, synthetic image and loopback Pi only"]
async fn shared_image_receipt_does_not_adopt_an_alias_withdrawn_during_dispatch() {
    let db = fixture::db("ocr_withdrawn_alias").await;
    let key = "ocr-withdrawn-alias";
    let bytes = image(82);
    let work = ocr::admit_known_pages(&db, key, 2, &bytes, "image/png").await;
    let mut wire = endpoint::Endpoint::start(true).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-withdrawn-alias", 4)
        .await
        .unwrap();
    configure_recognition(&db, &wire.url, &owner, &adapter).await;
    let ready = read_run(&db, work).await.unwrap();
    assert_eq!(ready["scope"]["imageCount"], 1);
    start_run(
        &db,
        work,
        &StartRun {
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
            slot_keys: selected_slots(&ready),
        },
    )
    .await
    .unwrap();
    let item = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    let execute_db = db.clone();
    let execute_adapter = adapter.clone();
    let execution = tokio::spawn(async move {
        ocr_recognition::execute(&execute_db, &item, &SyntheticModelSecrets, &execute_adapter).await
    });
    wire.seen.take().unwrap().await.unwrap();
    let alias_slot = format!("xhs:{key}:image:2");
    let materialization: Uuid = sqlx::query_scalar("SELECT m.materialization_ref FROM linggan_media_materialization m JOIN linggan_media_download_attempt a USING(download_attempt_ref) JOIN linggan_material_media_origin o ON o.observation_ref=a.media_observation_ref WHERE o.slot_key=$1 ORDER BY m.verified_at DESC LIMIT 1")
        .bind(&alias_slot).fetch_one(db.pool()).await.unwrap();
    linggan_evidence::record_materialization_disposition(
        &db,
        materialization,
        linggan_evidence::MaterialMediaDisposition::WithdrawnOrRestricted,
        "synthetic",
        "restrict alias during shared recognition",
    )
    .await
    .unwrap();
    wire.release.take().unwrap().send(()).unwrap();
    execution.await.unwrap().unwrap();
    let alias_current: Option<Uuid> = sqlx::query_scalar("SELECT current_reading_ref FROM linggan_material_unit WHERE content_public_ref=$1 AND slot_key=$2")
        .bind(work).bind(&alias_slot).fetch_one(db.pool()).await.unwrap();
    assert!(
        alias_current.is_none(),
        "withdrawn alias result must not become a current reading"
    );
    let main_current: Option<Uuid> = sqlx::query_scalar("SELECT current_reading_ref FROM linggan_material_unit WHERE content_public_ref=$1 AND slot_key=$2")
        .bind(work).bind(format!("xhs:{key}:image:1")).fetch_one(db.pool()).await.unwrap();
    assert!(
        main_current.is_some(),
        "independent permitted occurrence remains usable"
    );
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        2,
        "one probe and one shared image call"
    );
    wire.finish().await;
}

#[tokio::test]
#[ignore = "owned disposable PostgreSQL, synthetic note context and loopback Pi only"]
async fn ocr_context_is_native_frozen_and_not_silently_replaced_between_images() {
    use serde_json::{Value, json};
    let db = fixture::db("ocr_native_context").await;
    let key = "ocr-frozen-native-context";
    let work = ocr::admit(&db, key, 1, &image(91), "image/png").await;
    ocr::admit(&db, key, 2, &image(92), "image/png").await;
    let wire = endpoint::Endpoint::start(false).await;
    let adapter = adapter();
    let owner = ExecutorSession::acquire(&db, "synthetic-frozen-context", 4)
        .await
        .unwrap();
    configure_recognition(&db, &wire.url, &owner, &adapter).await;
    let ready = read_run(&db, work).await.unwrap();
    let started = start_run(
        &db,
        work,
        &StartRun {
            command_ref: Uuid::new_v4(),
            expected_scope_sha256: ready["scope"]["sha256"].as_str().unwrap().into(),
            slot_keys: selected_slots(&ready),
        },
    )
    .await
    .unwrap();
    let batch: Uuid = serde_json::from_value(started["batchRef"].clone()).unwrap();
    let inputs: Vec<Value> = sqlx::query_scalar(
        "SELECT input_ref FROM linggan_ai_batch_item WHERE batch_ref=$1 ORDER BY position",
    )
    .bind(batch)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0]["noteContext"], inputs[1]["noteContext"]);
    assert!(
        !inputs[0]["noteContext"]["sourceRefs"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        inputs[0]["noteContext"]["sha256"].as_str().unwrap().len(),
        64
    );
    assert!(
        !inputs[0].to_string().contains("Native body"),
        "batch freezes references, not duplicate native body text"
    );
    let first = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    ocr_recognition::execute(&db, &first, &SyntheticModelSecrets, &adapter)
        .await
        .unwrap();
    let request = wire.requests.lock().unwrap().last().unwrap().clone();
    let prompt: Value = serde_json::from_str(&endpoint::text(&request, "user")).unwrap();
    assert_eq!(
        prompt["noteContext"]["title"]["text"],
        "Synthetic replay metadata"
    );
    assert_eq!(
        prompt["noteContext"]["body"]["text"],
        "Native body must remain independent."
    );
    let run = read_run(&db, work).await.unwrap();
    assert!(
        !run["images"][0]["blocks"]
            .to_string()
            .contains("Native body")
    );
    fixture::dossier::fixture::submit_package(&db,"content_detail",json!({"contentExternalId":key}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":key},"payload":{"title":"New native title","bodyText":"Changed native body must not silently replace the frozen context."}})).await;
    let second = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    ocr_recognition::execute(&db, &second, &SyntheticModelSecrets, &adapter)
        .await
        .unwrap();
    assert_eq!(
        wire.requests.lock().unwrap().len(),
        2,
        "only probe and first image were sent; changed context blocks second image"
    );
    let state: String =
        sqlx::query_scalar("SELECT state FROM linggan_ai_batch_item_control WHERE item_ref=$1")
            .bind(second.item_ref)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(state, "skipped");
    let stopped = read_run(&db, work).await.unwrap();
    assert_eq!(stopped["state"], "stopped");
    assert_eq!(stopped["failureCode"], "ocr_context_changed");
    assert_eq!(stopped["completedImages"], 1);
    assert!(
        queue::claim_next(&db, owner.fence())
            .await
            .unwrap()
            .is_none()
    );

    wire.finish().await;
}
