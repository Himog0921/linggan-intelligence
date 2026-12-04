use super::super::{
    MediaAcquisitionClaimWire, MediaDownloadFailureWire, append_media_upload_chunk,
    claim_media_acquisition_route, finalize_media_upload, record_media_download_failure_route,
    start_media_upload,
};
use super::{LocalWebState, authenticate, authenticated_body, fail, unavailable};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{patch, post},
};
use linggan_evidence::BrowserMediaOwner;
use linggan_storage_postgres::Database;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/media-acquisitions/claim", post(claim))
        .route("/media-observations/{observation_ref}/uploads", post(start))
        .route(
            "/media-observations/{observation_ref}/download-failures",
            post(download_failure),
        )
        .route("/media-uploads/{session_ref}/chunks", patch(chunk))
        .route("/media-uploads/{session_ref}/finalize", post(finalize))
}

pub(super) async fn has_pending(
    database: &Database,
    installation_ref: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_media_acquisition_work
         WHERE (state IN ('pending','retry_wait') AND next_attempt_at<=scope_001_now())
            OR (state='leased' AND (claimed_by_installation_ref=$1 OR lease_expires_at<=scope_001_now())))",
    ).bind(installation_ref).fetch_one(database.pool()).await
}

async fn claim(State(state): State<LocalWebState>, headers: HeaderMap) -> Response {
    let (identity, station) = match authenticate(&state, &headers).await {
        Ok(identity) => identity,
        Err(response) => return response,
    };
    if !station.station_accepting {
        return fail(StatusCode::FORBIDDEN, "browser_station_paused");
    }
    claim_media_acquisition_route(
        State(state),
        Json(MediaAcquisitionClaimWire {
            install_key: identity.key,
            installation_credential: identity.credential,
        }),
    )
    .await
}

fn invalid_authority() -> Response {
    fail(StatusCode::FORBIDDEN, "browser_media_claim_required")
}

async fn owner(state: &LocalWebState, headers: &HeaderMap) -> Result<BrowserMediaOwner, Response> {
    let (_, station) = authenticate(state, headers).await?;
    let work_ref = headers
        .get("x-linggan-media-work")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .ok_or_else(invalid_authority)?;
    let claim_generation = headers
        .get("x-linggan-media-generation")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|generation| *generation > 0)
        .ok_or_else(invalid_authority)?;
    Ok(BrowserMediaOwner {
        installation_ref: station.installation_ref,
        work_ref,
        claim_generation,
    })
}

async fn live_work(
    database: &Database,
    owner: BrowserMediaOwner,
    observation_ref: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_media_acquisition_work
          WHERE work_ref=$1 AND claimed_by_installation_ref=$2 AND claim_generation=$3
            AND observation_ref=$4 AND state='leased' AND lease_expires_at>scope_001_now())",
    )
    .bind(owner.work_ref)
    .bind(owner.installation_ref)
    .bind(owner.claim_generation)
    .bind(observation_ref)
    .fetch_one(database.pool())
    .await
}

async fn start(
    State(state): State<LocalWebState>,
    Path(observation_ref): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    let owner = match owner(&state, &headers).await {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let live = match live_work(database, owner, observation_ref).await {
        Ok(value) => value,
        Err(_) => return unavailable(),
    };
    if !live {
        let Some((sha, mime, size)) = super::super::media_upload_headers(&headers) else {
            return invalid_authority();
        };
        let materialized: Result<bool, _> = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM linggan_media_upload_session
              WHERE media_observation_ref=$1 AND browser_installation_ref=$2 AND browser_work_ref=$3
                AND browser_claim_generation=$4 AND expected_sha256=$5 AND mime_type=$6
                AND expected_byte_size=$7 AND state='materialized')",
        )
        .bind(observation_ref)
        .bind(owner.installation_ref)
        .bind(owner.work_ref)
        .bind(owner.claim_generation)
        .bind(sha)
        .bind(mime)
        .bind(size)
        .fetch_one(database.pool())
        .await;
        match materialized {
            Ok(true) => {}
            Ok(false) => return invalid_authority(),
            Err(_) => return unavailable(),
        }
    }
    start_media_upload(state, &observation_ref.to_string(), &headers, Some(owner)).await
}

async fn authorized_session(
    state: &LocalWebState,
    headers: &HeaderMap,
    session_ref: Uuid,
) -> Result<BrowserMediaOwner, Response> {
    let owner = owner(state, headers).await?;
    let database = state.database.database().ok_or_else(unavailable)?;
    let session: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT media_observation_ref,state FROM linggan_media_upload_session
         WHERE session_ref=$1 AND browser_work_ref=$2 AND browser_installation_ref=$3 AND browser_claim_generation=$4",
    ).bind(session_ref).bind(owner.work_ref).bind(owner.installation_ref).bind(owner.claim_generation)
        .fetch_optional(database.pool()).await.map_err(|_| unavailable())?;
    let Some((observation_ref, status)) = session else {
        return Err(invalid_authority());
    };
    if status == "materialized"
        || live_work(database, owner, observation_ref)
            .await
            .map_err(|_| unavailable())?
    {
        Ok(owner)
    } else {
        Err(invalid_authority())
    }
}

async fn chunk(
    State(state): State<LocalWebState>,
    Path(session_ref): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match authorized_session(&state, &headers, session_ref).await {
        Ok(owner) => {
            append_media_upload_chunk(state, &session_ref.to_string(), headers, body, Some(owner))
                .await
        }
        Err(response) => response,
    }
}

async fn finalize(
    State(state): State<LocalWebState>,
    Path(session_ref): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    match authorized_session(&state, &headers, session_ref).await {
        Ok(owner) => finalize_media_upload(state, &session_ref.to_string(), Some(owner)).await,
        Err(response) => response,
    }
}

async fn download_failure(
    State(state): State<LocalWebState>,
    Path(observation_ref): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let owner = match owner(&state, &headers).await {
        Ok(owner) => owner,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    match live_work(database, owner, observation_ref).await {
        Ok(true) => {}
        Ok(false) => return invalid_authority(),
        Err(_) => return unavailable(),
    }
    let body = match authenticated_body(&state, &headers, body).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Ok(input) = serde_json::from_slice::<MediaDownloadFailureWire>(&body) else {
        return fail(
            StatusCode::UNPROCESSABLE_ENTITY,
            "media_download_failure_invalid",
        );
    };
    let input = MediaDownloadFailureWire {
        work_ref: Some(owner.work_ref),
        claim_generation: Some(owner.claim_generation),
        ..input
    };
    record_media_download_failure_route(
        State(state),
        Path(observation_ref.to_string()),
        Json(input),
    )
    .await
}
