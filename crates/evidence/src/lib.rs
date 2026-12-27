//! Immutable source evidence. SCOPE-001 authorizes only synthetic Package/Record ingress after
//! the semantic code gate; real producer evidence remains out of scope.

mod acquisition_chain;
mod archive_completeness;
mod archive_ledger;
mod collection_control;
pub use collection_control::hmac_sha256_hex;
pub mod collection_run;
pub mod incremental_comments;
mod collection_run_dispatch;
pub use collection_run_dispatch::probe as probe_collection_run_control;
pub mod collection_run_material_read;
pub mod collection_run_progress;
mod collection_target;
pub use collection_target::register_discovered_creator;
mod collection_task_action_read;
mod collection_task_read;
mod content_reobservation;
pub mod creator_discovery;
mod creator_lifecycle;
mod directory_boundary;
mod dispatch;
mod execution_input_eligibility;
pub use runtime_readiness::{collection_governance_enabled, collection_upgrade_phase};
pub mod dossier_input;
mod execution_station;
mod ingress;
mod keyword_archive_detail;
mod local_discovery;
mod local_producer;
mod material_admission;
mod material_hashtag;
pub use material_admission::{
    OpsPublicationProjectionReplay, ReplyRequalification, TargetMaterialReprojection,
    replay_exact_ops_publication_projections, reproject_accepted_target_materials,
    requalify_reply_contract_records,
};
pub mod cloud_ocr_adoption;
mod material_asset_read;
mod material_contract_validation;
mod material_creation_comments;
mod material_cursor;
mod material_detail_read;
mod material_disposition;
mod material_evidence_fragment;
mod material_media;
mod material_media_read;
mod material_processing;
mod material_processing_validation;
mod material_projection;
mod material_projection_types;
mod material_query_sql;
pub mod material_reading;
mod material_social_read;
mod material_storage_key;
mod media_acquisition;
mod monitor_rule_read;
pub mod ocr_adoption;
pub mod ocr_adoption_persistence;
pub mod ocr_source;
pub mod research_dossier;
pub use keyword_archive_detail::{
    KeywordDetailAdvance, KeywordDetailTickSummary, advance_keyword_archive_detail,
    advance_keyword_archive_detail_for_domain, keyword_targets_pending_detail,
    run_keyword_archive_details, run_keyword_archive_details_scoped,
};

pub use queue_position::{TargetQueuePosition, read_target_queue_positions};

pub use monitor_rule_read::{
    MonitorRuleRetireError, MonitorRuleSummary, read_target_monitor_rules, retire_monitor_rule,
};

pub mod observation_domain;
mod observation_record;
mod observation_summary;
mod patrol_scheduler;
mod producer_runtime;
mod qualified_detail;
mod queue_position;
mod receipt;
mod runtime_capacity;
mod runtime_event;
mod runtime_readiness;
pub mod selected_collection_run;
mod scheduler_tick;
mod selector_health;
mod station_read;
mod step_report;
mod target_catalog;
mod target_enrichment;
pub mod target_inspection;
mod target_inspector;
mod work_order;
mod work_order_lease;
mod work_resource_current;
mod work_resource_read;

