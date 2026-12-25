//! OPS-NATIVE-HTTP-001: authenticated command boundary for Linggan-owned Operations facts.
//! Browser input never chooses an actor, role, or responsibility relation; those all come from
//! the current active session and the transaction's current rows.
use super::*;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use linggan_intelligence::ops_ledger::native::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/ops/native/accounts", axum::routing::post(create_account))
        .route("/api/local/ops/native/accounts/{account_ref}", axum::routing::post(update_account))
        .route("/api/local/ops/native/accounts/{account_ref}/device-code", axum::routing::post(update_device))
        .route("/api/local/ops/native/accounts/{account_ref}/operating-status", axum::routing::post(update_status))
        .route("/api/local/ops/native/accounts/{account_ref}/archive", axum::routing::post(archive_account))
        .route("/api/local/ops/native/accounts/{account_ref}/restore", axum::routing::post(restore_account))
        .route("/api/local/ops/native/publications", axum::routing::post(create_publication))
        .route("/api/local/ops/native/publications/batch", axum::routing::post(create_publications_batch))
        .route("/api/local/ops/native/publications/link-check", axum::routing::post(check_publication_links))
        .route(
            "/api/local/ops/native/accounts/{account_ref}/responsibility",
            axum::routing::post(transfer_account_responsibility),
        )
        .route(
            "/api/local/ops/native/publications/{publication_ref}/view-reports",
            axum::routing::post(record_view_report),
        )
        .route(
            "/api/local/ops/native/publications/{publication_ref}/cover-click-rate-reports",
            axum::routing::post(record_cover_click_rate_report),
        )
        .route(
            "/api/local/ops/native/publications/{publication_ref}/operator-changes",
            axum::routing::post(change_publication),
        )
        .route("/api/local/ops/native/view-reports/batch", axum::routing::post(record_view_reports_batch))
        .route(
            "/api/local/ops/native/publications/{publication_ref}/execution-locators",
            axum::routing::post(record_execution_locator),
        )
        .route("/api/local/ops/native/daily-reports", axum::routing::post(record_daily_report))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatePublicationsBatchBody {
    publications: Vec<CreatePublicationBody>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchPublicationReceipt {
    ordinal: usize,
    status: u16,
    receipt: CommandReceipt,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchPublicationsReceipt {
    items: Vec<BatchPublicationReceipt>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BatchViewReportItem {
    publication_ref: Uuid,
    #[serde(flatten)]
    report: RecordViewBody,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BatchViewReportsBody {
    reports: Vec<BatchViewReportItem>,
}

async fn create_account(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<CreateAccountBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_account(database, member, body).await)
}

async fn update_account(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<UpdateAccountBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_account_update(database, member, account_ref, body).await)
}

async fn archive_account(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<AccountLifecycleBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_account_lifecycle(database, member, account_ref, body, true).await)
}

async fn restore_account(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<AccountLifecycleBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_account_lifecycle(database, member, account_ref, body, false).await)
}

async fn create_publication(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<CreatePublicationBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_publication(database, member, body).await)
}

async fn check_publication_links(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(rows): Json<Vec<PublicationLinkInput>>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    if rows.is_empty() || rows.len() > 100 {
        return write_error(WriteError::Invalid("ops_native_batch_size_invalid"));
    }
    match read_publication_link_checks(database, &member, rows).await {
        Ok(codes) => {
            let mut response = Json(json!({ "codes": codes })).into_response();
            super::ops_auth::secure_headers(&mut response);
            response
        }
        Err(error) => write_error(error),
    }
}

/// Each row keeps its own command identity and transaction, so a malformed or unauthorized
/// row cannot roll back accepted siblings or make retrying the failed input duplicate them.
async fn create_publications_batch(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<CreatePublicationsBatchBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    if body.publications.is_empty() || body.publications.len() > 100 {
        return write_error(WriteError::Invalid("ops_native_batch_size_invalid"));
    }
    let mut items = Vec::with_capacity(body.publications.len());
    for (index, publication) in body.publications.into_iter().enumerate() {
        let request_ref = publication.request_id;
        let result = write_publication(database, member.clone(), publication).await;
        match batch_receipt(index + 1, request_ref, result) {
            Ok(item) => items.push(item),
            Err(error) => return write_error(error),
        }
    }
    let mut response = Json(BatchPublicationsReceipt { items }).into_response();
    super::ops_auth::secure_headers(&mut response);
    response
}

