//! Readiness signals and the transition ledger against an owned, disposable PostgreSQL.
//! Run through `scripts/test-automation-readiness-postgres.sh`; never against a shared database.
#[path = "../../../apps/api/src/local_web/full_schema_fixture.rs"]
mod full_schema;

use linggan_intelligence::automation_readiness::{
    Signal, SignalState, evaluate, read_report, record_transitions,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};

async fn database(schema: &str) -> Database {
    let url = std::env::var("AUTOMATION_READINESS_PROOF_DATABASE_URL")
        .expect("the owned proof runner supplies a disposable database URL");
    isolated_proof_schema(&url, schema, full_schema::FULL_MIGRATIONS)
        .await
        .expect("full schema applies to an owned proof schema")
}

fn state(signals: &[Signal], key: &str) -> SignalState {
    signals
        .iter()
        .find(|signal| signal.key == key)
        .unwrap_or_else(|| panic!("signal {key} is always reported"))
        .state
}

fn find<'a>(signals: &'a [Signal], key: &str) -> &'a Signal {
    signals.iter().find(|signal| signal.key == key).unwrap()
}

async fn exec(db: &Database, sql: &'static str) {
    sqlx::raw_sql(sql).execute(db.pool()).await.unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn an_empty_schema_reads_every_source_and_says_what_is_missing() {
    let db = database("readiness_empty").await;
    let signals = evaluate(&db).await;
    assert_eq!(signals.len(), 8);
    for signal in &signals {
        assert_ne!(signal.state, SignalState::Unknown, "{signal:?}");
    }
    // Nothing captured and nothing scheduled is a warning, never "ok because zero".
    assert_eq!(state(&signals, "capture_supply"), SignalState::Warn);
    assert_eq!(state(&signals, "execution_stations"), SignalState::Warn);
    assert_eq!(state(&signals, "ai_executor"), SignalState::Alert);
    for key in [
        "media_processing",
        "ai_input_limit_skips",
        "ai_dispatch_unknown",
        "ai_automatic_brake",
        "opportunity_card_queue",
    ] {
        assert_eq!(state(&signals, key), SignalState::Ok, "{key}");
    }
    assert_eq!(
        find(&signals, "capture_supply").evidence["acceptedPackages"],
        0
    );
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn a_missing_source_is_unknown_and_does_not_affect_other_signals() {
    let db = database("readiness_missing").await;
    exec(
        &db,
        "ALTER TABLE linggan_opportunity_card_change RENAME TO readiness_hidden_queue",
    )
    .await;
    exec(
        &db,
        "ALTER TABLE linggan_runtime_capture_package RENAME TO readiness_hidden_package",
    )
    .await;
    let signals = evaluate(&db).await;
    for key in ["opportunity_card_queue", "capture_supply"] {
        let signal = find(&signals, key);
        assert_eq!(signal.state, SignalState::Unknown, "{key}");
        assert_eq!(signal.evidence["readError"], "table_missing");
    }
    assert_eq!(state(&signals, "ai_automatic_brake"), SignalState::Ok);
    assert_eq!(state(&signals, "media_processing"), SignalState::Ok);
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn stalled_sources_raise_alerts_from_real_rows() {
    let db = database("readiness_stalled").await;
    // A braked task, an executor without heartbeat, a silent station, stuck media and an
    // old opportunity queue entry: each is an unattended stall seen on 2026-11-30.
    exec(&db, "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt) \
        VALUES('00000000-0000-4000-8000-00000000b001','readiness_proof','{}','{}'); \
      UPDATE linggan_ai_control SET enabled=false,actor_kind='system',reason='automatic_brake:failure_ratio', \
        revision=revision+1,command_ref='00000000-0000-4000-8000-00000000b001' \
      WHERE scope_key=(SELECT scope_key FROM linggan_ai_control WHERE task_key IS NOT NULL ORDER BY scope_key LIMIT 1);").await;
    exec(&db, "INSERT INTO linggan_ai_executor_instance(instance_ref,generation,owner_backend_pid,process_id,source_revision,concurrency,state,started_at,heartbeat_at) \
        VALUES('00000000-0000-4000-8000-00000000e001',1,1,1,'proof',4,'running',clock_timestamp()-interval '2 hours',clock_timestamp()-interval '10 minutes'); \
      UPDATE linggan_ai_executor_current SET generation=1,instance_ref='00000000-0000-4000-8000-00000000e001';").await;
    exec(&db, "INSERT INTO execution_station(station_ref,display_name,accepting_tasks,last_dispatch_answer_at,last_dispatch_answer_code) \
        VALUES('00000000-0000-4000-8000-00000000c001','proof station',true,clock_timestamp()-interval '4 hours','nothing_waiting');").await;
    exec(&db, "INSERT INTO linggan_media_blob(sha256,mime_type,byte_size,storage_key) VALUES(repeat('a',64),'video/mp4',1,'proof/a'); \
      INSERT INTO linggan_media_processing_job(job_ref,blob_sha256,processor_kind,processor_version,input_scope) VALUES \
        ('00000000-0000-4000-8000-00000000d001',repeat('a',64),'asr','local-v3','full_blob'), \
        ('00000000-0000-4000-8000-00000000d002',repeat('a',64),'asr','local-v2','full_blob'); \
      INSERT INTO linggan_media_processing_work(work_ref,job_ref,next_attempt_at,created_at,updated_at) VALUES \
        (gen_random_uuid(),'00000000-0000-4000-8000-00000000d001',clock_timestamp()-interval '7 hours',clock_timestamp()-interval '7 hours',clock_timestamp()-interval '7 hours'), \
        (gen_random_uuid(),'00000000-0000-4000-8000-00000000d002',clock_timestamp()-interval '7 hours',clock_timestamp()-interval '7 hours',clock_timestamp()-interval '7 hours') \
      ON CONFLICT(job_ref) DO UPDATE SET next_attempt_at=EXCLUDED.next_attempt_at,updated_at=EXCLUDED.updated_at;").await;
    exec(&db, "INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label) \
        VALUES('00000000-0000-4000-8000-00000000f001','00000000-0000-4000-8000-00000000f001',gen_random_uuid(),'00000000-0000-4000-8000-000000000001','synthetic'); \
      INSERT INTO linggan_opportunity_card_change(problem_ref,changed_at) VALUES('00000000-0000-4000-8000-00000000f001',clock_timestamp()) \
        ON CONFLICT(problem_ref) DO NOTHING; \
      UPDATE linggan_opportunity_card_change SET queued_at=clock_timestamp()-interval '3 hours';").await;

    let signals = evaluate(&db).await;
    let brake = find(&signals, "ai_automatic_brake");
    assert_eq!(brake.state, SignalState::Alert);
    assert_eq!(brake.evidence["braked"], 1);
    assert_eq!(
        brake.evidence["scopes"][0]["reason"],
        "automatic_brake:failure_ratio"
    );
    assert!(brake.since.is_some());
    let executor = find(&signals, "ai_executor");
    assert_eq!(executor.state, SignalState::Alert, "{executor:?}");
    assert_eq!(executor.evidence["instanceState"], "running");
    let station = find(&signals, "execution_stations");
    assert_eq!(station.state, SignalState::Alert, "{station:?}");
    assert_eq!(
        station.evidence["lastDispatchAnswerCode"],
        "nothing_waiting"
    );
    let media = find(&signals, "media_processing");
    assert_eq!(media.state, SignalState::Alert, "{media:?}");
    assert_eq!(media.evidence["claimable"], 1);
    assert_eq!(media.evidence["outdatedVersionWaiting"], 1);
    let queue = find(&signals, "opportunity_card_queue");
    assert_eq!(queue.state, SignalState::Alert, "{queue:?}");
    assert_eq!(queue.evidence["queued"], 1);

    // A live lease means the stuck media item is being worked on, not stalled.
    exec(&db, "UPDATE linggan_media_processing_work SET state='leased',worker_instance_ref=gen_random_uuid(), \
        lease_expires_at=clock_timestamp()+interval '1 hour',attempt_count=1 \
      WHERE job_ref='00000000-0000-4000-8000-00000000d001'").await;
    assert_eq!(
        state(&evaluate(&db).await, "media_processing"),
        SignalState::Ok
    );
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn the_ledger_records_only_changes_once_even_with_two_evaluators() {
    let db = database("readiness_ledger").await;
    let signals = evaluate(&db).await;
    let first = record_transitions(&db, &signals, "ai_executor")
        .await
        .unwrap();
    assert_eq!(first.len(), signals.len());
    assert!(
        first
            .iter()
            .all(|t| t.signal_revision == 1 && t.from_state.is_none())
    );
    assert!(
        record_transitions(&db, &signals, "ai_executor")
            .await
            .unwrap()
            .is_empty()
    );

    // Brake one task; two evaluators race to record the same change.
    exec(&db, "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt) \
        VALUES('00000000-0000-4000-8000-00000000b002','readiness_proof','{}','{}'); \
      UPDATE linggan_ai_control SET enabled=false,actor_kind='system',reason='automatic_brake:failure_ratio', \
        revision=revision+1,command_ref='00000000-0000-4000-8000-00000000b002' \
      WHERE scope_key=(SELECT scope_key FROM linggan_ai_control WHERE task_key IS NOT NULL ORDER BY scope_key LIMIT 1);").await;
    let braked = evaluate(&db).await;
    let (a, b) = tokio::join!(
        record_transitions(&db, &braked, "ai_executor"),
        record_transitions(&db, &braked, "patrol_worker"),
    );
    let written: Vec<_> = a.unwrap().into_iter().chain(b.unwrap()).collect();
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0].signal_key, "ai_automatic_brake");
    assert_eq!(
        (
            written[0].signal_revision,
            written[0].from_state.as_deref(),
            written[0].to_state.as_str()
        ),
        (2, Some("ok"), "alert")
    );

    let report = read_report(&db, 50).await;
    assert_eq!(report.ledger, "available");
    assert!(report.evaluated_at.is_some());
    assert_eq!(report.transitions[0].signal_key, "ai_automatic_brake");
    let brake = report
        .signals
        .iter()
        .find(|view| view.signal.key == "ai_automatic_brake")
        .unwrap();
    assert_eq!(
        brake.state_since.as_deref(),
        Some(written[0].observed_at.as_str())
    );

    // Append-only and internally consistent.
    for sql in [
        "UPDATE linggan_automation_readiness_transition SET summary='x'",
        "DELETE FROM linggan_automation_readiness_transition",
        "INSERT INTO linggan_automation_readiness_transition(signal_key,signal_revision,from_state,to_state,summary,evidence,evaluator) \
           VALUES('ai_automatic_brake',2,'ok','warn','dup','{}','proof')",
        "INSERT INTO linggan_automation_readiness_transition(signal_key,signal_revision,from_state,to_state,summary,evidence,evaluator) \
           VALUES('new_signal',1,'ok','warn','first must start empty','{}','proof')",
        "INSERT INTO linggan_automation_readiness_transition(signal_key,signal_revision,from_state,to_state,summary,evidence,evaluator) \
           VALUES('new_signal',2,'warn','warn','no-op','{}','proof')",
        "INSERT INTO linggan_automation_readiness_transition(signal_key,signal_revision,to_state,summary,evidence,evaluator) \
           VALUES('new_signal',1,'zero','unknown is not zero','{}','proof')",
    ] {
        assert!(
            sqlx::raw_sql(sql).execute(db.pool()).await.is_err(),
            "{sql}"
        );
    }

    // Without the ledger the evaluation still answers; it reports the ledger unavailable.
    exec(
        &db,
        "ALTER TABLE linggan_automation_readiness_transition RENAME TO readiness_hidden_ledger",
    )
    .await;
    let report = read_report(&db, 50).await;
    assert_eq!(report.ledger, "unavailable");
    assert_eq!(report.signals.len(), 8);
    assert!(
        record_transitions(&db, &braked, "ai_executor")
            .await
            .is_err()
    );
}
