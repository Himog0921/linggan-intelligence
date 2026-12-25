//! Browser consent gives the requesting CLI an independently revocable session.
use super::*;
type Reply = Result<Response, Response>;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/auth/cli", get(profile))
        .route("/api/local/auth/cli/approve", post(approve))
        .route("/api/local/auth/cli/exchange", post(exchange))
        .route("/api/local/auth/cli/grants", get(grants).post(update))
        .route("/cli/install.sh", get(installer))
        .route("/cli/lgi-macos-arm64", get(download))
}

async fn artifact() -> Result<Vec<u8>, Response> {
    let exe = std::env::current_exe().map_err(|_| unavailable())?;
    tokio::fs::read(exe.with_file_name("lgi"))
        .await
        .map_err(|_| unavailable())
}
async fn installer() -> Reply {
    let checksum = hex::encode(Sha256::digest(artifact().await?));
    Ok(include_str!("../../../../cli/install/install.sh")
        .replace("@DIGEST@", &checksum)
        .into_response())
}
async fn download() -> Reply {
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CONTENT_DISPOSITION, "attachment; filename=lgi"),
        ],
        artifact().await?,
    )
        .into_response())
}

#[derive(Deserialize)]
struct Consent {
    challenge: String,
}
async fn approve(State(s): State<LocalWebState>, h: HeaderMap, Json(i): Json<Consent>) -> Reply {
    let actor = current_member(&s, &h).await?;
    let db = s.database.database().ok_or_else(unavailable)?;
    let mut hash = [0u8; 32];
    hex::decode_to_slice(i.challenge, &mut hash)
        .map_err(|_| request_error(StatusCode::BAD_REQUEST, "invalid_challenge"))?;
    if !ops_team::cli::approve(db, &actor, hash)
        .await
        .map_err(|_| unavailable())?
    {
        return Err(request_error(StatusCode::CONFLICT, "already_approved"));
    }
    Ok(Json(json!({"state":"approved"})).into_response())
}

#[derive(Deserialize)]
struct Exchange {
    verifier: Uuid,
}
async fn exchange(State(s): State<LocalWebState>, Json(i): Json<Exchange>) -> Reply {
    let db = s.database.database().ok_or_else(unavailable)?;
    let token = new_session_token();
    if !ops_team::cli::exchange(
        db,
        token_digest(&i.verifier.to_string()),
        token_digest(&token),
    )
    .await
    .map_err(|_| unavailable())?
    {
        return Ok(Json(json!({"state":"pending"})).into_response());
    }
    Ok(with_session_cookie(
        Json(json!({"state":"authorized"})).into_response(),
        &token,
        true,
    ))
}
async fn profile(State(s): State<LocalWebState>, h: HeaderMap) -> Reply {
    let actor = current_member(&s, &h).await?;
    let db = s.database.database().ok_or_else(unavailable)?;
    let domains = ops_team::cli::domains(db, &actor)
        .await
        .map_err(|_| unavailable())?;
    let mut v = member_json(&actor);
    v["researchDomains"] = json!(domains);
    Ok(Json(v).into_response())
}
async fn administrator(s: &LocalWebState, h: &HeaderMap) -> Result<Uuid, Response> {
    let actor = current_member(s, h).await?;
    if actor.role != "admin" {
        return Err(request_error(StatusCode::FORBIDDEN, "admin_required"));
    }
    Ok(actor.member_ref)
}
async fn grants(State(s): State<LocalWebState>, h: HeaderMap) -> Reply {
    administrator(&s, &h).await?;
    let pool = s.database.database().ok_or_else(unavailable)?.pool();
    let (items, members) = ops_team::cli::grants(pool)
        .await
        .map_err(|_| unavailable())?;
    Ok(Json(json!({"items":items,"members":members})).into_response())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    member_ref: Uuid,
    domain_ref: Uuid,
    enabled: bool,
}
async fn update(State(s): State<LocalWebState>, h: HeaderMap, Json(i): Json<Grant>) -> Reply {
    let actor = administrator(&s, &h).await?;
    let pool = s.database.database().ok_or_else(unavailable)?.pool();
    if !ops_team::cli::set_grant(pool, actor, i.member_ref, i.domain_ref, i.enabled)
        .await
        .map_err(|_| unavailable())?
    {
        return Err(request_error(
            StatusCode::CONFLICT,
            "check_member_domain_or_existing_grant",
        ));
    }
    Ok(Json(json!({"enabled":i.enabled})).into_response())
}
