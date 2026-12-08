use super::{LocalWebState, local_read_json_error};
use crate::local_web::ops_auth;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use linggan_intelligence::opportunity::v2_commands::{
    Command, CommandError, CorrectionReason, DisputeKind, Reply, execute_in,
};
use serde::Deserialize;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/opportunity/v2/picks/{pick}/claim", post(claim))
        .route(
            "/api/local/opportunity/v2/picks/{pick}/corrections",
            post(correct),
        )
        .route(
            "/api/local/opportunity/v2/corrections/{decision}/undo",
            post(undo),
        )
        .route(
            "/api/local/opportunity/v2/problems/{problem}/supply-disputes",
            post(dispute),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Identity {
    request_ref: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Correction {
    request_ref: Uuid,
    reason: CorrectionReason,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Dispute {
    request_ref: Uuid,
    work_ref: Uuid,
    kind: DisputeKind,
    note: Option<String>,
}

fn reject(status: StatusCode, code: &'static str) -> Response {
    local_read_json_error(status, code)
}

async fn execute(
    state: LocalWebState,
    headers: HeaderMap,
    request: Uuid,
    command: Command,
) -> Response {
    let member = match ops_auth::current_member(&state, &headers).await {
        Ok(m) => m,
        Err(response) if response.status() == StatusCode::UNAUTHORIZED => {
            return reject(StatusCode::UNAUTHORIZED, "not_authenticated");
        }
        Err(response) => return response,
    };
    let Some(db) = state.database.database() else {
        return unavailable();
    };
    let Ok(mut tx) = db.pool().begin().await else {
        return unavailable();
    };
    match ops_auth::lock_active_member(&mut tx, &member).await {
        Ok(true) => {}
        Ok(false) => return reject(StatusCode::UNAUTHORIZED, "not_authenticated"),
        Err(_) => return unavailable(),
    }
    let reply = match execute_in(
        &mut tx,
        member.member_ref,
        &member.display_name,
        request,
        &command,
    )
    .await
    {
        Ok(reply) => reply,
        Err(CommandError::Busy) => {
            return respond(Reply::busy(
                request,
                member.member_ref,
                &member.display_name,
            ));
        }
        Err(_) => return unavailable(),
    };
    if tx.commit().await.is_err() {
        return unavailable();
    }
    respond(reply)
}

fn respond(reply: Reply) -> Response {
    match StatusCode::from_u16(reply.status) {
        Ok(status) => (status, Json(reply.body)).into_response(),
        Err(_) => unavailable(),
    }
}

fn unavailable() -> Response {
    reject(
        StatusCode::SERVICE_UNAVAILABLE,
        "opportunity_command_unavailable",
    )
}

fn invalid() -> Response {
    reject(StatusCode::BAD_REQUEST, "query_invalid")
}

async fn claim(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    input: Result<Json<Identity>, JsonRejection>,
) -> Response {
    let (Ok(id), Ok(Json(input))) = (Uuid::parse_str(&id), input) else {
        return invalid();
    };
    execute(
        state,
        headers,
        input.request_ref,
        Command::Claim { pick: id },
    )
    .await
}

async fn correct(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    input: Result<Json<Correction>, JsonRejection>,
) -> Response {
    let (Ok(id), Ok(Json(input))) = (Uuid::parse_str(&id), input) else {
        return invalid();
    };
    execute(
        state,
        headers,
        input.request_ref,
        Command::Correct {
            pick: id,
            reason: input.reason,
            note: input.note,
        },
    )
    .await
}

async fn undo(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    input: Result<Json<Identity>, JsonRejection>,
) -> Response {
    let (Ok(id), Ok(Json(input))) = (Uuid::parse_str(&id), input) else {
        return invalid();
    };
    execute(
        state,
        headers,
        input.request_ref,
        Command::Undo { correction: id },
    )
    .await
}

async fn dispute(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    input: Result<Json<Dispute>, JsonRejection>,
) -> Response {
    let (Ok(id), Ok(Json(input))) = (Uuid::parse_str(&id), input) else {
        return invalid();
    };
    execute(
        state,
        headers,
        input.request_ref,
        Command::Dispute {
            problem: id,
            work: input.work_ref,
            kind: input.kind,
            note: input.note,
        },
    )
    .await
}
