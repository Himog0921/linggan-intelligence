//! Readiness signals and the transition ledger against an owned, disposable PostgreSQL.
//! Run through `scripts/test-automation-readiness-postgres.sh`; never against a shared database.
#[path = "../../../apps/api/src/local_web/full_schema_fixture.rs"]
mod full_schema;

use linggan_intelligence::automation_readiness::{
    AlertSender, EvaluationContext, Notifier, Signal, SignalState, WEBHOOK_CHANNEL,
    deliver_pending, deliver_pending_for_channel, read_report, record_transitions,
};
use std::sync::Mutex;

const CONTEXT: EvaluationContext = EvaluationContext {
    opportunity_projection_enabled: true,
};

async fn evaluate(db: &Database) -> Vec<Signal> {
    linggan_intelligence::automation_readiness::evaluate(db, &CONTEXT).await
}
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

    let report = read_report(&db, &CONTEXT, 50).await;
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
    let report = read_report(&db, &CONTEXT, 50).await;
    assert_eq!(report.ledger, "unavailable");
    assert_eq!(report.signals.len(), 8);
    assert!(
        record_transitions(&db, &braked, "ai_executor")
            .await
            .is_err()
    );
}

/// Records what would have been shown; fails the first `failures` sends.
struct FakeSender {
    sent: Mutex<Vec<String>>,
    failures: Mutex<usize>,
}

impl FakeSender {
    fn new(failures: usize) -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            failures: Mutex::new(failures),
        }
    }
    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

impl AlertSender for FakeSender {
    async fn send(&self, _title: &str, body: &str) -> Result<(), &'static str> {
        let mut failures = self.failures.lock().unwrap();
        if *failures > 0 {
            *failures -= 1;
            return Err("exit_failure");
        }
        self.sent.lock().unwrap().push(body.to_owned());
        Ok(())
    }
}

