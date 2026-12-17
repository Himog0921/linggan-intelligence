use linggan_contracts::{AdmissionOutcome, Capacity, TargetIdentity, TargetSource};
use linggan_evidence::{
    AccountEligibilityObservation, AccountEligibilityState, AuthorizationGrant, CheckInOutcome,
    CollectionControlError, ComparableObservationRound, DispatchDecision, DynamicCadence,
    ExplicitAccountEligibilitySignal, InstallationCheckIn, MAXIMUM_MONITOR_INTERVAL_SECONDS,
    MINIMUM_MONITOR_INTERVAL_SECONDS, MonitorCommandActor, MonitorCommandKind,
    MonitorCommandOutcomeKind, MonitorRuleCommand, MonitorRuleDraft, MonitorRuleMode,
    PatrolReadState, TargetDeletionOutcome, activate_installation_credential,
    apply_monitor_rule_command, bind_observation_account, check_in_installation,
    collection_control_schema_is_ready, decide_dispatch, delete_observation_target,
    dynamic_cadence, grant_authorization, list_targets, open_claim_window, read_capacity,
    read_target_deletion_preview, read_target_observation_summaries, register_station,
    release_work_order_lease, rename_station, report_account_eligibility,
    report_claimed_task_account_eligibility, request_and_admit, retire_station,
    rotate_installation_credential, set_station_accepting, store_pending_target,
    toggle_target_patrol,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use sqlx::{AssertSqlSafe, Row};
use uuid::Uuid;

const DIGEST_KEY: &[u8] = b"collection-control-proof-digest-key-v1";
const KEYWORD_LIFECYCLE_MIGRATION: &str =
    include_str!("../../../database/migrations/0042_keyword_monitoring_lifecycle.sql");
const RULE_SCHEDULE_MIGRATION: &str =
    include_str!("../../../database/migrations/0078_monitor_rule_owns_its_schedule.sql");

const MIGRATIONS: &str = concat!(
    include_str!("../../../database/migrations/0001_scope_001_capture_evidence.sql"),
    "\n",
    include_str!("../../../database/migrations/0002_local_001_discovery.sql"),
    "\n",
    include_str!("../../../database/migrations/0003_local_trusted_producer.sql"),
    "\n",
    include_str!("../../../database/migrations/0004_plugin_runtime_all_capabilities.sql"),
    "\n",
    include_str!("../../../database/migrations/0005_collection_observation_target.sql"),
    "\n",
    include_str!("../../../database/migrations/0006_collection_acquisition_chain.sql"),
    "\n",
    include_str!("../../../database/migrations/0007_execution_station.sql"),
    "\n",
    include_str!("../../../database/migrations/0008_collection_risk_pause.sql"),
    "\n",
    include_str!("../../../database/migrations/0009_work_order_station.sql"),
    "\n",
    include_str!("../../../database/migrations/0010_work_order_lease.sql"),
    "\n",
    include_str!("../../../database/migrations/0011_execution_gate.sql"),
    "\n",
    include_str!("../../../database/migrations/0012_target_monitor_schedule.sql"),
    "\n",
    include_str!("../../../database/migrations/0013_drop_execution_gate.sql"),
    "\n",
    include_str!("../../../database/migrations/0014_target_group.sql"),
    "\n",
    include_str!("../../../database/migrations/0015_material_projection.sql"),
    "\n",
    include_str!("../../../database/migrations/0016_material_social_lanes.sql"),
    "\n",
    include_str!("../../../database/migrations/0017_material_media_projection.sql"),
    "\n",
    include_str!("../../../database/migrations/0018_material_discovery_lane.sql"),
    "\n",
    include_str!("../../../database/migrations/0019_work_order_lease_task_sequence.sql"),
    "\n",
    include_str!("../../../database/migrations/0020_observation_runtime_automation.sql"),
    "\n",
    include_str!("../../../database/migrations/0021_discovery_cover_media_acquisition.sql"),
    "\n",
    include_str!("../../../database/migrations/0022_material_deepening_scope.sql"),
    "\n",
    include_str!("../../../database/migrations/0023_material_engagement_and_media_components.sql"),
    "\n",
    include_str!("../../../database/migrations/0024_media_processing_runtime.sql"),
    "\n",
    include_str!("../../../database/migrations/0025_comment_current_projection.sql"),
    "\n",
    include_str!("../../../database/migrations/0026_work_resource_read.sql"),
    "\n",
    include_str!("../../../database/migrations/0027_unified_media_resource.sql"),
    "\n",
    include_str!("../../../database/migrations/0029_author_avatar_media.sql"),
    "\n",
    include_str!("../../../database/migrations/0030_comment_image_media.sql"),
    "\n",
    include_str!("../../../database/migrations/0031_topic_workspace.sql"),
    "\n",
    include_str!("../../../database/migrations/0032_author_profile_avatar_media.sql"),
    "\n",
    include_str!("../../../database/migrations/0033_dispatch_failure_recovery.sql"),
    "\n",
    include_str!("../../../database/migrations/0034_collection_control_closure.sql"),
    "\n",
    include_str!("../../../database/migrations/0035_claimed_station_auto_acceptance.sql"),
    "\n",
    include_str!("../../../database/migrations/0036_monitor_scheduling_clarity.sql"),
    "\n",
    include_str!("../../../database/migrations/0037_collection_scheduler_scale.sql"),
    "\n",
    include_str!("../../../database/migrations/0038_detail_only_material_scope.sql"),
    "\n",
    include_str!("../../../database/migrations/0041_observation_domain.sql"),
    "\n",
    include_str!("../../../database/migrations/0042_keyword_monitoring_lifecycle.sql"),
    "\n",
    include_str!("../../../database/migrations/0044_cross_industry_comment.sql"),
    "\n",
    include_str!("../../../database/migrations/0045_deep_archive_recovery.sql"),
    "\n",
    include_str!("../../../database/migrations/0046_keyword_sampling_policy.sql"),
    "\n",
    include_str!("../../../database/migrations/0047_collection_detail_failure_boundary.sql"),
    "\n",
    include_str!("../../../database/migrations/0052_work_order_expiry.sql"),
    "\n",
    include_str!("../../../database/migrations/0061_material_retirement.sql"),
    "\n",
    include_str!("../../../database/migrations/0062_human_moment.sql"),
    "\n",
    include_str!("../../../database/migrations/0063_content_author_attribution.sql"),
    "\n",
    include_str!("../../../database/migrations/0064_account_observation_normalization.sql"),
    "\n",
    include_str!("../../../database/migrations/0065_account_observation_bootstrap.sql"),
    "\n",
    include_str!("../../../database/migrations/0080_scheduler_admission_failure_reasons.sql"),
    "\n",
    include_str!("../../../database/migrations/0071_cross_industry_sampling_provenance.sql"),
    "\n",
    include_str!("../../../database/migrations/0076_monitor_rule_slots.sql"),
    "\n",
    include_str!("../../../database/migrations/0078_monitor_rule_owns_its_schedule.sql"),
    "\n",
    include_str!("../../../database/migrations/0089_detail_page_session_replay_safety.sql"),
    "\n",
    include_str!(
        "../../../database/migrations/0090_detail_page_grant_recovery_and_risk_cooldown.sql"
    ),
    "\n",
    include_str!("../../../database/migrations/0092_detail_page_session_recovery_boundary.sql"),
    "\n",
    include_str!("../../../database/migrations/0093_capture_delivery_rejection.sql"),
    "\n",
    include_str!("../../../database/migrations/0094_corpus_evidence_read_recovery.sql"),
    "\n",
    include_str!("../../../database/migrations/0095_detail_page_url_rejection.sql"),
    "\n",
    include_str!(
        "../../../database/migrations/0096_detail_page_session_lane_delivery_identities.sql"
    ),
    "\n",
    include_str!("../../../database/migrations/0097_collection_execution_input_eligibility.sql"),
    "\n",
    include_str!("../../../database/migrations/0098_scheduler_tick_steps_and_readiness.sql"),
    "\n",
    include_str!("../../../database/migrations/0099_collection_selector_health.sql"),
    include_str!("../../../database/migrations/0100_collection_hot_path_indexes.sql"),
    include_str!("../../../database/migrations/0101_collection_command_reason_vocabulary.sql"),
    "\n",
    include_str!("../../../database/migrations/0103_domain_membership_and_usage.sql"),
    "\n",
    include_str!("../../../database/migrations/0113_creator_patrol_detail_follow.sql"),
    include_str!("../../../database/migrations/0129_note_material_hashtags.sql"),
);

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn complete_migration_set_applies_collection_control_0037() {
    let database = proof_database("collection_control_full_migrations").await;

    assert!(
        collection_control_schema_is_ready(&database)
            .await
            .expect("schema readiness is readable")
    );
    let relations: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT to_regclass(name)::text FROM unnest(ARRAY[ \
             'installation_credential', \
             'platform_observation_account', \
             'platform_observation_account_binding', \
             'platform_observation_account_eligibility_observation', \
             'collection_monitor_rule_revision', \
             'collection_monitor_rule_command_receipt', \
             'collection_scheduler_target_decision' \
         ]) AS name",
    )
    .fetch_all(database.pool())
    .await
    .expect("0034 relations are inspectable");
    assert!(relations.iter().all(Option::is_some));

    let accepting_default: String = sqlx::query_scalar(
        "SELECT column_default FROM information_schema.columns \
         WHERE table_schema=current_schema() AND table_name='execution_station' \
           AND column_name='accepting_tasks'",
    )
    .fetch_one(database.pool())
    .await
    .expect("station acceptance gate exists");
    assert_eq!(accepting_default, "false");
    let transition_constraint: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint \
         WHERE conname='execution_station_acceptance_transition_reason_code_check')",
    )
    .fetch_one(database.pool())
    .await
    .expect("0035 transition contract remains inspectable after 0036");
    assert!(transition_constraint);

    let binding_deadline_present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns \
         WHERE table_schema=current_schema() \
           AND table_name='platform_observation_account_binding' \
           AND column_name='confirmed_until')",
    )
    .fetch_one(database.pool())
    .await
    .expect("the normalized binding schema is inspectable");
    assert!(
        !binding_deadline_present,
        "0064 removes the former calendar-expiry gate rather than merely ignoring it in Rust"
    );
    let observation_expiry_is_optional: bool = sqlx::query_scalar(
        "SELECT is_nullable='YES' FROM information_schema.columns \
         WHERE table_schema=current_schema() \
           AND table_name='platform_observation_account_eligibility_observation' \
           AND column_name='expires_at'",
    )
    .fetch_one(database.pool())
    .await
    .expect("the observation schema retains a nullable historic expiry field");
    assert!(observation_expiry_is_optional);
    let observation_sequence_is_required: bool = sqlx::query_scalar(
        "SELECT is_nullable='NO' FROM information_schema.columns \
         WHERE table_schema=current_schema() \
           AND table_name='platform_observation_account_eligibility_observation' \
           AND column_name='observation_sequence'",
    )
    .fetch_one(database.pool())
    .await
    .expect("the current observation order is represented in the schema");
    assert!(
        observation_sequence_is_required,
        "0065 makes latest account state append-ordered rather than UUID tie-broken"
    );
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn schema_readiness_requires_relations_in_the_current_schema() {
    let database = proof_database("collection_control_schema_readiness").await;
    let schema: String = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(database.pool())
        .await
        .expect("proof schema is identifiable");
    let shadow_schema = format!("{schema}_shadow");

    // The old unqualified to_regclass checks could accept this shadow relation once it appeared
    // later in search_path, even though the current schema was missing the real relation.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE SCHEMA {shadow_schema}; \
         CREATE TABLE {shadow_schema}.installation_credential (placeholder text); \
         ALTER TABLE installation_credential RENAME TO installation_credential_missing; \
         SET search_path TO {schema},{shadow_schema};"
    )))
    .execute(database.pool())
    .await
    .expect("proof shadows only the missing relation outside the current schema");

    assert!(
        !collection_control_schema_is_ready(&database)
            .await
            .expect("schema readiness remains readable"),
        "a relation in a later search_path schema cannot make a partial current schema ready"
    );
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn claimed_installation_auto_accepts_but_a_person_pause_survives_replacement() {
    let database = proof_database("control_claim_auto_accept").await;
    let station_ref = register_station(&database, "临时工位名", 200)
        .await
        .expect("person registers the station");
    rename_station(&database, station_ref, "本机 Chrome")
        .await
        .expect("person sets the canonical station name in Runtime");
    open_claim_window(&database, station_ref, 1)
        .await
        .expect("claim window opens");

    let first = check_in_installation(
        &database,
        &InstallationCheckIn {
            install_key: "auto-accept-first",
            installation_credential: None,
            plugin_version: "0.8.57",
            browser_label: Some("Chrome"),
            capabilities: serde_json::json!(["author_profile"]),
            selector_health: None,
        },
    )
    .await
    .expect("claimed installation checks in");
    let first_installation = match first {
        CheckInOutcome::Claimed {
            installation_ref,
            station_ref: claimed_station_ref,
            station_display_name,
            accepting_tasks,
            ..
        } => {
            assert_eq!(claimed_station_ref, station_ref);
            assert_eq!(station_display_name, "本机 Chrome");
            assert!(accepting_tasks, "claim enables the default acceptance mode");
            installation_ref
        }
        other => panic!("claim window must match the first installation; got {other:?}"),
    };
    let accepting: bool =
        sqlx::query_scalar("SELECT accepting_tasks FROM execution_station WHERE station_ref=$1")
            .bind(station_ref)
            .fetch_one(database.pool())
            .await
            .expect("acceptance state is readable");
    assert!(accepting);

    set_station_accepting(&database, station_ref, false, "person")
        .await
        .expect("person can explicitly pause future work");
    let replacement = check_in_installation(
        &database,
        &InstallationCheckIn {
            install_key: "auto-accept-replacement",
            installation_credential: None,
            plugin_version: "0.8.57",
            browser_label: Some("Chrome"),
            capabilities: serde_json::json!(["author_profile"]),
            selector_health: None,
        },
    )
    .await
    .expect("replacement checks in through the still-open claim window");
    match replacement {
        CheckInOutcome::Claimed {
            station_display_name,
            accepting_tasks,
            superseded,
            ..
        } => {
            assert_eq!(station_display_name, "本机 Chrome");
            assert!(
                !accepting_tasks,
                "a replacement must not undo person_disabled"
            );
            assert_eq!(superseded, Some(first_installation));
        }
        other => panic!("replacement must remain matched; got {other:?}"),
    }
    let latest_reason: String = sqlx::query_scalar(
        "SELECT reason_code FROM execution_station_acceptance_transition \
         WHERE station_ref=$1 ORDER BY occurred_at DESC,transition_ref DESC LIMIT 1",
    )
    .bind(station_ref)
    .fetch_one(database.pool())
    .await
    .expect("acceptance audit trail is readable");
    assert_eq!(latest_reason, "person_disabled");
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn legacy_registered_closed_default_also_auto_accepts_when_claimed() {
    let database = proof_database("control_legacy_claim_default").await;
    let station_ref = register_station(&database, "旧版本机 Chrome", 200)
        .await
        .expect("person registers the legacy default station");
    sqlx::query(
        "UPDATE execution_station_acceptance_transition \
         SET reason_code='registered_closed' WHERE station_ref=$1",
    )
    .bind(station_ref)
    .execute(database.pool())
    .await
    .expect("fixture represents the pre-0035 registered default");
    open_claim_window(&database, station_ref, 1)
        .await
        .expect("claim window opens");

    let outcome = check_in_installation(
        &database,
        &InstallationCheckIn {
            install_key: "legacy-default-claim",
            installation_credential: None,
            plugin_version: "0.8.57",
            browser_label: Some("Chrome"),
            capabilities: serde_json::json!(["author_profile"]),
            selector_health: None,
        },
    )
    .await
    .expect("legacy default station checks in");
    match outcome {
        CheckInOutcome::Claimed {
            station_display_name,
            accepting_tasks,
            ..
        } => {
            assert_eq!(station_display_name, "旧版本机 Chrome");
            assert!(
                accepting_tasks,
                "the historical default was never a person pause"
            );
        }
        other => panic!("claim window must match the legacy station; got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn account_identity_and_installation_credential_are_hash_only() {
    let database = proof_database("collection_control_hash_only").await;
    let installation = install(&database, "hash-only", "0.8.57").await;
    let raw_credential = installation
        .credential
        .as_deref()
        .expect("compatible check-in returns one credential");
    let raw_account_id = "raw-platform-account-id-must-not-persist";

    let receipt = report_account_eligibility(
        &database,
        installation.installation_ref,
        raw_credential,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: raw_account_id,
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("bounded account fact is accepted");
    assert_eq!(receipt.state, AccountEligibilityState::Usable);
    assert!(receipt.binding_required);

    let credential_row = sqlx::query(
        "SELECT credential_hash,hash_version FROM installation_credential \
         WHERE installation_ref=$1 AND revoked_at IS NULL",
    )
    .bind(installation.installation_ref)
    .fetch_one(database.pool())
    .await
    .expect("credential digest is persisted");
    let credential_hash: String = credential_row.get("credential_hash");
    assert_eq!(credential_hash.len(), 64);
    assert_eq!(credential_row.get::<String, _>("hash_version"), "sha256-v1");
    assert_ne!(credential_hash, raw_credential);

    let account_row = sqlx::query(
        "SELECT identity_digest,digest_version FROM platform_observation_account \
         WHERE account_ref=$1",
    )
    .bind(
        receipt
            .account_ref
            .expect("server returns the stable account ref"),
    )
    .fetch_one(database.pool())
    .await
    .expect("account digest is persisted");
    let identity_digest: String = account_row.get("identity_digest");
    assert_eq!(identity_digest.len(), 64);
    assert_eq!(
        account_row.get::<String, _>("digest_version"),
        "hmac-sha256-v1"
    );
    assert_ne!(identity_digest, raw_account_id);

    let persisted_control_rows: String = sqlx::query_scalar(
        "SELECT concat_ws('', \
             COALESCE((SELECT string_agg(to_jsonb(row_value)::text,'') \
                       FROM installation_credential row_value),''), \
             COALESCE((SELECT string_agg(to_jsonb(row_value)::text,'') \
                       FROM platform_observation_account row_value),''), \
             COALESCE((SELECT string_agg(to_jsonb(row_value)::text,'') \
                       FROM platform_observation_account_eligibility_observation row_value),'') \
         )",
    )
    .fetch_one(database.pool())
    .await
    .expect("bounded control persistence is inspectable");
    assert!(!persisted_control_rows.contains(raw_credential));
    assert!(!persisted_control_rows.contains(raw_account_id));

    let forbidden_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_schema=current_schema() \
           AND table_name IN ( \
               'installation_credential','platform_observation_account', \
               'platform_observation_account_binding', \
               'platform_observation_account_eligibility_observation') \
           AND (column_name LIKE '%raw%' OR column_name LIKE '%cookie%' \
                OR column_name LIKE '%token%' OR column_name LIKE '%password%' \
                OR column_name LIKE '%html%')",
    )
    .fetch_one(database.pool())
    .await
    .expect("privacy schema is inspectable");
    assert_eq!(forbidden_columns, 0);
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn credentials_require_compatible_version_and_rotation_activates_before_revoking_old() {
    let database = proof_database("collection_control_credentials").await;
    let legacy = install(&database, "legacy-credential", "0.8.33").await;
    assert!(legacy.credential.is_none());
    assert!(
        rotate_installation_credential(&database, legacy.installation_ref)
            .await
            .is_err(),
        "an explicit rotation cannot bypass the minimum plugin version"
    );
    let legacy_credential_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM installation_credential WHERE installation_ref=$1",
    )
    .bind(legacy.installation_ref)
    .fetch_one(database.pool())
    .await
    .expect("legacy credential absence is readable");
    assert_eq!(legacy_credential_count, 0);

    let current = install(&database, "current-credential", "0.8.57").await;
    let first_secret = current
        .credential
        .as_deref()
        .expect("minimum version receives a one-time secret")
        .to_owned();
    let rotated = rotate_installation_credential(&database, current.installation_ref)
        .await
        .expect("compatible installation rotates its credential");
    let second_secret = rotated.raw_credential.expose_once().to_owned();
    assert_ne!(first_secret, second_secret);
    let debug = format!("{rotated:?}");
    assert!(debug.contains("[REDACTED]"));
    assert!(!debug.contains(&second_secret));

    report_account_eligibility(
        &database,
        current.installation_ref,
        &first_secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "rotation-proof-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("the old active credential remains usable while rotation is pending");
    assert!(matches!(
        report_account_eligibility(
            &database,
            current.installation_ref,
            &second_secret,
            AccountEligibilityObservation::Authenticated {
                raw_platform_account_id: "rotation-proof-account",
            },
            Some(DIGEST_KEY),
        )
        .await,
        Err(CollectionControlError::InvalidCredential)
    ));
    activate_installation_credential(
        &database,
        current.installation_ref,
        rotated.credential_ref,
        &second_secret,
    )
    .await
    .expect("the pending rotation activates from its raw hash acknowledgement");
    assert!(matches!(
        report_account_eligibility(
            &database,
            current.installation_ref,
            &first_secret,
            AccountEligibilityObservation::Authenticated {
                raw_platform_account_id: "rotation-proof-account",
            },
            Some(DIGEST_KEY),
        )
        .await,
        Err(CollectionControlError::InvalidCredential)
    ));
    report_account_eligibility(
        &database,
        current.installation_ref,
        &second_secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "rotation-proof-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("rotated credential is the only usable secret");

    let rows = sqlx::query(
        "SELECT activated_at IS NOT NULL AND revoked_at IS NULL AS active,revoke_reason_code \
         FROM installation_credential WHERE installation_ref=$1 ORDER BY issued_at",
    )
    .bind(current.installation_ref)
    .fetch_all(database.pool())
    .await
    .expect("credential history is readable");
    assert_eq!(rows.len(), 2);
    assert!(!rows[0].get::<bool, _>("active"));
    assert_eq!(
        rows[0]
            .get::<Option<String>, _>("revoke_reason_code")
            .as_deref(),
        Some("rotated")
    );
    assert!(rows[1].get::<bool, _>("active"));
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn account_binding_is_one_to_one_and_does_not_expire_by_calendar() {
    let database = proof_database("collection_control_binding").await;
    let first = ready_installation_without_account(&database, "binding-first").await;
    let second = ready_installation_without_account(&database, "binding-second").await;
    let first_secret = first.credential.as_deref().expect("first secret exists");
    let second_secret = second.credential.as_deref().expect("second secret exists");

    let first_observation = report_account_eligibility(
        &database,
        first.installation_ref,
        first_secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "same-account-across-installations",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("first installation reports the account");
    let account_ref = first_observation.account_ref.expect("account ref exists");
    let emitted_expiry: Option<String> = sqlx::query_scalar(
        "SELECT expires_at::text FROM platform_observation_account_eligibility_observation \
         WHERE account_ref=$1 AND installation_ref=$2 ORDER BY observation_sequence DESC LIMIT 1",
    )
    .bind(account_ref)
    .bind(first.installation_ref)
    .fetch_one(database.pool())
    .await
    .expect("fresh account observation is readable");
    assert_eq!(
        emitted_expiry, None,
        "new observations do not encode a synthetic expiry deadline"
    );
    bind_observation_account(&database, account_ref, first.installation_ref, "person")
        .await
        .expect("person confirms the first binding");

    let second_observation = report_account_eligibility(
        &database,
        second.installation_ref,
        second_secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "same-account-across-installations",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("second installation reports the same account");
    assert_eq!(second_observation.account_ref, Some(account_ref));
    bind_observation_account(&database, account_ref, second.installation_ref, "person")
        .await
        .expect("moving the account ends the old binding");

    let active_bindings: Vec<Uuid> = sqlx::query_scalar(
        "SELECT installation_ref FROM platform_observation_account_binding \
         WHERE account_ref=$1 AND ended_at IS NULL",
    )
    .bind(account_ref)
    .fetch_all(database.pool())
    .await
    .expect("active bindings are readable");
    assert_eq!(active_bindings, vec![second.installation_ref]);
    let ended_reason: String = sqlx::query_scalar(
        "SELECT end_reason_code FROM platform_observation_account_binding \
         WHERE account_ref=$1 AND installation_ref=$2 AND ended_at IS NOT NULL",
    )
    .bind(account_ref)
    .bind(first.installation_ref)
    .fetch_one(database.pool())
    .await
    .expect("old binding history is retained");
    assert_eq!(ended_reason, "person_unbound");

    retire_station(&database, first.station_ref, "binding proof complete")
        .await
        .expect("the earlier station no longer competes in capacity selection");
    sqlx::query(
        "UPDATE platform_observation_account_binding \
         SET bound_at=scope_001_now()-interval '31 days' \
         WHERE account_ref=$1 AND installation_ref=$2 AND ended_at IS NULL",
    )
    .bind(account_ref)
    .bind(second.installation_ref)
    .execute(database.pool())
    .await
    .expect("proof moves the audit timestamp without ending the binding");
    assert_capacity_reason(&database, "available").await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn observed_account_change_blocks_claims_until_a_person_confirms_the_new_binding() {
    let database = proof_database("collection_control_observed_account_change").await;
    let installation =
        ready_installation_without_account(&database, "observed-account-change").await;
    let secret = installation
        .credential
        .as_deref()
        .expect("compatible installation has a secret");

    let original = report_account_eligibility(
        &database,
        installation.installation_ref,
        secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "observed-account-a",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("the original account observation is recorded");
    let original_account = original.account_ref.expect("original account ref exists");
    bind_observation_account(
        &database,
        original_account,
        installation.installation_ref,
        "person",
    )
    .await
    .expect("person confirms the original account binding");
    assert_capacity_reason(&database, "available").await;

    let changed = report_account_eligibility(
        &database,
        installation.installation_ref,
        secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "observed-account-b",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("the newly observed account is recorded");
    let changed_account = changed.account_ref.expect("changed account ref exists");
    assert_ne!(changed_account, original_account);
    assert_capacity_reason(&database, "account_binding_changed").await;

    bind_observation_account(
        &database,
        changed_account,
        installation.installation_ref,
        "person",
    )
    .await
    .expect("person confirms the changed account binding");
    assert_capacity_reason(&database, "available").await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn server_projects_each_closed_account_signal_into_capacity() {
    let database = proof_database("collection_control_signal_projection").await;
    let installation = ready_installation_without_account(&database, "signal-projection").await;
    let secret = installation
        .credential
        .as_deref()
        .expect("compatible installation has a secret");
    let initial = report_account_eligibility(
        &database,
        installation.installation_ref,
        secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "signal-projection-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("account identity is established");
    let account_ref = initial.account_ref.expect("account ref exists");
    bind_observation_account(
        &database,
        account_ref,
        installation.installation_ref,
        "person",
    )
    .await
    .expect("person confirms the account binding");

    let cases = [
        (
            AccountEligibilityObservation::Authenticated {
                raw_platform_account_id: "signal-projection-account",
            },
            AccountEligibilityState::Usable,
            "available",
            false,
        ),
        (
            AccountEligibilityObservation::ExplicitBlock(
                ExplicitAccountEligibilitySignal::CooldownObserved,
            ),
            AccountEligibilityState::Cooling,
            "account_cooling",
            false,
        ),
        (
            AccountEligibilityObservation::ExplicitBlock(
                ExplicitAccountEligibilitySignal::LoginRequired,
            ),
            AccountEligibilityState::NeedsLogin,
            "account_needs_login",
            true,
        ),
        (
            AccountEligibilityObservation::ExplicitBlock(
                ExplicitAccountEligibilitySignal::AccessRestricted,
            ),
            AccountEligibilityState::Restricted,
            "account_restricted",
            false,
        ),
    ];
    for (observation, expected_state, expected_capacity, ages_negative_observation) in cases {
        let receipt = report_account_eligibility(
            &database,
            installation.installation_ref,
            secret,
            observation,
            Some(DIGEST_KEY),
        )
        .await
        .expect("closed producer signal is accepted");
        assert_eq!(receipt.state, expected_state);
        assert_capacity_reason(&database, expected_capacity).await;
        if ages_negative_observation {
            sqlx::query(
                "UPDATE platform_observation_account_eligibility_observation \
                 SET observed_at=scope_001_now()-interval '8 hours' \
                 WHERE account_ref=$1 AND installation_ref=$2 AND reason_code<>'login_required'",
            )
            .bind(account_ref)
            .bind(installation.installation_ref)
            .execute(database.pool())
            .await
            .expect("proof moves earlier account observations behind the latest signal");
            sqlx::query(
                "UPDATE platform_observation_account_eligibility_observation \
                 SET observed_at=scope_001_now()-interval '2 seconds' \
                 WHERE account_ref=$1 AND installation_ref=$2 AND reason_code='login_required'",
            )
            .bind(account_ref)
            .bind(installation.installation_ref)
            .execute(database.pool())
            .await
            .expect("proof ages an explicit negative account observation");
            assert_capacity_reason(&database, "account_needs_login").await;
        }
    }

    let usable = report_account_eligibility(
        &database,
        installation.installation_ref,
        secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "signal-projection-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("a real authenticated observation restores the account");
    assert_eq!(usable.state, AccountEligibilityState::Usable);
    assert_capacity_reason(&database, "available").await;

    // Pre-0064 producers wrote UNKNOWN/signal_incomplete when their DOM had not hydrated. It is
    // historical evidence of an inconclusive read, not an account block, and must not eclipse
    // the last conclusive usable observation.
    sqlx::query(
        "INSERT INTO platform_observation_account_eligibility_observation \
             (eligibility_ref,account_ref,installation_ref,eligibility_state,signal_version,reason_code) \
         VALUES ($1,$2,$3,'unknown','xhs-account-eligibility-v1','signal_incomplete')",
    )
    .bind(Uuid::new_v4())
    .bind(account_ref)
    .bind(installation.installation_ref)
    .execute(database.pool())
    .await
    .expect("legacy inconclusive account observation is representable");
    assert_capacity_reason(&database, "available").await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn account_observation_bootstrap_preserves_the_0064_current_projection_for_existing_rows() {
    let database =
        proof_database_before_account_observation_bootstrap("control_0065_upgrade").await;
    let station_ref = Uuid::new_v4();
    let installation_ref = Uuid::new_v4();
    let account_ref = Uuid::new_v4();
    sqlx::query("INSERT INTO execution_station (station_ref,display_name) VALUES ($1,'0065 upgrade station')")
        .bind(station_ref)
        .execute(database.pool())
        .await
        .expect("legacy station exists");
    sqlx::query(
        "INSERT INTO plugin_installation \
             (installation_ref,install_key,station_ref,claim_kind,claimed_at,plugin_version) \
         VALUES ($1,'0065-upgrade-install',$2,'person',scope_001_now(),'0.8.46')",
    )
    .bind(installation_ref)
    .bind(station_ref)
    .execute(database.pool())
    .await
    .expect("legacy installation exists");
    sqlx::query(
        "INSERT INTO platform_observation_account \
             (account_ref,platform,identity_digest,digest_version) \
         VALUES ($1,'xhs',$2,'hmac-sha256-v1')",
    )
    .bind(account_ref)
    .bind("a".repeat(64))
    .execute(database.pool())
    .await
    .expect("legacy account exists");

    let older = Uuid::parse_str("00000000-0000-0000-0000-0000000000ff").expect("uuid");
    let later_lower_uuid = Uuid::parse_str("00000000-0000-0000-0000-000000000001").expect("uuid");
    let later_higher_uuid = Uuid::parse_str("00000000-0000-0000-0000-000000000002").expect("uuid");
    for (eligibility_ref, state, reason, observed_at) in [
        (
            older,
            "restricted",
            "access_restricted",
            "2026-09-01T00:00:00Z",
        ),
        (
            later_lower_uuid,
            "usable",
            "authenticated",
            "2026-09-02T00:00:00Z",
        ),
        (
            later_higher_uuid,
            "needs_login",
            "login_required",
            "2026-09-02T00:00:00Z",
        ),
    ] {
        sqlx::query(
            "INSERT INTO platform_observation_account_eligibility_observation \
                 (eligibility_ref,account_ref,installation_ref,eligibility_state,signal_version,reason_code,observed_at) \
             VALUES ($1,$2,$3,$4,'xhs-account-eligibility-v1',$5,$6::timestamptz)",
        )
        .bind(eligibility_ref)
        .bind(account_ref)
        .bind(installation_ref)
        .bind(state)
        .bind(reason)
        .bind(observed_at)
        .execute(database.pool())
        .await
        .expect("0064 observation exists");
    }

    sqlx::raw_sql(include_str!(
        "../../../database/migrations/0065_account_observation_bootstrap.sql"
    ))
    .execute(database.pool())
    .await
    .expect("0065 upgrades a populated 0064 schema");
    let current: (Uuid, String) = sqlx::query_as(
        "SELECT eligibility_ref,eligibility_state \
         FROM platform_observation_account_eligibility_observation \
         WHERE installation_ref=$1 ORDER BY observation_sequence DESC LIMIT 1",
    )
    .bind(installation_ref)
    .fetch_one(database.pool())
    .await
    .expect("upgraded current observation is readable");
    assert_eq!(current, (later_higher_uuid, "needs_login".to_owned()));
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn unified_capacity_exposes_distinct_recoverable_reasons() {
    let database = dispatch_database("collection_control_capacity_reasons").await;
    let installation = install(&database, "capacity-reasons", "0.8.57").await;
    let original_secret = installation
        .credential
        .as_deref()
        .expect("current installation has a credential")
        .to_owned();

    set_station_accepting(&database, installation.station_ref, false, "person")
        .await
        .expect("person explicitly pauses the otherwise automatic station");
    assert_capacity_reason(&database, "station_not_accepting").await;
    set_station_accepting(&database, installation.station_ref, true, "person")
        .await
        .expect("person opens the station gate");
    sqlx::query("DELETE FROM installation_credential WHERE installation_ref=$1")
        .bind(installation.installation_ref)
        .execute(database.pool())
        .await
        .expect("proof removes the credential fact");
    assert_capacity_reason(&database, "installation_credential_missing").await;

    let restored = rotate_installation_credential(&database, installation.installation_ref)
        .await
        .expect("compatible installation receives a replacement credential");
    let secret = restored.raw_credential.expose_once().to_owned();
    assert_ne!(secret, original_secret);
    activate_installation_credential(
        &database,
        installation.installation_ref,
        restored.credential_ref,
        &secret,
    )
    .await
    .expect("replacement credential activates before later capacity gates are tested");
    sqlx::query("UPDATE plugin_installation SET plugin_version='0.8.33' WHERE installation_ref=$1")
        .bind(installation.installation_ref)
        .execute(database.pool())
        .await
        .expect("proof selects an unsupported version");
    assert_capacity_reason(&database, "plugin_version_unsupported").await;

    sqlx::query(
        "UPDATE plugin_installation SET plugin_version='0.8.57', \
             last_seen_at=scope_001_now()-interval '21 minutes' WHERE installation_ref=$1",
    )
    .bind(installation.installation_ref)
    .execute(database.pool())
    .await
    .expect("proof makes the installation stale");
    assert_capacity_reason(&database, "installation_stale").await;

    sqlx::query(
        "UPDATE plugin_installation SET last_seen_at=scope_001_now() WHERE installation_ref=$1",
    )
    .bind(installation.installation_ref)
    .execute(database.pool())
    .await
    .expect("proof restores installation freshness");
    assert_capacity_reason(&database, "available").await;

    let unbound_negative = report_account_eligibility(
        &database,
        installation.installation_ref,
        &secret,
        AccountEligibilityObservation::ExplicitBlock(
            ExplicitAccountEligibilitySignal::LoginRequired,
        ),
        Some(DIGEST_KEY),
    )
    .await
    .expect("an explicit unbound login block is retained at the installation boundary");
    assert_eq!(unbound_negative.account_ref, None);
    assert_eq!(unbound_negative.state, AccountEligibilityState::NeedsLogin);
    assert!(!unbound_negative.binding_required);
    assert!(!unbound_negative.binding_mismatch);
    assert_capacity_reason(&database, "account_needs_login").await;

    let observation = report_account_eligibility(
        &database,
        installation.installation_ref,
        &secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "capacity-reason-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("account fact is reported");
    assert!(observation.binding_required);
    assert!(!observation.binding_mismatch);
    assert_capacity_reason(&database, "available").await;
    let account_ref = observation.account_ref.expect("account ref exists");

    sqlx::query(
        "UPDATE platform_observation_account_eligibility_observation \
         SET observed_at=scope_001_now()-interval '21 minutes' \
         WHERE account_ref=$1 AND installation_ref=$2",
    )
    .bind(account_ref)
    .bind(installation.installation_ref)
    .execute(database.pool())
    .await
    .expect("proof ages the diagnostic account observation");
    assert_capacity_reason(&database, "available").await;
    report_account_eligibility(
        &database,
        installation.installation_ref,
        &secret,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "capacity-reason-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("fresh eligibility is restored");

    let target_ref = seed_target(&database, "creator", "pending_decision", "capacity-busy").await;
    grant_authorization(
        &database,
        &AuthorizationGrant {
            platform: "xhs",
            target_kind: "creator",
            lane: "deep_archive",
            purpose: "capacity busy proof",
            max_targets: Some(1),
            max_works_per_target: Some(20),
            valid_for_days: 1,
        },
    )
    .await
    .expect("bounded authorization is granted");
    let admitted = request_and_admit(
        &database,
        target_ref,
        "deep_archive",
        "capacity busy proof",
        "person",
    )
    .await
    .expect("ready capacity admits one work order");
    assert!(matches!(
        admitted.outcome,
        AdmissionOutcome::Admitted { .. }
    ));
    assert!(
        admitted.work_order_ref.is_some(),
        "admission creates queued work"
    );
    let work_order_ref = admitted
        .work_order_ref
        .expect("admission created a work order");
    let admitted_account_ref: Option<Uuid> = sqlx::query_scalar(
        "SELECT account_ref FROM collection_admission_decision WHERE decision_ref=$1",
    )
    .bind(admitted.decision_ref)
    .fetch_one(database.pool())
    .await
    .expect("the unbound observed identity is frozen on the admission decision");
    assert_eq!(
        admitted_account_ref, None,
        "admission records no fictional station or account; the claimant freezes that fact atomically"
    );
    // A queued order must still be blocked if a slider cooldown starts after admission.
    for _ in 0..2 {
        linggan_evidence::report_xhs_slider(
            &database,
            &installation.install_key,
            &secret,
            Uuid::new_v4(),
        )
        .await
        .unwrap();
    }
    let blocked = decide_dispatch(&database, &installation.install_key, &secret)
        .await
        .unwrap();
    assert!(
        matches!(blocked, DispatchDecision::ControlBlocked { reason_code } if reason_code == "installation_risk_cooldown")
    );
    sqlx::query("UPDATE collection_installation_risk_cooldown SET opened_at=scope_001_now()-interval '13 hours',until_at=scope_001_now()-interval '1 hour'")
        .execute(database.pool()).await.unwrap();
    let (lease_ref, task_id) = match decide_dispatch(&database, &installation.install_key, &secret)
        .await
        .expect("the claimed installation atomically selects and claims queued work")
    {
        DispatchDecision::Dispatch {
            lease_ref, task_id, ..
        } => (lease_ref, task_id),
        other => panic!("ready claimed installation must receive the queued work; got {other:?}"),
    };
    let claimed_account_ref: Option<Uuid> =
        sqlx::query_scalar("SELECT account_ref FROM collection_work_order WHERE work_order_ref=$1")
            .bind(work_order_ref)
            .fetch_one(database.pool())
            .await
            .expect("claim freezes the observed identity on the leased work order");
    assert_eq!(
        claimed_account_ref,
        Some(account_ref),
        "an observed identity remains a concurrency subject before person binding"
    );
    let switched_account = report_claimed_task_account_eligibility(
        &database,
        installation.installation_ref,
        &secret,
        task_id,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "capacity-reason-account-switched",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect(
        "the claimed task page reports its observed identity through the server-owned task context",
    );
    assert!(
        switched_account.frozen_account_mismatch,
        "a task claimed under account A must not continue when its page proves account B before either account is human-bound"
    );
    let preserved_account_ref: Option<Uuid> =
        sqlx::query_scalar("SELECT account_ref FROM collection_work_order WHERE work_order_ref=$1")
            .bind(work_order_ref)
            .fetch_one(database.pool())
            .await
            .expect("a mismatched observation does not rewrite the account frozen by the lease");
    assert_eq!(preserved_account_ref, Some(account_ref));
    sqlx::query("UPDATE collection_work_order SET account_ref=NULL WHERE work_order_ref=$1")
        .bind(work_order_ref)
        .execute(database.pool())
        .await
        .expect("proof recreates a first task leased before an identity was observed");
    let first_task_observation = report_claimed_task_account_eligibility(
        &database,
        installation.installation_ref,
        &secret,
        task_id,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "capacity-reason-account",
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("a task-page observation is accepted");
    assert!(
        !first_task_observation.account_busy,
        "the first task may promote its newly observed account when no other installation owns it"
    );
    let frozen_account_ref: Option<Uuid> =
        sqlx::query_scalar("SELECT account_ref FROM collection_work_order WHERE work_order_ref=$1")
            .bind(work_order_ref)
            .fetch_one(database.pool())
            .await
            .expect("the observed identity is frozen when the queued task is claimed");
    assert_eq!(
        frozen_account_ref,
        Some(account_ref),
        "the claimed task preserves account concurrency and identity revalidation before person binding"
    );
    assert_capacity_reason(&database, "station_busy").await;
    release_work_order_lease(&database, lease_ref, "revoked")
        .await
        .expect("proof releases the busy lease");
    bind_observation_account(
        &database,
        account_ref,
        installation.installation_ref,
        "person",
    )
    .await
    .expect("person may bind the observed identity after the first task");

    seed_accepted_daily_notes(&database, &installation, 200).await;
    assert_capacity_reason(&database, "station_daily_budget_reached").await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn target_deletion_preserves_immutable_domain_usage_and_its_work_order_history() {
    let database = proof_database("target_deletion_control_history").await;
    let target_ref = seed_target(
        &database,
        "creator",
        "pending_decision",
        "target-deletion-history",
    )
    .await;
    let authorization_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_acquisition_authorization \
             (authorization_ref,platform,target_kind,lane,max_targets,max_works_per_target,purpose,granted_by,expires_at, \
              allowed_task_templates,allowed_dispatch_lanes,max_work_units) \
         VALUES ($1,'xhs','creator','deep_archive',1,20,'target deletion proof','person', \
                 scope_001_now()+interval '1 day',ARRAY['creator_archive'],ARRAY['immediate'],20)",
    )
    .bind(authorization_ref)
    .execute(database.pool())
    .await
    .expect("authorization fixture is stored");
    let request_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_acquisition_request \
             (request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) \
         VALUES ($1,$2,'00000000-0000-4000-8000-000000000001','primary', \
                 'deep_archive','target deletion proof','person')",
    )
    .bind(request_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("request fixture is stored");
    let decision_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_admission_decision \
             (decision_ref,request_ref,outcome,reason_code,authorization_ref,target_ref) \
         VALUES ($1,$2,'admitted','target_deletion_proof',$3,$4)",
    )
    .bind(decision_ref)
    .bind(request_ref)
    .bind(authorization_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("admission fixture is stored");
    let work_order_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_work_order \
             (work_order_ref,decision_ref,target_ref,lane,max_works,stop_conditions, \
              dispatch_lane,queue_state,scheduled_for) \
         VALUES ($1,$2,$3,'deep_archive',20,'[\"maximum_quota\"]'::jsonb, \
                 'immediate','queued',scope_001_now())",
    )
    .bind(work_order_ref)
    .bind(decision_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("work order fixture is stored");
    sqlx::query(
        "INSERT INTO collection_work_order_domain_usage \
             (work_order_ref,request_ref,domain_ref,role,basis_kind) \
         VALUES ($1,$2,'00000000-0000-4000-8000-000000000001','primary','admitted')",
    )
    .bind(work_order_ref)
    .bind(request_ref)
    .execute(database.pool())
    .await
    .expect("the WorkOrder freezes its Domain purpose before the Lease");
    let station_ref = register_station(&database, "删除证明工位", 20)
        .await
        .expect("station fixture is stored");
    let lease_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_work_order_lease \
             (lease_ref,work_order_ref,station_ref,capture_identity,expires_at) \
         VALUES ($1,$2,$3,'{}'::jsonb,scope_001_now()+interval '1 hour')",
    )
    .bind(lease_ref)
    .bind(work_order_ref)
    .bind(station_ref)
    .execute(database.pool())
    .await
    .expect("lease fixture is stored");
    let command_identity_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_monitor_rule_command_identity \
             (command_identity_ref,target_ref,idempotency_key,command_kind,payload_digest,first_outcome,first_reason_code,work_order_ref,lease_ref) \
         VALUES ($1,$2,$3,'manual_observe',repeat('a',64),'applied','manual_observe_created',$4,$5)",
    )
    .bind(command_identity_ref)
    .bind(target_ref)
    .bind(Uuid::new_v4())
    .bind(work_order_ref)
    .bind(lease_ref)
    .execute(database.pool())
    .await
    .expect("command identity fixture is stored");
    sqlx::query(
        "INSERT INTO collection_monitor_rule_command_receipt \
             (command_receipt_ref,command_identity_ref,target_ref,idempotency_key,command_kind,expected_revision,payload_digest,actor,source,outcome,reason_code,work_order_ref,lease_ref) \
         VALUES ($1,$2,$3,$4,'manual_observe',0,repeat('a',64),'person','targets_ui','applied','manual_observe_created',$5,$6)",
    )
    .bind(Uuid::new_v4())
    .bind(command_identity_ref)
    .bind(target_ref)
    .bind(Uuid::new_v4())
    .bind(work_order_ref)
    .bind(lease_ref)
    .execute(database.pool())
    .await
    .expect("command receipt fixture is stored");
    let scheduler_run_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_scheduler_run \
             (scheduler_run_ref,scheduler_key,completed_at,outcome,considered_count,dispatched_count) \
         VALUES ($1,'patrol',scope_001_now(),'dispatched',1,1)",
    )
    .bind(scheduler_run_ref)
    .execute(database.pool())
    .await
    .expect("scheduler run fixture is stored");
    sqlx::query(
        "INSERT INTO collection_scheduler_target_decision \
             (target_decision_ref,scheduler_run_ref,target_ref,outcome,reason_code,work_order_ref,lease_ref) \
         VALUES ($1,$2,$3,'dispatched','dispatched',$4,$5)",
    )
    .bind(Uuid::new_v4())
    .bind(scheduler_run_ref)
    .bind(target_ref)
    .bind(work_order_ref)
    .bind(lease_ref)
    .execute(database.pool())
    .await
    .expect("scheduler decision fixture is stored");

    let preview = read_target_deletion_preview(&database, target_ref)
        .await
        .expect("preview query succeeds")
        .expect("target remains visible before deletion");
    assert_eq!(preview.work_orders, 1);
    assert_eq!(preview.leases, 1);
    assert_eq!(preview.blocking_work_order_usages, 1);
    assert_eq!(
        delete_observation_target(&database, target_ref, "target-deletion-history")
            .await
            .expect("deletion preserves immutable Domain usage"),
        TargetDeletionOutcome::BlockedByProtectedFacts { rows: 1 }
    );
    for (relation, query) in [
        (
            "collection_observation_target",
            "SELECT count(*) FROM collection_observation_target WHERE target_ref=$1",
        ),
        (
            "collection_work_order",
            "SELECT count(*) FROM collection_work_order WHERE target_ref=$1",
        ),
        (
            "collection_monitor_rule_command_identity",
            "SELECT count(*) FROM collection_monitor_rule_command_identity WHERE target_ref=$1",
        ),
        (
            "collection_monitor_rule_command_receipt",
            "SELECT count(*) FROM collection_monitor_rule_command_receipt WHERE target_ref=$1",
        ),
        (
            "collection_scheduler_target_decision",
            "SELECT count(*) FROM collection_scheduler_target_decision WHERE target_ref=$1",
        ),
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .bind(target_ref)
            .fetch_one(database.pool())
            .await
            .expect("deleted control relation is queryable");
        assert_eq!(count, 1, "{relation} remains with immutable Domain history");
    }
    let lease_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_work_order_lease WHERE work_order_ref=$1",
    )
    .bind(work_order_ref)
    .fetch_one(database.pool())
    .await
    .expect("deleted lease is queryable");
    assert_eq!(
        lease_count, 1,
        "the lease remains attached to its provenance"
    );
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn target_deletion_uses_identity_key_when_display_name_is_unknown() {
    let database = proof_database("target_deletion_unknown_name").await;
    let identity = TargetIdentity::creator("xhs", "target-deletion-identity")
        .expect("stable creator identity is valid");
    let (target, _) =
        store_pending_target(&database, &identity, TargetSource::Manual, None, None, None)
            .await
            .expect("target with unknown display name is stored");
    let preview = read_target_deletion_preview(&database, target.target_ref)
        .await
        .expect("preview query succeeds")
        .expect("target remains visible");
    assert_eq!(preview.confirmation_name, target.identity_key);
    assert_eq!(
        delete_observation_target(&database, target.target_ref, " ")
            .await
            .expect("blank confirmation is evaluated"),
        TargetDeletionOutcome::NameMismatch
    );
    assert_eq!(
        delete_observation_target(&database, target.target_ref, &preview.confirmation_name)
            .await
            .expect("identity confirmation deletes the target"),
        TargetDeletionOutcome::Deleted
    );
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn authorization_is_bounded_by_scope_not_by_target_count_or_purpose_text() {
    let database = proof_database("collection_control_authorization_bounds").await;
    let installation = ready_installation_without_account(&database, "authorization-bounds").await;
    make_account_usable(&database, &installation, "authorization-account").await;
    let authorization_ref = grant_authorization(
        &database,
        &AuthorizationGrant {
            platform: "xhs",
            target_kind: "creator",
            lane: "deep_archive",
            purpose: "bounded baseline",
            max_targets: Some(2),
            max_works_per_target: Some(20),
            valid_for_days: 1,
        },
    )
    .await
    .expect("one-target authorization is granted");
    let first_target = seed_target(&database, "creator", "pending_decision", "bound-first").await;
    let second_target = seed_target(&database, "creator", "pending_decision", "bound-second").await;

    let (first, second) = tokio::join!(
        request_and_admit(
            &database,
            first_target,
            "deep_archive",
            "first audit annotation",
            "person"
        ),
        request_and_admit(
            &database,
            second_target,
            "deep_archive",
            "different audit annotation",
            "person"
        )
    );
    let outcomes = [
        first.expect("first concurrent admission decides"),
        second.expect("second concurrent admission decides"),
    ];
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| outcome.work_order_ref.is_some())
            .count(),
        2,
        "purpose is audit text; two in-scope targets are admitted within the explicit bound"
    );
    let authorized_work_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM collection_work_order work_order \
         JOIN collection_admission_decision decision USING(decision_ref) \
         WHERE decision.authorization_ref=$1",
    )
    .bind(authorization_ref)
    .fetch_one(database.pool())
    .await
    .expect("authorized work count is readable");
    assert_eq!(authorized_work_count, 2);

    // 第三个同类目标同样放行：数量上限已取消（Mog 2026-09-08）。
    //
    // 一份授权覆盖的是**一类**目标，多观察一个同类对象并没有越过人当初批准的范围。
    // 授权仍然限定平台、目标类型、通道、用途与有效期，也仍然可以随时撤销——这条
    // 断言守的正是「取消的只有数量，其余边界一个没松」。
    let beyond_previous_limit =
        seed_target(&database, "creator", "pending_decision", "target-limit").await;
    let admitted_anyway = request_and_admit(
        &database,
        beyond_previous_limit,
        "deep_archive",
        "third audit annotation",
        "person",
    )
    .await
    .expect("a third in-scope target still produces a durable decision");
    assert!(
        admitted_anyway.work_order_ref.is_some(),
        "数量上限已取消，同一类目标不再因为「第几个」被拒"
    );
    let reason: String = sqlx::query_scalar(
        "SELECT reason_code FROM collection_admission_decision WHERE decision_ref=$1",
    )
    .bind(admitted_anyway.decision_ref)
    .fetch_one(database.pool())
    .await
    .expect("reason is readable");
    assert_eq!(reason, "within_authorization");

    // 范围之外仍然拒绝：换一条 lane 就不在这份授权里，边界依旧生效。
    let other_lane_target =
        seed_target(&database, "creator", "pending_decision", "other-lane").await;
    let refused = request_and_admit(
        &database,
        other_lane_target,
        "patrol",
        "out of scope annotation",
        "person",
    )
    .await
    .expect("an out-of-scope request still decides");
    assert!(
        refused.work_order_ref.is_none(),
        "取消的只是数量上限，通道范围仍然拦得住"
    );
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn monitor_rule_commands_are_revisioned_idempotent_and_side_effect_bounded() {
    let database = proof_database("collection_control_monitor_rules").await;
    let keyword_ref = seed_target(&database, "keyword", "pending_decision", "adhd-family").await;
    let command = MonitorRuleCommand {
        target_ref: keyword_ref,
        expected_revision: 0,
        idempotency_key: Uuid::new_v4(),
        kind: MonitorCommandKind::SaveRule,
        actor: MonitorCommandActor::Person,
        source: "targets_ui",
        draft: Some(fixed_rule(Some("hot"))),
        slot_key: None,
    };

    let applied = apply_monitor_rule_command(&database, &command)
        .await
        .expect("an incomplete keyword leaves a durable command receipt");
    assert_eq!(applied.outcome, MonitorCommandOutcomeKind::Rejected);
    assert_eq!(applied.reason_code, "baseline_not_ready");
    assert_eq!(applied.current_revision, 0);
    assert!(applied.applied_rule_revision_ref.is_none());

    // 修订、幂等和命令身份这组控制面合同仍须由可观察的创作者规则守住；创作者不受关键词
    // 建档门槛影响，因而不会把本用例的主张混进关键词的前置状态。
    let command_target = seed_target(
        &database,
        "creator",
        "pending_decision",
        "creator-rule-command-contract",
    )
    .await;
    let command = MonitorRuleCommand {
        target_ref: command_target,
        expected_revision: 0,
        idempotency_key: Uuid::new_v4(),
        kind: MonitorCommandKind::SaveRule,
        actor: MonitorCommandActor::Person,
        source: "targets_ui",
        draft: Some(creator_fixed_rule()),
        slot_key: None,
    };
    let applied = apply_monitor_rule_command(&database, &command)
        .await
        .expect("valid creator rule is applied");
    assert_eq!(applied.outcome, MonitorCommandOutcomeKind::Applied);
    assert_eq!(applied.reason_code, "rule_saved");
    assert_eq!(applied.current_revision, 1);
    assert!(applied.applied_rule_revision_ref.is_some());

    let replay = apply_monitor_rule_command(&database, &command)
        .await
        .expect("same identity and payload replays");
    assert_eq!(replay.outcome, MonitorCommandOutcomeKind::Replay);
    assert_eq!(
        replay.applied_rule_revision_ref,
        applied.applied_rule_revision_ref
    );

    let mut conflict = command.clone();
    conflict
        .draft
        .as_mut()
        .expect("draft exists")
        .fixed_interval_seconds = Some(43_201);
    let conflict = apply_monitor_rule_command(&database, &conflict)
        .await
        .expect("identity conflict is a durable command result");
    assert_eq!(
        conflict.outcome,
        MonitorCommandOutcomeKind::IdentityConflict
    );
    assert_eq!(conflict.reason_code, "identity_conflict");

    let stale = apply_monitor_rule_command(
        &database,
        &MonitorRuleCommand {
            idempotency_key: Uuid::new_v4(),
            ..command.clone()
        },
    )
    .await
    .expect("stale revision is a durable command result");
    assert_eq!(stale.outcome, MonitorCommandOutcomeKind::StaleRevision);
    assert_eq!(stale.current_revision, 1);

    let invalid_target =
        seed_target(&database, "keyword", "pending_decision", "invalid-window").await;
    let mut invalid_rule = fixed_rule(None);
    invalid_rule.all_day = false;
    invalid_rule.window_start_minute = Some(1_320);
    invalid_rule.window_end_minute = Some(360);
    let invalid = apply_monitor_rule_command(
        &database,
        &MonitorRuleCommand {
            target_ref: invalid_target,
            expected_revision: 0,
            idempotency_key: Uuid::new_v4(),
            kind: MonitorCommandKind::SaveRule,
            actor: MonitorCommandActor::Person,
            source: "targets_ui",
            draft: Some(invalid_rule),
            slot_key: None,
        },
    )
    .await
    .expect("cross-midnight window is durably rejected");
    assert_eq!(invalid.outcome, MonitorCommandOutcomeKind::Rejected);
    assert_eq!(invalid.reason_code, "invalid_schedule");

    let unsupported_interval_target = seed_target(
        &database,
        "keyword",
        "pending_decision",
        "unsupported-interval",
    )
    .await;
    let mut unsupported_interval = fixed_rule(None);
    unsupported_interval.fixed_interval_seconds = Some(43_201);
    unsupported_interval.fallback_interval_seconds = 43_201;
    let unsupported_interval = apply_monitor_rule_command(
        &database,
        &MonitorRuleCommand {
            target_ref: unsupported_interval_target,
            expected_revision: 0,
            idempotency_key: Uuid::new_v4(),
            kind: MonitorCommandKind::SaveRule,
            actor: MonitorCommandActor::Person,
            source: "targets_ui",
            draft: Some(unsupported_interval),
            slot_key: None,
        },
    )
    .await
    .expect("an unsupported fixed interval is durably rejected");
    assert_eq!(
        unsupported_interval.outcome,
        MonitorCommandOutcomeKind::Rejected
    );
    assert_eq!(unsupported_interval.reason_code, "invalid_interval");

    let creator_ref = seed_target(
        &database,
        "creator",
        "pending_decision",
        "creator-no-baseline",
    )
    .await;
    let creator = apply_monitor_rule_command(
        &database,
        &MonitorRuleCommand {
            target_ref: creator_ref,
            expected_revision: 0,
            idempotency_key: Uuid::new_v4(),
            kind: MonitorCommandKind::SaveRule,
            actor: MonitorCommandActor::Person,
            source: "targets_ui",
            draft: Some(creator_fixed_rule()),
            slot_key: None,
        },
    )
    .await
    .expect("creator observation rule does not require a historic baseline");
    assert_eq!(creator.outcome, MonitorCommandOutcomeKind::Applied);
    assert_eq!(creator.reason_code, "rule_saved");
    // 排期住在规则上（`0078`）：目标只说「在不在监控中」。
    let creator_schedule: (String, bool, Option<String>) = sqlx::query_as(
        "SELECT target.lifecycle_state,target.monitoring_enabled, \
                rule.monitor_next_run_at::text \
         FROM collection_observation_target target \
         JOIN collection_monitor_rule rule \
           ON rule.target_ref=target.target_ref AND rule.retired_at IS NULL \
         WHERE target.target_ref=$1",
    )
    .bind(creator_ref)
    .fetch_one(database.pool())
    .await
    .expect("creator rule and schedule update atomically");
    assert_eq!(creator_schedule.0, "monitoring");
    assert!(creator_schedule.1);
    assert!(creator_schedule.2.is_some());

    let side_effect_counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM collection_work_order), \
                (SELECT count(*) FROM collection_work_order_lease), \
                (SELECT count(*) FROM linggan_runtime_attempt)",
    )
    .fetch_one(database.pool())
    .await
    .expect("execution side effects are inspectable");
    assert_eq!(side_effect_counts, (0, 0, 0));
    let keyword_state: (String, bool) = sqlx::query_as(
        "SELECT lifecycle_state,monitoring_enabled FROM collection_observation_target \
         WHERE target_ref=$1",
    )
    .bind(keyword_ref)
    .fetch_one(database.pool())
    .await
    .expect("keyword target state is readable");
    assert_eq!(keyword_state, ("pending_decision".to_owned(), false));
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn target_list_toggle_uses_the_accepted_person_command_source() {
    let database = proof_database("collection_control_target_list_toggle").await;
    let target_ref = seed_target(&database, "creator", "pending_decision", "toggle-source").await;
    let saved = apply_monitor_rule_command(
        &database,
        &MonitorRuleCommand {
            target_ref,
            expected_revision: 0,
            idempotency_key: Uuid::new_v4(),
            kind: MonitorCommandKind::SaveRule,
            actor: MonitorCommandActor::Person,
            source: "targets_ui",
            draft: Some(creator_fixed_rule()),
            slot_key: None,
        },
    )
    .await
    .expect("the target has a current rule to toggle");
    assert_eq!(saved.current_revision, 1);

    let paused = toggle_target_patrol(&database, target_ref, false)
        .await
        .expect("the list pause command is accepted");
    assert_eq!(paused.reason_code, "monitor_paused");
    assert_eq!(paused.current_revision, 2);
    let paused_state: (String, bool) = sqlx::query_as(
        "SELECT lifecycle_state,monitoring_enabled FROM collection_observation_target \
         WHERE target_ref=$1",
    )
    .bind(target_ref)
    .fetch_one(database.pool())
    .await
    .expect("pause updates the target read model");
    assert_eq!(paused_state, ("paused".to_owned(), false));

    let resumed = toggle_target_patrol(&database, target_ref, true)
        .await
        .expect("the list resume command is accepted");
    assert_eq!(resumed.reason_code, "monitor_resumed");
    assert_eq!(resumed.current_revision, 3);
    let resumed_state: (String, bool) = sqlx::query_as(
        "SELECT lifecycle_state,monitoring_enabled FROM collection_observation_target \
         WHERE target_ref=$1",
    )
    .bind(target_ref)
    .fetch_one(database.pool())
    .await
    .expect("resume updates the target read model");
    assert_eq!(resumed_state, ("monitoring".to_owned(), true));
}

/// **一条规则都没有的目标必须照常出现在列表里。**
///
/// `0078` 删掉了「监控中必须有规则」那两条 CHECK——调度遍历规则，没有规则自然产不出到期项，
/// 它们守的失效模式不存在了。代价是这个状态在数据库层面变成合法的：列表的「自动巡查」那一列
/// 是几条规则的或，而 `bool_or` 在空集上返回 NULL 不是 false。Rust 侧那一列是非空布尔，
/// **读到 NULL 不是某一行显示错，是整页列表读不出来**。
#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn a_monitoring_target_without_any_rule_still_lists() {
    let database = proof_database("target_list_without_rule").await;
    let target_ref = seed_target(&database, "keyword", "monitoring", "无规则也要能列出").await;
    sqlx::query(
        "UPDATE collection_observation_target SET monitoring_enabled=true WHERE target_ref=$1",
    )
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("monitoring is a target-level fact on its own");

    let targets = list_targets(&database, None, None, 50)
        .await
        .expect("目标列表必须读得出来，哪怕这个目标一条规则都没配");
    let listed = targets
        .iter()
        .find(|target| target.target_ref == target_ref)
        .expect("the target is listed");
    assert!(
        !listed.monitoring_enabled,
        "没有任何规则就没有自动巡查——这是假，不是未知，更不是读不出来"
    );
    assert!(listed.next_patrol_at.is_none(), "没有规则就没有下次巡查");
}

/// **迁移要在已经有多条规则的库上跑得过去。**
///
/// 重排把同一个目标下的两条规则各自编回第 1 版——这正是新口径要的结果，却会当场撞上
/// 还没删的 `UNIQUE (target_ref, revision)`。顺序写反在空库上永远看不出来：所有证明库都是
/// 先建空库再用新代码逐条存规则，从不经过「旧数据重排」这一段。
#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn rule_schedule_migration_renumbers_a_target_that_already_has_two_rules() {
    let database = proof_database_before_rule_schedule("rule_schedule_0078").await;
    let target_ref = seed_target(&database, "keyword", "paused", "两条规则的历史数据").await;
    // `0076` 之后、`0078` 之前的真实形态：版本号按目标全局递增，两条规则各占一个号。
    let mut revision_refs = Vec::new();
    for (index, slot_key) in ["comprehensive", "most_liked"].into_iter().enumerate() {
        let rule_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO collection_monitor_rule (rule_ref,target_ref,slot_key,is_primary) \
             VALUES ($1,$2,$3,$4)",
        )
        .bind(rule_ref)
        .bind(target_ref)
        .bind(slot_key)
        .bind(index == 0)
        .execute(database.pool())
        .await
        .expect("legacy rule identity is seeded");
        let revision_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO collection_monitor_rule_revision \
                 (rule_revision_ref,target_ref,rule_ref,revision,mode,automatic_enabled,timezone, \
                  run_on_weekdays,run_on_weekends,all_day,fixed_interval_seconds, \
                  fallback_interval_seconds,surface_key,task_contract_version, \
                  rule_payload_digest,created_by) \
             VALUES ($1,$2,$3,$4,'fixed',true,'Asia/Shanghai',true,true,true,86400,86400, \
                     'keyword_search','linggan.producer.task-spec.v2',repeat('a',64),'person')",
        )
        .bind(revision_ref)
        .bind(target_ref)
        .bind(rule_ref)
        .bind(i32::try_from(index).expect("small index") + 1)
        .execute(database.pool())
        .await
        .expect("legacy globally numbered revision is seeded");
        sqlx::query("UPDATE collection_monitor_rule SET active_revision_ref=$2 WHERE rule_ref=$1")
            .bind(rule_ref)
            .bind(revision_ref)
            .execute(database.pool())
            .await
            .expect("the rule points at its current revision");
        revision_refs.push(revision_ref);
    }

    sqlx::raw_sql(AssertSqlSafe(RULE_SCHEDULE_MIGRATION.to_owned()))
        .execute(database.pool())
        .await
        .expect("0078 applies to a target that already has two rules");

    let revisions: Vec<(i32,)> = sqlx::query_as(
        "SELECT revision FROM collection_monitor_rule_revision \
         WHERE target_ref=$1 ORDER BY rule_revision_ref",
    )
    .bind(target_ref)
    .fetch_all(database.pool())
    .await
    .expect("renumbered revisions are readable");
    assert_eq!(
        revisions,
        vec![(1,), (1,)],
        "两条规则各自的第一版都是第 1 版——按规则计，不按目标"
    );
    let _ = revision_refs;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn keyword_lifecycle_migration_repairs_legacy_state_and_closes_the_write_path() {
    let database = proof_database_before_keyword_lifecycle("keyword_lifecycle_0042").await;
    let target_ref = seed_target(&database, "keyword", "archiving", "legacy-keyword-state").await;
    let rule_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_monitor_rule_revision \
             (rule_revision_ref,target_ref,revision,mode,automatic_enabled,timezone, \
              run_on_weekdays,run_on_weekends,all_day,fixed_interval_seconds, \
              fallback_interval_seconds,surface_key,task_contract_version,rule_payload_digest,created_by) \
         VALUES ($1,$2,1,'fixed',true,'Asia/Shanghai',true,true,true,86400,86400, \
                 'keyword_search','linggan.producer.task-spec.v2',repeat('a',64),'person')",
    )
    .bind(rule_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("legacy target is given the active automatic rule it already held in production");
    sqlx::query(
        "UPDATE collection_observation_target \
         SET active_monitor_rule_revision_ref=$2,monitoring_enabled=true, \
             monitor_schedule_anchor_at=scope_001_now(),monitor_next_run_at=scope_001_now() \
         WHERE target_ref=$1",
    )
    .bind(target_ref)
    .bind(rule_ref)
    .execute(database.pool())
    .await
    .expect("legacy contradictory state is seeded before 0042");

    sqlx::raw_sql(AssertSqlSafe(KEYWORD_LIFECYCLE_MIGRATION.to_owned()))
        .execute(database.pool())
        .await
        .expect("0042 repairs the historical keyword state before enforcing its invariant");

    let repaired: (String, bool, String) = sqlx::query_as(
        "SELECT target.lifecycle_state,target.monitoring_enabled,transition.reason_code \
         FROM collection_observation_target target \
         JOIN collection_observation_target_transition transition \
           ON transition.target_ref=target.target_ref \
         WHERE target.target_ref=$1 \
         ORDER BY transition.occurred_at DESC LIMIT 1",
    )
    .bind(target_ref)
    .fetch_one(database.pool())
    .await
    .expect("repaired target and its audit transition are readable");
    assert_eq!(
        repaired,
        (
            "monitoring".to_owned(),
            true,
            "keyword_lifecycle_repaired_0042".to_owned()
        )
    );

    let invalid_write = sqlx::query(
        "UPDATE collection_observation_target SET lifecycle_state='archiving' WHERE target_ref=$1",
    )
    .bind(target_ref)
    .execute(database.pool())
    .await;
    assert!(
        invalid_write.is_err(),
        "the database now rejects keyword archive states"
    );
}

#[test]
fn dynamic_cadence_requires_distinct_comparable_rounds_and_clamps_median_half() {
    let account_ref = Uuid::new_v4();
    let rule_revision_ref = Uuid::new_v4();
    let first_round_ref = Uuid::new_v4();
    let first = comparable_round(first_round_ref, rule_revision_ref, account_ref, 0);
    let duplicate_round = comparable_round(first_round_ref, rule_revision_ref, account_ref, 86_400);
    assert_eq!(
        dynamic_cadence(
            &[first.clone(), duplicate_round],
            "creator_profile",
            Some("default"),
            "linggan.producer.task-spec.v2",
            account_ref,
            rule_revision_ref,
        ),
        DynamicCadence::Unavailable {
            reason_code: "dynamic_unavailable"
        }
    );

    let rounds = [
        first.clone(),
        comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 86_400),
        comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 259_200),
        comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 518_400),
    ];
    assert_eq!(
        dynamic_cadence(
            &rounds,
            "creator_profile",
            Some("default"),
            "linggan.producer.task-spec.v2",
            account_ref,
            rule_revision_ref,
        ),
        DynamicCadence::Available {
            interval_seconds: 86_400
        }
    );

    let too_fast = [
        first.clone(),
        comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 3_600),
    ];
    assert_eq!(
        dynamic_cadence(
            &too_fast,
            "creator_profile",
            Some("default"),
            "linggan.producer.task-spec.v2",
            account_ref,
            rule_revision_ref,
        ),
        DynamicCadence::Available {
            interval_seconds: MINIMUM_MONITOR_INTERVAL_SECONDS
        }
    );

    let too_slow = [
        first.clone(),
        comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 30 * 86_400),
    ];
    assert_eq!(
        dynamic_cadence(
            &too_slow,
            "creator_profile",
            Some("default"),
            "linggan.producer.task-spec.v2",
            account_ref,
            rule_revision_ref,
        ),
        DynamicCadence::Available {
            interval_seconds: MAXIMUM_MONITOR_INTERVAL_SECONDS
        }
    );

    let mut wrong_lens = first;
    wrong_lens.exact_publication_time = false;
    assert_eq!(
        dynamic_cadence(
            &[
                wrong_lens,
                comparable_round(Uuid::new_v4(), rule_revision_ref, account_ref, 86_400,),
            ],
            "creator_profile",
            Some("default"),
            "linggan.producer.task-spec.v2",
            account_ref,
            rule_revision_ref,
        ),
        DynamicCadence::Unavailable {
            reason_code: "dynamic_unavailable"
        }
    );
}

#[derive(Debug)]
struct Installed {
    station_ref: Uuid,
    installation_ref: Uuid,
    install_key: String,
    credential: Option<String>,
}

async fn install(database: &Database, label: &str, version: &str) -> Installed {
    let station_ref = register_station(database, label, 200)
        .await
        .expect("station is registered");
    open_claim_window(database, station_ref, 1)
        .await
        .expect("station claim window opens");
    let install_key = Uuid::new_v4().to_string();
    let outcome = check_in_installation(
        database,
        &InstallationCheckIn {
            install_key: &install_key,
            installation_credential: None,
            plugin_version: version,
            browser_label: Some(label),
            capabilities: serde_json::json!([
                "author_profile",
                "profile_discovery",
                "discovery_search"
            ]),
            selector_health: None,
        },
    )
    .await
    .expect("installation checks in");
    match outcome {
        CheckInOutcome::Claimed {
            installation_ref,
            station_ref: claimed_station,
            credential,
            ..
        } => {
            assert_eq!(claimed_station, station_ref);
            let credential = if let Some(issued) = credential {
                let raw = issued.raw_credential.expose_once().to_owned();
                activate_installation_credential(
                    database,
                    installation_ref,
                    issued.credential_ref,
                    &raw,
                )
                .await
                .expect("proof installation activates its pending credential");
                Some(raw)
            } else {
                None
            };
            Installed {
                station_ref,
                installation_ref,
                install_key,
                credential,
            }
        }
        other => panic!("open claim window must claim the installation; got {other:?}"),
    }
}

async fn ready_installation_without_account(database: &Database, label: &str) -> Installed {
    let installation = install(database, label, "0.8.57").await;
    set_station_accepting(database, installation.station_ref, true, "person")
        .await
        .expect("person enables station acceptance");
    installation
}

async fn make_account_usable(database: &Database, installation: &Installed, raw_account_id: &str) {
    let receipt = report_account_eligibility(
        database,
        installation.installation_ref,
        installation
            .credential
            .as_deref()
            .expect("compatible installation has a credential"),
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: raw_account_id,
        },
        Some(DIGEST_KEY),
    )
    .await
    .expect("account eligibility is reported");
    bind_observation_account(
        database,
        receipt.account_ref.expect("account ref exists"),
        installation.installation_ref,
        "person",
    )
    .await
    .expect("person binds the account");
}

async fn assert_capacity_reason(database: &Database, expected: &str) {
    let capacity = read_capacity(database, "xhs", "creator", "deep_archive")
        .await
        .expect("capacity is readable");
    assert_eq!(
        capacity.reason_code(),
        expected,
        "capacity was {capacity:?}"
    );
    if expected == "available" {
        assert!(matches!(capacity, Capacity::Available { .. }));
    }
}

/// 把一个目标置成「正在监控」，并给它一张 patrol 工单。
///
/// `queue_state` 与 `failure_count` 是这组用例真正要摆布的两个变量。
async fn seed_monitored_patrol_order(
    database: &Database,
    identity_key: &str,
    queue_state: &str,
    failure_count: i32,
) -> Uuid {
    let target_ref = seed_target(database, "keyword", "pending_decision", identity_key).await;
    let rule_ref = Uuid::new_v4();
    // 规则版本必须挂在一条规则身份上（`0076`）：一个目标可以同时有几条口径不同的规则，
    // 版本是「这条规则改过几次」，不挂身份就说不清它是哪条规则的历史。
    let rule_identity_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_monitor_rule (rule_ref,target_ref,slot_key) \
         VALUES ($1,$2,'primary')",
    )
    .bind(rule_identity_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("monitor rule identity fixture is stored");
    sqlx::query(
        "INSERT INTO collection_monitor_rule_revision              (rule_revision_ref,target_ref,rule_ref,revision,mode,automatic_enabled,timezone,               run_on_weekdays,run_on_weekends,all_day,fixed_interval_seconds,               fallback_interval_seconds,surface_key,task_contract_version,rule_payload_digest,created_by)          VALUES ($1,$2,$3,1,'fixed',true,'Asia/Shanghai',true,true,true,86400,86400,                  'keyword_search','linggan.producer.task-spec.v2',repeat('a',64),'person')",
    )
    .bind(rule_ref)
    .bind(target_ref)
    .bind(rule_identity_ref)
    .execute(database.pool())
    .await
    .expect("monitor rule fixture is stored");
    sqlx::query("UPDATE collection_monitor_rule SET active_revision_ref=$2 WHERE rule_ref=$1")
        .bind(rule_identity_ref)
        .bind(rule_ref)
        .execute(database.pool())
        .await
        .expect("the rule points at its current revision");
    // 「在监控中」是目标自己的事实；「按哪些口径巡查」住在规则上（`0078`）。
    sqlx::query(
        "UPDATE collection_observation_target SET monitoring_enabled=true WHERE target_ref=$1",
    )
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("target is put under monitoring");

    let request_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_acquisition_request \
             (request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) \
         VALUES ($1,$2,'00000000-0000-4000-8000-000000000001','primary', \
                 'patrol','patrol blocked state proof','person')",
    )
    .bind(request_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("request fixture is stored");
    let decision_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_admission_decision (decision_ref,request_ref,outcome,reason_code,target_ref)          VALUES ($1,$2,'defer','patrol_blocked_state_proof',$3)",
    )
    .bind(decision_ref)
    .bind(request_ref)
    .bind(target_ref)
    .execute(database.pool())
    .await
    .expect("decision fixture is stored");
    let work_order_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_work_order              (work_order_ref,decision_ref,target_ref,lane,max_works,stop_conditions,               queue_state,scheduled_for,dispatch_failure_count)          VALUES ($1,$2,$3,'patrol',200,'[\"maximum_quota\"]'::jsonb,$4,scope_001_now(),$5)",
    )
    .bind(work_order_ref)
    .bind(decision_ref)
    .bind(target_ref)
    .bind(queue_state)
    .bind(failure_count)
    .execute(database.pool())
    .await
    .expect("patrol work order fixture is stored");

    // `leased` 必须配一行**真实且已过期**的租约，否则造出来的是生产不可能出现的状态：
    // 置位 queue_state 与插入租约在同一事务里发生，失败处理也会同事务打回 queued 并释放。
    // 少了这一行，`active_patrol` 的 LEFT JOIN 全为 NULL，判断会从「租约已过期」那条分支
    // 旁落到「根本没有租约」上——于是租约到期比较写反了也照样绿。
    if queue_state == "leased" {
        let station_ref = register_station(database, &format!("受阻证明工位 {identity_key}"), 200)
            .await
            .expect("station fixture is stored");
        sqlx::query(
            "INSERT INTO collection_work_order_lease \
                 (lease_ref,work_order_ref,station_ref,capture_identity,issued_at,expires_at) \
             VALUES ($1,$2,$3,'{}'::jsonb, \
                     scope_001_now()-interval '2 hours',scope_001_now()-interval '1 hour')",
        )
        .bind(Uuid::new_v4())
        .bind(work_order_ref)
        .bind(station_ref)
        .execute(database.pool())
        .await
        .expect("expired lease fixture is stored");
    }
    target_ref
}

/// 派发失败会自动重排队，失败计数是那次重试的留痕、永久留在工单上。
///
/// 只看计数 >0 就判「受阻」，会把**重试后已经成功**的工单也标成受阻，而且永不恢复。
/// 2026-09-11 真实复现：一次关键词巡检两次 `page_timeout` 后第三次成功、20 条全部入库，
/// 目标却在列表上显示「受阻」。库里所有带失败计数的工单当时全是 completed/cancelled，
/// 一张卡住的都没有——**这个标记从来没有正确工作过**，而一个永远亮的警告等于没有警告。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn a_patrol_that_recovered_after_retries_is_not_reported_as_blocked() {
    let database = proof_database("patrol_blocked_after_recovery").await;
    let recovered =
        seed_monitored_patrol_order(&database, "patrol-recovered", "completed", 2).await;
    let cancelled =
        seed_monitored_patrol_order(&database, "patrol-cancelled", "cancelled", 1).await;

    // 摘要按目标对象读，所以先把这两个目标从列表里取回来。
    let targets = list_targets(&database, None, None, 50)
        .await
        .expect("targets are listable");
    let summaries = read_target_observation_summaries(&database, &targets)
        .await
        .expect("observation summaries are readable");
    assert_ne!(
        summaries
            .get(&recovered)
            .map(|summary| summary.patrol_state),
        Some(PatrolReadState::Blocked),
        "重试后已完成的巡检不是受阻"
    );
    assert_ne!(
        summaries
            .get(&cancelled)
            .map(|summary| summary.patrol_state),
        Some(PatrolReadState::Blocked),
        "人为取消的工单不是受阻"
    );
}

/// 真卡住时仍然要报受阻：工单还没结束、**租约已签发但已过期**、而且确实派发失败过。
///
/// 租约必须真实存在且过期，不能只把工单标成 `leased` 就算数——后者是生产不可能出现的
/// 状态，会让「租约到期比较」这条分支完全测不到（独立审核用反向比较实测过：不补租约时
/// 这条用例照样绿）。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn an_unfinished_patrol_that_lost_its_lease_after_failures_is_still_blocked() {
    let database = proof_database("patrol_blocked_still_stuck").await;
    let stuck = seed_monitored_patrol_order(&database, "patrol-stuck", "leased", 3).await;

    let targets = list_targets(&database, None, None, 50)
        .await
        .expect("targets are listable");
    let summaries = read_target_observation_summaries(&database, &targets)
        .await
        .expect("observation summaries are readable");
    assert_eq!(
        summaries.get(&stuck).map(|summary| summary.patrol_state),
        Some(PatrolReadState::Blocked),
        "工单没结束、租约没了、又失败过，就是真的卡住了"
    );
}

async fn seed_target(
    database: &Database,
    target_kind: &str,
    lifecycle_state: &str,
    identity_key: &str,
) -> Uuid {
    let target_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_observation_target \
             (target_ref,platform,target_kind,identity_key,display_name,source,lifecycle_state) \
         VALUES ($1,'xhs',$2,$3,$3,'manual',$4)",
    )
    .bind(target_ref)
    .bind(target_kind)
    .bind(identity_key)
    .bind(lifecycle_state)
    .execute(database.pool())
    .await
    .expect("target fixture is seeded");
    let relation_schema_ready: bool =
        sqlx::query_scalar("SELECT to_regclass('observation_domain_target') IS NOT NULL")
            .fetch_one(database.pool())
            .await
            .expect("Domain relation readiness is readable");
    if relation_schema_ready {
        sqlx::query(
            "INSERT INTO observation_domain_target(domain_ref,target_ref,role) \
             VALUES ('00000000-0000-4000-8000-000000000001',$1,'primary')",
        )
        .bind(target_ref)
        .execute(database.pool())
        .await
        .expect("target is explicitly assigned to the ADHD Domain");
    }
    target_ref
}

async fn seed_accepted_daily_notes(database: &Database, installation: &Installed, count: i32) {
    let task_id = Uuid::new_v4();
    let attempt_id = Uuid::new_v4();
    let package_ref = Uuid::new_v4();
    let producer_instance_id =
        Uuid::parse_str(&installation.install_key).expect("proof install key is a producer UUID");
    sqlx::query(
        "INSERT INTO linggan_runtime_task \
             (task_id,task_spec_hash,task_spec,source,platform,page_type) \
         VALUES ($1,repeat('a',64),'{}'::jsonb,'manual','xhs','capacity_proof')",
    )
    .bind(task_id)
    .execute(database.pool())
    .await
    .expect("daily usage task is seeded");
    sqlx::query(
        "INSERT INTO linggan_runtime_attempt (attempt_id,task_id,producer_instance_id) \
         VALUES ($1,$2,$3)",
    )
    .bind(attempt_id)
    .bind(task_id)
    .bind(producer_instance_id)
    .execute(database.pool())
    .await
    .expect("daily usage attempt is seeded");
    sqlx::query(
        "INSERT INTO linggan_runtime_capture_package \
             (package_ref,attempt_id,task_id,producer_instance_id,package_kind,platform, \
              package_hash,observed_at,captured_at,coverage,payload) \
         VALUES ($1,$2,$3,$4,'content_detail','xhs',repeat('b',64), \
                 '2026-09-04T00:00:00Z','2026-09-04T00:00:01Z','{}'::jsonb, \
                 jsonb_build_object('packageKind','content_detail','records', \
                     (SELECT jsonb_agg(jsonb_build_object('sourceObject',jsonb_build_object( \
                         'type','content','externalId','capacity-' || ordinal))) \
                      FROM generate_series(0,$5-1) AS ordinal)))",
    )
    .bind(package_ref)
    .bind(attempt_id)
    .bind(task_id)
    .bind(producer_instance_id)
    .bind(count)
    .execute(database.pool())
    .await
    .expect("daily usage package is seeded");
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition \
           (package_ref,record_ordinal,disposition,reason) \
         SELECT $1,ordinal,'accepted_for_library_content','capacity proof' \
         FROM generate_series(0,$2-1) AS ordinal",
    )
    .bind(package_ref)
    .bind(count)
    .execute(database.pool())
    .await
    .expect("accepted note dispositions are seeded");
}

