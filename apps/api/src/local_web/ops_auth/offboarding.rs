use super::*;
use ops_team::offboarding::{self as departure, DeactivateMemberRequest, validate_deactivation};

pub(super) async fn preview(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
) -> Response {
    if let Err(response) = administration::require_admin(&state, &headers).await {
        return response;
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let result = departure::preview(database, member_ref).await;
    match result {
        Ok(Some(preview)) => management_json(StatusCode::OK, preview),
        Ok(None) => request_error(StatusCode::NOT_FOUND, "ops_member_not_found"),
        Err(_) => unavailable(),
    }
}

pub(super) async fn receipt(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(request_ref): Path<Uuid>,
) -> Response {
    if let Err(response) = administration::require_admin(&state, &headers).await {
        return response;
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let result = departure::receipt(database, request_ref).await;
    match result {
        Ok(Some(body)) => management_json(StatusCode::OK, body),
        Ok(None) => request_error(StatusCode::NOT_FOUND, "ops_deactivation_receipt_not_found"),
        Err(_) => unavailable(),
    }
}

pub(super) async fn deactivate_member(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(target): Path<Uuid>,
    Json(mut request): Json<DeactivateMemberRequest>,
) -> Response {
    let actor = match administration::require_admin(&state, &headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    if let Err(code) = validate_deactivation(&mut request, actor.member_ref, target) {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, code);
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    team_response(departure::deactivate(database, &actor, target, &request).await)
}