async fn count(db: &Database, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.pool()).await.unwrap()
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn alert_delivery_is_state_based_retried_and_survives_restarts() {
    let db = database("readiness_delivery").await;
    // Seven alert episodes at once: more than the hourly notification limit.
    let signals: Vec<Signal> = (0..7)
        .map(|i| Signal {
            key: ["s0", "s1", "s2", "s3", "s4", "s5", "s6"][i],
            stage: "proof",
            state: SignalState::Alert,
            summary: format!("synthetic alert {i}"),
            evidence: serde_json::json!({}),
            since: None,
        })
        .collect();
    record_transitions(&db, &signals, "ai_executor")
        .await
        .unwrap();

    // Disabled notification never attempts and never writes delivery rows.
    let sender = FakeSender::new(1);
    let mut off = Notifier::new(false);
    assert!(
        deliver_pending(&db, &mut off, &sender, "ai_executor")
            .await
            .unwrap()
            .is_empty()
    );

    // The first send fails; the hourly limit (6 attempts) holds back the seventh.
    let mut notifier = Notifier::new(true);
    let first = deliver_pending(&db, &mut notifier, &sender, "ai_executor")
        .await
        .unwrap();
    assert_eq!(first.len(), 6);
    assert_eq!(first[0].outcome, "failed");
    assert_eq!(first[0].failure_reason, Some("exit_failure"));
    assert_eq!(sender.sent().len(), 5);
    // Still rate-limited in this process: nothing new is attempted.
    assert!(
        deliver_pending(&db, &mut notifier, &sender, "ai_executor")
            .await
            .unwrap()
            .is_empty()
    );

    // A restarted process (fresh rate state) delivers exactly the two still pending:
    // the failed one and the one held back by the limit. Sent episodes are not repeated.
    let mut restarted = Notifier::new(true);
    let second = deliver_pending(&db, &mut restarted, &sender, "ai_executor")
        .await
        .unwrap();
    let mut keys: Vec<_> = second.iter().map(|d| d.signal_key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["s0", "s6"]);
    assert!(second.iter().all(|d| d.outcome == "sent"));
    assert_eq!(sender.sent().len(), 7);
    let mut again = Notifier::new(true);
    assert!(
        deliver_pending(&db, &mut again, &sender, "ai_executor")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM linggan_automation_readiness_notification WHERE outcome='sent'"
        )
        .await,
        7
    );

    // Leaving alert closes the episode; a new alert is a new episode and is delivered again.
    let mut s0 = signals[0].clone();
    s0.state = SignalState::Ok;
    record_transitions(&db, &[s0.clone()], "ai_executor")
        .await
        .unwrap();
    s0.state = SignalState::Alert;
    record_transitions(&db, &[s0], "ai_executor").await.unwrap();
    let mut later = Notifier::new(true);
    let third = deliver_pending(&db, &mut later, &sender, "ai_executor")
        .await
        .unwrap();
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].signal_key, "s0");

    // Append-only, alert-only, and one `sent` per episode.
    for sql in [
        "UPDATE linggan_automation_readiness_notification SET outcome='failed',failure_reason='x'",
        "DELETE FROM linggan_automation_readiness_notification",
        "INSERT INTO linggan_automation_readiness_notification(transition_ref,channel,outcome,evaluator) \
           SELECT transition_ref,'macos_user_notification','sent','proof' FROM linggan_automation_readiness_transition \
           WHERE signal_key='s1' ORDER BY signal_revision DESC LIMIT 1",
        "INSERT INTO linggan_automation_readiness_notification(transition_ref,channel,outcome,evaluator) \
           SELECT transition_ref,'macos_user_notification','sent','proof' FROM linggan_automation_readiness_transition \
           WHERE signal_key='s0' AND to_state='ok'",
        "INSERT INTO linggan_automation_readiness_notification(transition_ref,channel,outcome,evaluator) \
           SELECT transition_ref,'macos_user_notification','failed','proof' FROM linggan_automation_readiness_transition \
           WHERE signal_key='s2' LIMIT 1",
    ] {
        assert!(
            sqlx::raw_sql(sql).execute(db.pool()).await.is_err(),
            "{sql}"
        );
    }
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn a_disabled_opportunity_projection_never_alerts_on_its_queue() {
    let db = database("readiness_projection_off").await;
    exec(&db, "INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label) \
        VALUES('00000000-0000-4000-8000-00000000f002','00000000-0000-4000-8000-00000000f002',gen_random_uuid(),'00000000-0000-4000-8000-000000000001','synthetic'); \
      INSERT INTO linggan_opportunity_card_change(problem_ref,changed_at) VALUES('00000000-0000-4000-8000-00000000f002',clock_timestamp()) \
        ON CONFLICT(problem_ref) DO NOTHING; \
      UPDATE linggan_opportunity_card_change SET queued_at=clock_timestamp()-interval '12 hours';").await;
    let off = EvaluationContext {
        opportunity_projection_enabled: false,
    };
    let signals = linggan_intelligence::automation_readiness::evaluate(&db, &off).await;
    let queue = find(&signals, "opportunity_card_queue");
    assert_eq!(queue.state, SignalState::Warn, "{queue:?}");
    assert_eq!(queue.evidence["projection"], "not_enabled");
    assert_eq!(
        state(&evaluate(&db).await, "opportunity_card_queue"),
        SignalState::Alert
    );
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn scans_over_large_tables_can_use_the_new_indexes() {
    let db = database("readiness_indexes").await;
    let mut connection = db.pool().acquire().await.unwrap();
    sqlx::query("SET enable_seqscan=off")
        .execute(&mut *connection)
        .await
        .unwrap();
    for (sql, index) in [
        (
            "EXPLAIN SELECT count(*) FROM linggan_runtime_capture_package WHERE accepted_at>=clock_timestamp()-interval '24 hours'",
            "linggan_runtime_capture_package_accepted_at",
        ),
        (
            "EXPLAIN SELECT count(*) FROM linggan_ai_batch_item_control c WHERE c.failure_code=ANY(ARRAY['ai_input_limit_before_dispatch','comment_catalog_too_large']) AND c.finished_at>=clock_timestamp()-interval '24 hours'",
            "linggan_ai_batch_item_control_failure_finished",
        ),
        (
            "EXPLAIN SELECT count(*) FROM linggan_ai_batch_item_control c WHERE c.failure_code='ai_dispatch_unknown'",
            "linggan_ai_batch_item_control_failure_finished",
        ),
    ] {
        let plan: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(&mut *connection)
            .await
            .unwrap();
        let plan = plan.join("\n");
        eprintln!("{plan}");
        assert!(plan.contains(index), "{sql}\n{plan}");
    }
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn a_dedicated_pool_times_out_into_unknown_instead_of_waiting() {
    let db = database("readiness_pool").await;
    let own = db.dedicated(1, std::time::Duration::from_millis(200));
    let held = own.pool().acquire().await.unwrap();
    let signals = linggan_intelligence::automation_readiness::evaluate(&own, &CONTEXT).await;
    assert!(
        signals
            .iter()
            .all(|s| s.state == SignalState::Unknown && s.evidence["readError"] == "pool_timeout")
    );
    drop(held);
    let signals = linggan_intelligence::automation_readiness::evaluate(&own, &CONTEXT).await;
    assert!(signals.iter().all(|s| s.state != SignalState::Unknown));
}

/// Observes, at each send, how many `sent` rows are already durable from another connection.
struct ObservingSender {
    db: Database,
    durable_before_send: Mutex<Vec<i64>>,
}

impl AlertSender for ObservingSender {
    async fn send(&self, _title: &str, _body: &str) -> Result<(), &'static str> {
        let durable: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_automation_readiness_notification WHERE outcome='sent'",
        )
        .fetch_one(self.db.pool())
        .await
        .unwrap();
        self.durable_before_send.lock().unwrap().push(durable);
        Ok(())
    }
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn each_delivery_is_durable_on_its_own_and_one_deliverer_runs_at_a_time() {
    let db = database("readiness_delivery_commit").await;
    let signals: Vec<Signal> = ["a", "b", "c"]
        .into_iter()
        .map(|key| Signal {
            key,
            stage: "proof",
            state: SignalState::Alert,
            summary: format!("synthetic {key}"),
            evidence: serde_json::json!({}),
            since: None,
        })
        .collect();
    record_transitions(&db, &signals, "ai_executor")
        .await
        .unwrap();

    // Another session holds the delivery lock: this evaluator stands aside.
    let mut holder = db.pool().acquire().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_lock(hashtextextended('linggan_automation_readiness_delivery',0))",
    )
    .execute(&mut *holder)
    .await
    .unwrap();
    let observing = ObservingSender {
        db: db.clone(),
        durable_before_send: Mutex::new(Vec::new()),
    };
    let own = db.dedicated(1, std::time::Duration::from_secs(2));
    let mut notifier = Notifier::new(true);
    assert!(
        deliver_pending(&own, &mut notifier, &observing, "ai_executor")
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query(
        "SELECT pg_advisory_unlock(hashtextextended('linggan_automation_readiness_delivery',0))",
    )
    .execute(&mut *holder)
    .await
    .unwrap();
    drop(holder);

    // Each earlier `sent` row is committed before the next notification is shown.
    let mut notifier = Notifier::new(true);
    let delivered = deliver_pending(&own, &mut notifier, &observing, "ai_executor")
        .await
        .unwrap();
    assert_eq!(delivered.len(), 3);
    assert_eq!(
        *observing.durable_before_send.lock().unwrap(),
        vec![0, 1, 2]
    );

    // The delivery session is closed afterwards, so the lock is free for anyone.
    let free: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(hashtextextended('linggan_automation_readiness_delivery',0))",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(free);
}

#[tokio::test]
#[ignore = "requires the disposable automation readiness PostgreSQL proof"]
async fn webhook_and_macos_channels_deliver_independently_for_the_same_alert() {
    let db = database("readiness_multi_channel").await;
    let signal = Signal {
        key: "api_health",
        stage: "api",
        state: SignalState::Alert,
        summary: "synthetic api timeout".into(),
        evidence: serde_json::json!({"port": 3001}),
        since: None,
    };
    record_transitions(&db, &[signal], "readiness_probe")
        .await
        .unwrap();

    let mac_sender = ObservingSender {
        db: db.clone(),
        durable_before_send: Mutex::new(Vec::new()),
    };
    let hook_sender = ObservingSender {
        db: db.clone(),
        durable_before_send: Mutex::new(Vec::new()),
    };
    let mut mac_notifier = Notifier::new(true);
    let mut hook_notifier = Notifier::new(true);

    let mac_delivered = deliver_pending(&db, &mut mac_notifier, &mac_sender, "readiness_probe")
        .await
        .unwrap();
    assert_eq!(mac_delivered.len(), 1);
    assert_eq!(mac_delivered[0].channel, "macos_user_notification");

    // Feishu webhook still delivers for the same alert episode independently.
    let hook_delivered = deliver_pending_for_channel(
        &db,
        WEBHOOK_CHANNEL,
        &mut hook_notifier,
        &hook_sender,
        "readiness_probe",
    )
    .await
    .unwrap();
    assert_eq!(hook_delivered.len(), 1);
    assert_eq!(hook_delivered[0].channel, WEBHOOK_CHANNEL);

    // Repeating either channel does not resend after its own `sent` row exists.
    assert!(
        deliver_pending_for_channel(
            &db,
            WEBHOOK_CHANNEL,
            &mut hook_notifier,
            &hook_sender,
            "readiness_probe",
        )
        .await
        .unwrap()
        .is_empty()
    );
}
