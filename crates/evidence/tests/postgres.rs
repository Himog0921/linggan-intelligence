#[allow(dead_code)]
#[path = "support/material_fixture.rs"]
mod material_fixture;
#[allow(dead_code)]
#[path = "support/research_dossier_fixture.rs"]
mod research_dossier_fixture;
#[allow(dead_code)]
#[path = "support/standard_dossier_fixture.rs"]
mod standard_dossier_fixture;
#[allow(dead_code)]
#[path = "support/domain_fixture.rs"]
mod domain_fixture;
#[allow(dead_code)]
#[path = "support/collection_station.rs"]
mod collection_station;
#[allow(dead_code)]
#[path = "support/creator_research_fixture.rs"]
mod creator_research_fixture;

#[path = "collection_control_postgres.rs"]
mod collection_control_postgres;
#[path = "collection_control_runtime_postgres.rs"]
mod collection_control_runtime_postgres;
#[path = "collection_dispatch_sequence_postgres.rs"]
mod collection_dispatch_sequence_postgres;
#[path = "collection_single_run_postgres.rs"]
mod collection_single_run_postgres;
#[path = "collection_task_action_read_postgres.rs"]
mod collection_task_action_read_postgres;
#[path = "content_reobservation_postgres.rs"]
mod content_reobservation_postgres;
#[path = "corpus_performance_postgres.rs"]
mod corpus_performance_postgres;
#[path = "creator_discovery_postgres.rs"]
mod creator_discovery_postgres;
#[path = "creator_lifecycle_postgres.rs"]
mod creator_lifecycle_postgres;
#[path = "domain_unification_cleanup_postgres.rs"]
mod domain_unification_cleanup_postgres;
#[path = "domain_unification_postgres.rs"]
mod domain_unification_postgres;
#[path = "dossier_input_postgres.rs"]
mod dossier_input_postgres;
#[path = "historical_media_postgres.rs"]
mod historical_media_postgres;
#[path = "ingress_postgres.rs"]
mod ingress_postgres;
#[path = "keyword_archive_postgres.rs"]
mod keyword_archive_postgres;
#[path = "local_discovery_postgres.rs"]
mod local_discovery_postgres;
#[path = "local_producer_postgres.rs"]
mod local_producer_postgres;
#[path = "material_media_postgres.rs"]
mod material_media_postgres;
#[path = "material_projection_postgres.rs"]
mod material_projection_postgres;
#[path = "material_reading_postgres.rs"]
mod material_reading_postgres;
#[path = "material_social_postgres.rs"]
mod material_social_postgres;
#[path = "media_processing_concurrency_postgres.rs"]
mod media_processing_concurrency_postgres;
#[path = "media_processor_requeue_postgres.rs"]
mod media_processor_requeue_postgres;
#[path = "monitor_rule_slots_postgres.rs"]
mod monitor_rule_slots_postgres;
#[path = "observation_record_postgres.rs"]
mod observation_record_postgres;
#[path = "observation_target_dossier_postgres.rs"]
mod observation_target_dossier_postgres;
#[path = "queue_position_postgres.rs"]
mod queue_position_postgres;
#[path = "reply_requalification_postgres.rs"]
mod reply_requalification_postgres;
#[path = "research_dossier_postgres.rs"]
mod research_dossier_postgres;
#[path = "runtime_readiness_postgres.rs"]
mod runtime_readiness_postgres;
#[path = "scheduler_tick_postgres.rs"]
mod scheduler_tick_postgres;
#[path = "session_timezone_postgres.rs"]
mod session_timezone_postgres;
#[path = "target_inspector_postgres.rs"]
mod target_inspector_postgres;
#[path = "topic_map_comment_budget_postgres.rs"]
mod topic_map_comment_budget_postgres;