fn fixed_rule(ranking_key: Option<&str>) -> MonitorRuleDraft {
    MonitorRuleDraft {
        mode: MonitorRuleMode::Fixed,
        automatic_enabled: true,
        creator_follow_details: false,
        run_on_weekdays: true,
        run_on_weekends: true,
        all_day: true,
        window_start_minute: None,
        window_end_minute: None,
        fixed_interval_seconds: Some(43_200),
        fallback_interval_seconds: 43_200,
        surface_key: "keyword_search".to_owned(),
        ranking_key: ranking_key.map(str::to_owned),
        scroll_rounds: None,
        top_by_likes: None,
        published_within_days: None,
        task_contract_version: "linggan.producer.task-spec.v2".to_owned(),
    }
}

fn creator_fixed_rule() -> MonitorRuleDraft {
    let mut draft = fixed_rule(None);
    draft.surface_key = "creator_patrol".to_owned();
    draft
}

fn comparable_round(
    observation_round_ref: Uuid,
    rule_revision_ref: Uuid,
    account_ref: Uuid,
    publication_epoch_seconds: i64,
) -> ComparableObservationRound {
    ComparableObservationRound {
        observation_round_ref,
        rule_revision_ref,
        publication_epoch_seconds,
        exact_publication_time: true,
        accepted_receipt: true,
        coverage_qualified: true,
        surface_key: "creator_profile".to_owned(),
        ranking_key: Some("default".to_owned()),
        task_contract_version: "linggan.producer.task-spec.v2".to_owned(),
        account_ref,
    }
}

