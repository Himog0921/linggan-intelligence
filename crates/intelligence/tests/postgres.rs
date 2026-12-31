#![recursion_limit = "256"]

#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
pub(crate) mod fixture;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/research_dossier_fixture.rs"]
mod research_dossier_fixture;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/standard_dossier_fixture.rs"]
mod standard_dossier_fixture;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/domain_fixture.rs"]
mod domain_fixture;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/collection_station.rs"]
mod collection_station;
#[allow(dead_code)]
#[path = "support/ai_writing_fixture.rs"]
mod setup;
#[allow(dead_code)]
#[path = "support/ai_writing_endpoint.rs"]
mod wire;
#[allow(dead_code)]
#[path = "support/ai_service_fixture.rs"]
mod ai_service_fixture;
#[allow(dead_code)]
#[path = "support/ai_service_endpoint.rs"]
mod ai_service_endpoint;
#[allow(dead_code)]
#[path = "support/ai_begin_proxy.rs"]
mod ai_begin_proxy;
#[allow(dead_code)]
#[path = "support/ai_commit_proxy.rs"]
mod ai_commit_proxy;
#[allow(dead_code)]
#[path = "support/comment_research_fixture.rs"]
mod comment_research_fixture;
#[allow(dead_code)]
#[path = "support/content_workbench_fixture.rs"]
mod content_workbench_fixture;
#[allow(dead_code)]
#[path = "support/legacy_workbench_fixture.rs"]
mod legacy_workbench_fixture;
#[allow(dead_code)]
#[path = "support/material_time_dataset.rs"]
mod material_time_dataset;
#[allow(dead_code)]
#[path = "support/ops_export_fixture.rs"]
mod ops_export_fixture;
#[allow(dead_code)]
#[path = "support/research_method_fixture.rs"]
mod research_method_fixture;
#[allow(dead_code)]
#[path = "support/saved_insights_supply.rs"]
mod saved_insights_supply;

#[path = "ai_executor_service_postgres.rs"]
mod ai_executor_service_postgres;
#[path = "ai_foundation_postgres.rs"]
mod ai_foundation_postgres;
#[path = "ai_pool_cancellation_postgres.rs"]
mod ai_pool_cancellation_postgres;
#[path = "ai_writing_executor_postgres.rs"]
mod ai_writing_executor_postgres;
#[path = "automation_readiness_postgres.rs"]
mod automation_readiness_postgres;
#[path = "comment_like_library_postgres.rs"]
mod comment_like_library_postgres;
#[path = "comment_study_catalog_postgres.rs"]
mod comment_study_catalog_postgres;
#[path = "comment_study_catalog_read_postgres.rs"]
mod comment_study_catalog_read_postgres;
#[path = "comment_study_inspection_postgres.rs"]
mod comment_study_inspection_postgres;
#[path = "comment_study_p1_closure_postgres.rs"]
mod comment_study_p1_closure_postgres;
#[path = "comment_study_read_performance_postgres.rs"]
mod comment_study_read_performance_postgres;
#[path = "comment_study_start_postgres.rs"]
mod comment_study_start_postgres;
#[path = "comment_study_work_catalog_postgres.rs"]
mod comment_study_work_catalog_postgres;
#[path = "comment_understanding_schema_postgres.rs"]
mod comment_understanding_schema_postgres;
#[path = "content_understanding_executor_postgres.rs"]
mod content_understanding_executor_postgres;
#[path = "content_workbench_ai_postgres.rs"]
mod content_workbench_ai_postgres;
#[path = "content_workbench_postgres.rs"]
mod content_workbench_postgres;
#[path = "content_workbench_recovery_postgres.rs"]
mod content_workbench_recovery_postgres;
#[path = "content_workbench_sources_postgres.rs"]
mod content_workbench_sources_postgres;
#[path = "creation_assets_postgres.rs"]
mod creation_assets_postgres;
#[path = "creator_discovery_input_postgres.rs"]
mod creator_discovery_input_postgres;
#[path = "creator_research_executor_postgres.rs"]
mod creator_research_executor_postgres;
#[path = "insights_comments_postgres.rs"]
mod insights_comments_postgres;
#[path = "insights_direct_research_append_postgres.rs"]
mod insights_direct_research_append_postgres;
#[path = "insights_projection_postgres.rs"]
mod insights_projection_postgres;
#[path = "insights_research_read_postgres.rs"]
mod insights_research_read_postgres;
#[path = "insights_research_schedule_postgres.rs"]
mod insights_research_schedule_postgres;
#[path = "insights_research_write_postgres.rs"]
mod insights_research_write_postgres;
#[path = "insights_supply_postgres.rs"]
mod insights_supply_postgres;
#[path = "insights_work_lane_postgres.rs"]
mod insights_work_lane_postgres;
#[path = "material_time_postgres.rs"]
mod material_time_postgres;
#[path = "ops_ledger_import_postgres.rs"]
mod ops_ledger_import_postgres;
#[path = "ops_ledger_read_postgres.rs"]
mod ops_ledger_read_postgres;
#[path = "ops_overview_postgres.rs"]
mod ops_overview_postgres;
#[path = "research_transport_postgres.rs"]
mod research_transport_postgres;
#[path = "target_inspection_postgres.rs"]
mod target_inspection_postgres;
#[path = "topic_map_postgres.rs"]
mod topic_map_postgres;
#[path = "topic_map_search_postgres.rs"]
mod topic_map_search_postgres;
#[path = "topic_research_executor_postgres.rs"]
mod topic_research_executor_postgres;
#[path = "topic_workspace_postgres.rs"]
mod topic_workspace_postgres;
#[path = "unified_research_real_notes.rs"]
mod unified_research_real_notes;