async fn transfer_account_responsibility(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<TransferAccountResponsibilityBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_account_responsibility(database, member, account_ref, body).await)
}

async fn record_view_report(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(publication_ref): Path<Uuid>,
    Json(body): Json<RecordViewBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_view_report(database, member, publication_ref, body).await)
}

async fn record_cover_click_rate_report(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(publication_ref): Path<Uuid>,
    Json(body): Json<RecordCoverClickRateBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_cover_click_rate_report(database, member, publication_ref, body).await)
}

async fn record_view_reports_batch(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<BatchViewReportsBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    if body.reports.is_empty() || body.reports.len() > 100 {
        return write_error(WriteError::Invalid("ops_native_batch_size_invalid"));
    }
    let mut items = Vec::with_capacity(body.reports.len());
    for (index, item) in body.reports.into_iter().enumerate() {
        let request_ref = item.report.request_id;
        let result = write_view_report(database, member.clone(), item.publication_ref, item.report).await;
        match batch_receipt(index + 1, request_ref, result) {
            Ok(item) => items.push(item),
            Err(error) => return write_error(error),
        }
    }
    let mut response = Json(BatchPublicationsReceipt { items }).into_response();
    super::ops_auth::secure_headers(&mut response);
    response
}

async fn record_execution_locator(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(publication_ref): Path<Uuid>,
    Json(body): Json<RecordExecutionLocatorBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_execution_locator(database, member, publication_ref, body).await)
}

async fn record_daily_report(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<RecordDailyBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_daily_report(database, member, body).await)
}

async fn update_device(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<DeviceUpdate>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_device(database, member, account_ref, body).await)
}

async fn update_status(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_status(database, member, account_ref, body).await)
}

async fn change_publication(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(publication_ref): Path<Uuid>,
    Json(body): Json<ChangeRequest>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    write_response(write_operator_edit(database, member, publication_ref, body).await)
}

fn http_status(disposition: Disposition) -> StatusCode {
    match disposition {
        Disposition::Applied => StatusCode::OK,
        Disposition::Created => StatusCode::CREATED,
        Disposition::Forbidden => StatusCode::FORBIDDEN,
        Disposition::Conflict => StatusCode::CONFLICT,
        Disposition::Missing => StatusCode::NOT_FOUND,
        Disposition::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
        Disposition::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

// Batch validation failures reject one row. Session and storage failures stop the request.
fn batch_receipt(
    ordinal: usize,
    request_ref: Uuid,
    result: Result<(Disposition, CommandReceipt), WriteError>,
) -> Result<BatchPublicationReceipt, WriteError> {
    let (status, receipt) = match result {
        Ok(result) => result,
        Err(WriteError::Invalid(code)) => (
            if code.ends_with("_conflict") { Disposition::Conflict } else { Disposition::Invalid },
            CommandReceipt::invalid_row(request_ref, code),
        ),
        Err(error) => return Err(error),
    };
    Ok(BatchPublicationReceipt { ordinal, status: http_status(status).as_u16(), receipt })
}

fn write_response(result: Result<(Disposition, CommandReceipt), WriteError>) -> Response {
    let (status, receipt) = match result {
        Ok((status, receipt)) => (http_status(status), receipt),
        Err(error) => return write_error(error),
    };
    let mut response = (status, Json(json!({ "receipt": receipt }))).into_response();
    super::ops_auth::secure_headers(&mut response);
    response
}

fn write_error(error: WriteError) -> Response {
    match error {
        WriteError::SessionChanged => native_error(StatusCode::UNAUTHORIZED, "ops_auth_session_required"),
        WriteError::Invalid(code) => native_error(
            if code == "ops_native_request_conflict" { StatusCode::CONFLICT } else { StatusCode::UNPROCESSABLE_ENTITY },
            code,
        ),
        WriteError::Unavailable => native_error(StatusCode::SERVICE_UNAVAILABLE, "ops_native_write_unavailable"),
    }
}

fn native_error(status: StatusCode, code: &'static str) -> Response {
    let mut response = (status, Json(json!({ "code": code }))).into_response();
    super::ops_auth::secure_headers(&mut response);
    response
}