#[path = "../../../apps/api/src/local_web/full_schema_fixture.rs"]
mod dispatch_schema;

async fn dispatch_database(schema: &str) -> Database {
    let url = std::env::var("COLLECTION_CONTROL_PROOF_DATABASE_URL")
        .or_else(|_| std::env::var("COLLECTION_DISPATCH_PROOF_DATABASE_URL"))
        .expect("an isolated proof database URL is supplied");
    isolated_proof_schema(&url, schema, dispatch_schema::FULL_MIGRATIONS)
        .await
        .expect("apply the current schema including dispatch and slider observation")
}

async fn proof_database(schema: &str) -> Database {
    let url = std::env::var("COLLECTION_CONTROL_PROOF_DATABASE_URL")
        .or_else(|_| std::env::var("COLLECTION_DISPATCH_PROOF_DATABASE_URL"))
        .expect("an isolated proof database URL is supplied");
    isolated_proof_schema(&url, schema, MIGRATIONS)
        .await
        .expect("complete migrations through 0036 apply")
}

async fn proof_database_before_account_observation_bootstrap(schema: &str) -> Database {
    let url = std::env::var("COLLECTION_CONTROL_PROOF_DATABASE_URL")
        .or_else(|_| std::env::var("COLLECTION_DISPATCH_PROOF_DATABASE_URL"))
        .expect("an isolated proof database URL is supplied");
    let (migrations, _) = MIGRATIONS
        .split_once(include_str!(
            "../../../database/migrations/0065_account_observation_bootstrap.sql"
        ))
        .expect("0065 is the final migration in this proof ledger");
    isolated_proof_schema(&url, schema, migrations)
        .await
        .expect("migrations through 0064 apply")
}