pub use acquisition_chain::{
    AcquisitionChainError, AuthorizationGrant, DETAIL_WINDOW_COMMENT_LIMIT,
    DETAIL_WINDOW_REPLY_EXPAND_LIMIT, MaterialDeepeningTarget, OpsPublicationExactTarget,
    ProgressiveArchiveTickSummary, RequestLeaseError, RequestLeaseOutcome, RequestOutcome,
    acquisition_chain_schema_is_ready, grant_authorization, read_capacity, request_admit_and_lease,
    request_admit_material_targets_and_lease, request_and_admit,
    request_and_admit_exact_ops_publication_in_transaction, request_and_admit_for_domain,
    request_and_admit_keyword_search_for_domain_in_transaction, request_and_admit_material_targets,
    request_and_admit_material_targets_for_domain,
    request_and_admit_material_targets_for_domain_in_transaction,
    request_and_admit_material_targets_under_authorization, request_creator_directory_gaps,
    request_creator_directory_gaps_for_domain, request_progressive_archive,
    request_progressive_archive_and_lease, request_progressive_archive_for_domain,
    run_progressive_archives, run_progressive_archives_scoped,
};
pub use archive_completeness::{
    ArchiveCompleteness, ArchiveDirectoryBaseline, BlockedMaterial, read_archive_completeness,
    read_blocked_materials, retire_materials,
};
pub use collection_control::{
    AccountEligibilityObservation, AccountEligibilityReceipt, AccountEligibilityState,
    CONTROL_FRESHNESS_MINUTES, CapacitySelection, CollectionControlError,
    ComparableObservationRound, DEFAULT_MONITOR_INTERVAL_SECONDS, DynamicCadence,
    ExplicitAccountEligibilitySignal, InstallationCredentialSecret, IssuedInstallationCredential,
    MAXIMUM_MONITOR_INTERVAL_SECONDS, MINIMUM_MONITOR_INTERVAL_SECONDS, MINIMUM_PLUGIN_VERSION,
    MonitorCommandActor, MonitorCommandKind, MonitorCommandOutcomeKind, MonitorRuleCommand,
    MonitorRuleCommandError, MonitorRuleCommandReceipt, MonitorRuleDraft, MonitorRuleMode,
    StationDispatchCheck,
    activate_installation_credential, apply_manual_observe_command, apply_monitor_rule_command,
    apply_monitor_rule_command_with_first_run,
    bind_observation_account, collection_control_schema_is_ready, dynamic_cadence,
    keyword_baselines_qualified, read_station_dispatch_checks, report_account_eligibility,
    report_claimed_task_account_eligibility, rotate_installation_credential, set_station_accepting,
    toggle_target_patrol, version_at_least,
};
pub use collection_target::{
    CollectionTargetError, ObservationTarget, ObservationTargetAvatar, StoreOutcome, TargetCounts,
    TargetDeletionOutcome, TargetDeletionPreview, TargetDomainAssignmentOutcome,
    assign_target_domain, assign_target_domain_with_role, collection_target_schema_is_ready,
    count_targets, delete_observation_target, list_targets, list_targets_in_state, read_target,
    read_target_avatars, read_target_deletion_preview, remove_target_domain,
    read_target_relations, set_target_domain_role, store_pending_target, transition_target,
};
pub use collection_task_action_read::{
    ManualObservationReceipt, read_manual_observation_primary_domains,
    read_manual_observation_receipt,
};
pub use collection_task_read::{
    CollectionTaskExecution, CollectionTaskTimeline, DeliveryConclusion,
    DetailDeliveryReconciliation, read_collection_task_timeline,
    read_detail_delivery_reconciliation,
};
pub use content_reobservation::{
    ContentReobservation, ContentReobservationEligibility, ContentReobservationError,
    ContentReobservationStatus, ReobservationMediaPolicy, ReobservationTask, content_reobservation,
    content_reobservation_in_domain, read_content_reobservation,
    read_content_reobservation_eligibility, read_content_reobservation_eligibility_in_domain,
};
pub use creator_lifecycle::{
    CreatorLifecycleAssociation, CreatorLifecycleExclusions, CreatorLifecycleMetric,
    CreatorLifecyclePoint, CreatorLifecycleProjection, CreatorLifecycleQuery,
    CreatorLifecycleQueryError, CreatorLifecycleReadError, CreatorLifecycleReceipt,
    CreatorLifecycleStatus, CreatorLifecycleSummary, CreatorLifecycleWindow,
    read_creator_lifecycle,
};
pub use dispatch::{
    DISPATCH_FAILURE_RETRY_AFTER_SECONDS, DetailPageRiskSignalError, DetailPageRiskSignalReceipt,
    DetailPageSessionGrant, DetailPageSessionGrantError, DetailPageSessionNavigationError,
    DetailPageSessionProgress, DispatchDecision, DispatchError, DispatchFailureCode,
    DispatchFailureError, DispatchFailureOutcome, PreparedLaneDelivery, decide_dispatch,
    decide_dispatch_after_receipt, dispatch_schema_is_ready, grant_detail_page_session,
    grant_detail_page_session_with_lane_deliveries, record_detail_page_session_navigation,
    record_detail_page_session_progress, record_dispatch_answer, report_detail_page_risk_signal, report_xhs_slider,
    requeue_failed_dispatch,
};
pub use execution_input_eligibility::{MaterialExecutionKind, MaterialExecutionState, rejected_locator_predicate};
pub use execution_station::{
    BrowserPairingError, CheckInOutcome, InstallationCheckIn, InstallationClaimOutcome,
    PublicBrowserStation, StationError, authenticate_public_browser, issue_browser_pairing_code,
    pair_public_browser, touch_public_browser,
    check_in_installation, claim_installation, close_claim_window, open_claim_window,
    register_station, rename_station, retire_station, station_schema_is_ready,
};
pub use ingress::{
    IngressError, IngressFault, IngressOptions, PreRoutingCode, ingest_capture_package,
    ingest_capture_package_with,
};
pub use local_discovery::{
    DiscoveryIngressError, DiscoveryIngressOutcome, DiscoveryLibraryCard,
    DiscoveryLibraryProjection, ingest_discovery_package, local_discovery_schema_is_ready,
    read_discovery_library,
};
pub use local_producer::{
    LocalAttemptOutcome, LocalProducerError, LocalSubmissionOutcome, LocalTaskOutcome,
    create_manual_task, local_producer_schema_is_ready, start_local_attempt, submit_local_package,
};
pub use material_asset_read::{
    LocalMaterialAsset, read_local_derivative, read_local_derivatives, read_local_materialization,
};
pub use material_creation_comments::{read_creation_comments_at_in, read_creation_comments_in};
pub use material_disposition::{
    MaterialMediaDisposition, record_blob_disposition, record_derivative_disposition,
    record_materialization_disposition, record_slot_disposition,
};
pub use material_processing::{
    ClaimGateReadiness, MediaProcessingClaim, MediaProcessingClaimOutcome, ProcessorRequeueSummary,
    REGISTERED_PROCESSOR_KINDS, REQUEUEABLE_TERMINAL_FAILURES, TerminalFailureRequeueSummary,
    check_requeue_versions, claim_media_processing_jobs, claim_media_processing_work,
    complete_media_processing_derivative, complete_media_processing_text,
    complete_media_processing_without_output, ensure_media_processing_work,
    fail_media_processing_work, processor_version_for_kind, read_claim_gate_readiness,
    record_media_derivative_completion, requeue_outdated_processor_jobs,
    requeue_terminal_failure_jobs,
};
pub use material_social_read::{
    creation_comment_directory_in, read_authorized_research_comments, read_creation_comment_at_in,
    read_creation_comment_in, read_dossier_comments,
};
pub use media_acquisition::{
    OPS_COLLECTED_PREVIEW_SQL,
    MediaAcquisitionDecision, MediaAcquisitionError, MediaAcquisitionFailureOutcome,
    claim_media_acquisition, ensure_discovery_cover_media_work, ensure_discovery_cover_media_work_scoped, media_acquisition_schema_is_ready,
    record_media_acquisition_failure,
};
pub use observation_record::{
    CreatorObservationRecord, ObservationTransition, read_creator_observation_record,
};
pub use observation_summary::{
    PatrolReadState, TargetObservationSummary, read_patrol_summaries_for_refs,
    read_target_observation_summaries,
};
pub use patrol_scheduler::{
    PatrolStepError, PatrolTickSummary, SchedulerHeartbeat, patrol_schema_is_ready,
    read_dynamic_cadence_for_rule, read_scheduler_heartbeat, record_scheduler_started,
    run_due_patrol_step, run_due_patrol_step_scoped, run_due_patrols, set_group_for_many, set_monitoring_for_many,
    set_target_monitoring, target_monitoring_enabled,
};
pub use producer_runtime::{
    MediaBlobAdmission, MediaUploadFinalizeClaim, MediaUploadSession, ProducerRuntimeError,
    RuntimeAttemptOutcome, RuntimeSubmissionOutcome, RuntimeTaskOutcome, admit_media_blob,
    BrowserMediaOwner, begin_media_upload, begin_media_upload_with_owner, claim_media_upload_finalize, claim_media_upload_finalize_with_owner, complete_media_upload, complete_media_upload_with_owner, create_producer_task,
    producer_runtime_has_packages, producer_runtime_schema_is_ready, read_media_upload_session,
    read_runtime_library, record_media_download_failure, record_media_upload_chunk, record_media_upload_chunk_with_owner,
    release_media_upload_finalize, start_producer_attempt, submit_producer_package,
};
pub use qualified_detail::missing_qualified_detail_refs_in;
pub use receipt::{IngressOutcome, RejectionCode};
pub use runtime_capacity::{
    ACCOUNT_CHECK_NOT_CONNECTED, ActiveRiskPause, DispatchLaneBacklog, LaneVerdict, LiveLease,
    MonitorRuleSchedule, PatrolOutlook, PlatformDispatchCapacity, RuntimeCapacityOverview,
    read_runtime_capacity,
};
pub use runtime_event::{
    EVENT_FIELD_WHITELIST, EVENT_READINESS, EVENT_STARTUP, EVENT_TICK, EVENT_TICK_STEP,
    RuntimeEvent, SERVICE_AI_WORKER, SERVICE_MEDIA_WORKER, SERVICE_WORKER, runtime_revision,
};
pub use runtime_readiness::{
    COLLECTION_RUNTIME_REQUIREMENTS, READINESS_RETRY_START, ReadinessState, RuntimeReadiness,
    RuntimeRequirements, connect_runtime_readiness, next_readiness_retry, probe_runtime_readiness,
};
pub use scheduler_tick::{
    STEP_KEYWORD_DETAILS, STEP_MEDIA_ACQUISITION, STEP_PATROL, STEP_PROGRESSIVE_DOSSIERS,
    TICK_STEP_KEYS, TickLedger, record_readiness, tick_outcome,
};
pub use selector_health::{
    SELECTOR_HEALTH_MAX_BYTES, SELECTOR_HEALTH_MAX_CATEGORIES, SELECTOR_HEALTH_PAGE_TYPES,
    SELECTOR_HEALTH_PLATFORMS, SELECTOR_HEALTH_SNAPSHOT_FIELDS, SelectorHealthRejection,
    accepted_selector_health, normalize_selector_health,
};
pub use station_read::{
    CapabilityState, StationCapability, StationOverview, StationSelectorHealth,
    UnclaimedInstallation, read_station_capabilities, read_station_capabilities_batch,
    read_station_overview, station_daily_note_usage,
};
pub use step_report::{StepFailure, StepOutcome, StepReport};
pub use target_catalog::{
    CatalogDetailState, CatalogSource, CatalogWork, CreatorDirectoryProjection,
    KeywordCatalogCounts, KeywordHitProjection, read_creator_directory,
    read_keyword_catalog_counts, read_keyword_hits,
};
pub use target_enrichment::{
    TargetEnrichmentError, TargetSyncOutcome, sync_target_from_author_profile,
};
pub use target_inspector::{
    TargetInspectorAction, TargetInspectorArchive, TargetInspectorArchiveState,
    TargetInspectorCount, TargetInspectorCoverage, TargetInspectorDirectoryState,
    TargetInspectorExecution, TargetInspectorExecutionState, TargetInspectorPatrol,
    TargetInspectorPatrolState, TargetInspectorProjection, TargetInspectorReadError,
    read_target_inspector,
};
pub use work_order_lease::{
    DETAIL_STEP_DEFERRED_REASON, IssuedLease, LeaseError, expire_lapsed_leases,
    issue_work_order_lease, lease_schema_is_ready, reconcile_collection_work_orders,
    recover_released_orphaned_work_orders,
    release_work_order_lease,
};
pub use work_resource_read::{
    WorkOverviewPage, WorkResource, WorkResourceCollectionContext, WorkResourceDisplay,
    WorkResourceEngagement, WorkResourceIdentity, WorkResourceLaneSummary, WorkResourcePage,
    WorkResourcePreview, WorkResourceReadError, WorkResourceSummary, read_work_resource,
    read_work_resource_in_transaction, read_work_resource_overviews,
    read_work_resource_overviews_in, read_work_resources, read_work_resources_list,
    validate_work_resource_query,
    work_display_title_ctes, work_page_display_title_ctes, work_resource_schema_is_ready,
};

pub mod collection_repair;
pub use work_resource_read::{
    FrozenWorkSource, frozen_work_fragment_manifest_in_transaction,
    read_frozen_work_text_in_transaction, read_frozen_work_texts_in_transaction,
};

pub use collection_run_material_read::scope_items_in as scope_run_material_items;
