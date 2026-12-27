//! Route groups with shared access rules. The public host guard wraps the final router.
use super::*;

pub(super) fn producer() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/discovery-packages", post(discovery_ingress))
        .route(
            "/api/local/producer/manual-tasks",
            post(create_manual_task_route),
        )
        .route(
            LOCAL_PRODUCER_TASK_CREATION_PATH,
            post(create_producer_task_route),
        )
        .route(
            "/api/local/producer/attempts",
            post(start_local_attempt_route),
        )
        .route(
            "/api/local/producer/submissions",
            post(submit_local_package_route),
        )
        .route(
            LOCAL_PRODUCER_ATTEMPT_START_PATH,
            post(start_producer_attempt_route),
        )
        .route(
            LOCAL_PRODUCER_SUBMISSION_PATH,
            post(submit_producer_package_route),
        )
        .route(
            "/api/local/producer/media-observations/{observation_ref}/uploads",
            post(start_media_upload_route),
        )
        .route(
            MEDIA_ACQUISITION_CLAIM_PATH,
            post(claim_media_acquisition_route),
        )
        .route(
            "/api/local/producer/media-observations/{observation_ref}/download-failures",
            post(record_media_download_failure_route),
        )
        .route(
            "/api/local/producer/media-uploads/{session_ref}/chunks",
            axum::routing::patch(append_media_upload_chunk_route),
        )
        .route(
            "/api/local/producer/media-uploads/{session_ref}/finalize",
            post(finalize_media_upload_route),
        )
}

/// COLLECTION-001 的写入面：观察目标、四段授权链、工位与租约。
///
/// 与主路由表分开，因为它们共享一条纪律——每一个都只写本机记录，没有一个会访问平台。
pub(super) fn collection_commands() -> Router<LocalWebState> {
    Router::new()
        .route(
            "/api/local/collection/targets",
            get(collection_targets_json).post(collection_target_intake),
        )
        .route(
            "/api/local/collection/authorizations",
            post(collection_grant_authorization),
        )
        .route(
            "/api/local/collection/archive-requests",
            post(collection_archive_request),
        )
        .route(
            "/api/local/collection/work-order-leases",
            post(collection_issue_lease),
        )
        .route(
            "/api/local/collection/material-deepening",
            post(collection_material_deepening),
        )
        .route("/api/local/stations", post(station_register))
        .route(
            "/api/local/stations/claim-window",
            post(station_claim_window),
        )
        .route(STATION_CHECK_IN_PATH, post(station_check_in))
        .route("/api/local/stations/claims", post(station_claim))
        .merge(collection_dispatch::routes())
}

pub(super) fn materials(state: &LocalWebState) -> Router<LocalWebState> {
    let batch = state
        .database
        .database()
        .cloned()
        .map(derivative_batch::Batch::start);
    Router::new()
        .merge(ocr_recognition::routes())
        .route(
            "/api/local/work-resources/{public_ref}/research-dossier",
            get(research_dossier::read).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/research-dossier/materials/{unit_ref}/review",
            post(research_dossier::review).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/research-dossier/readings/{reading_ref}",
            get(research_dossier::version).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/research-dossier/metadata",
            get(research_dossier::metadata).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/research-dossiers/read",
            post(research_dossier::batch).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/research-dossier/comments",
            get(research_dossier::comments).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/media/{materialization_ref}/{sha256}",
            get(local_media_routes::materialization),
        )
        .route(
            "/api/local/derivative/{derivative_ref}",
            get(local_media_routes::derivative).layer(axum::Extension(batch)),
        )
        .route(
            "/api/local/work-resources",
            get(evidence_library_json)
                .layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
                .layer(axum::middleware::from_fn(
                    comment_study::local_comment_study_guard,
                )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/comments",
            get(material_projection::research_comments_json).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/reobserve",
            post(material_projection::reobserve_json).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}/reobserve/{lease_ref}",
            get(material_projection::reobservation_status_json).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
        .route(
            "/api/local/work-resources/{public_ref}",
            get(material_projection::detail_json).layer(axum::middleware::from_fn(
                comment_study::local_comment_study_guard,
            )),
        )
}

pub(super) fn collection_views() -> Router<LocalWebState> {
    Router::new()
        .merge(collection_shell_api::routes())
        .merge(collection_task_diagnostics_api::routes())
        .merge(collection_command_api::routes())
        .merge(collection_targets_api::routes())
        .merge(collection_management_api::routes())
        .layer(axum::middleware::from_fn(
            comment_study::local_comment_study_guard,
        ))
}

pub(super) fn creation_admin(state: &LocalWebState) -> Router<LocalWebState> {
    Router::new()
        .merge(content_workbench_api::routes())
        .merge(content_workbench_sources_api::routes())
        .merge(content_workbench_ai_api::routes())
        .merge(creation_assets_api::routes())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            creation_members::admin_guard,
        ))
        .layer(axum::middleware::from_fn(
            comment_study::local_comment_study_guard,
        ))
}

pub(super) async fn local_entry() -> Redirect {
    Redirect::temporary("/login")
}

/// Each primary responsibility owns an entry route, and that route is the single place its
/// default surface is decided. The global header links here rather than to a sub-surface: a
/// header that names a sub-surface is a second copy of that decision, and the two drift the
/// first time the default moves.
pub(super) async fn corpus_entry() -> Redirect {
    Redirect::temporary("/corpus/evidence")
}

/// Daily collection work begins with the preserved observation-target workspace.
pub(super) async fn collection_entry() -> Redirect {
    Redirect::temporary("/collection/targets")
}