async fn proof_database_before_rule_schedule(schema: &str) -> Database {
    let url = std::env::var("COLLECTION_CONTROL_PROOF_DATABASE_URL")
        .or_else(|_| std::env::var("COLLECTION_DISPATCH_PROOF_DATABASE_URL"))
        .expect("an isolated proof database URL is supplied");
    let migrations_before_0078 = MIGRATIONS
        .split_once(RULE_SCHEDULE_MIGRATION)
        .map(|(prefix, _)| prefix)
        .expect("the complete proof migrations include 0078");
    isolated_proof_schema(&url, schema, migrations_before_0078)
        .await
        .expect("complete migrations before 0078 apply")
}

async fn proof_database_before_keyword_lifecycle(schema: &str) -> Database {
    let url = std::env::var("COLLECTION_CONTROL_PROOF_DATABASE_URL")
        .or_else(|_| std::env::var("COLLECTION_DISPATCH_PROOF_DATABASE_URL"))
        .expect("an isolated proof database URL is supplied");
    let migrations_before_0042 = MIGRATIONS
        .split_once(KEYWORD_LIFECYCLE_MIGRATION)
        .map(|(prefix, _)| prefix)
        .expect("the complete proof migrations include 0042");
    isolated_proof_schema(&url, schema, migrations_before_0042)
        .await
        .expect("complete migrations before 0042 apply")
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL proof database"]
async fn xhs_slider_cooldown_is_scoped_and_idempotent() {
    let db = dispatch_database("xhs_slider_cooldown").await;
    let first = ready_installation_without_account(&db, "slider-first").await;
    make_account_usable(&db, &first, "slider-account").await;
    let credential = first.credential.as_deref().unwrap();
    let report = |id| linggan_evidence::report_xhs_slider(&db, &first.install_key, credential, id);
    assert!(matches!(
        linggan_evidence::report_xhs_slider(&db, &first.install_key, "invalid", Uuid::new_v4())
            .await,
        Err(linggan_evidence::DetailPageRiskSignalError::InvalidCredential)
    ));
    let id = Uuid::new_v4();
    assert!(!report(id).await.unwrap().cooldown_active);
    assert_eq!(report(id).await.unwrap().consecutive_count, 1);
    assert_capacity_reason(&db, "available").await;
    sqlx::query("UPDATE collection_installation_risk_signal SET observed_at=scope_001_now()-interval '31 minutes'")
        .execute(db.pool()).await.unwrap();
    assert_eq!(report(Uuid::new_v4()).await.unwrap().consecutive_count, 1);
    let second = Uuid::new_v4();
    let opened = report(second).await.unwrap();
    assert!(opened.cooldown_active);
    assert_eq!(opened.consecutive_count, 2);
    assert_capacity_reason(&db, "installation_risk_cooldown").await;
    sqlx::query(r#"UPDATE plugin_installation SET capabilities=capabilities || '["douyin.detail.v1"]'::jsonb WHERE installation_ref=$1"#)
        .bind(first.installation_ref).execute(db.pool()).await.unwrap();
    let douyin = read_capacity(&db, "douyin", "creator", "deep_archive")
        .await
        .unwrap();
    assert_eq!(douyin.reason_code(), "available");
    let deadline = || {
        sqlx::query_scalar::<_, String>("SELECT until_at::text FROM collection_installation_risk_cooldown WHERE platform='xhs' AND until_at-opened_at BETWEEN interval '12 hours' AND interval '12 hours 1 second'").fetch_one(db.pool())
    };
    let until = deadline().await.unwrap();
    report(second).await.unwrap();
    assert_eq!(until, deadline().await.unwrap());
    let other = ready_installation_without_account(&db, "slider-other").await;
    make_account_usable(&db, &other, "another-account").await;
    assert_eq!(
        linggan_evidence::report_xhs_slider(
            &db,
            &other.install_key,
            other.credential.as_deref().unwrap(),
            Uuid::new_v4()
        )
        .await
        .unwrap()
        .consecutive_count,
        1
    );
    assert_capacity_reason(&db, "available").await;
    set_station_accepting(&db, other.station_ref, false, "person")
        .await
        .unwrap();
    sqlx::query("UPDATE collection_installation_risk_cooldown SET opened_at=scope_001_now()-interval '13 hours',until_at=scope_001_now()-interval '1 hour'")
        .execute(db.pool()).await.unwrap();
    assert_capacity_reason(&db, "available").await;
}
