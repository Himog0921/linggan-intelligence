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
    sqlx::query("DELETE FROM linggan_cli_approval WHERE expires_at<=scope_001_now()")
        .execute(db.pool())
        .await
        .map_err(|_| unavailable())?;
    let result=sqlx::query("INSERT INTO linggan_cli_approval(challenge,session_ref,expires_at) VALUES($1,$2,scope_001_now()+interval '90 seconds') ON CONFLICT DO NOTHING")
        .bind(hash.as_slice()).bind(actor.session_ref).execute(db.pool()).await.map_err(|_|unavailable())?;
    if result.rows_affected() != 1 {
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
    let mut tx = db.pool().begin().await.map_err(|_| unavailable())?;
    let actor: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM linggan_cli_approval a USING linggan_ops_session s, linggan_ops_member m
        WHERE a.challenge=$1 AND a.expires_at>scope_001_now() AND a.session_ref=s.session_ref
        AND s.expires_at>scope_001_now() AND s.revoked_at IS NULL
        AND m.member_ref=s.member_ref AND m.state='active' RETURNING s.member_ref",
    )
    .bind(token_digest(&i.verifier.to_string()).as_slice())
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| unavailable())?;
    let Some(actor) = actor else {
        return Ok(Json(json!({"state":"pending"})).into_response());
    };
    let token = new_session_token();
    issue_session_transaction(&mut tx, actor, &token)
        .await
        .map_err(|_| unavailable())?;
    tx.commit().await.map_err(|_| unavailable())?;
    Ok(with_session_cookie(
        Json(json!({"state":"authorized"})).into_response(),
        &token,
        true,
    ))
}
async fn profile(State(s): State<LocalWebState>, h: HeaderMap) -> Reply {
    let actor = current_member(&s, &h).await?;
    let db = s.database.database().ok_or_else(unavailable)?;
    let domains:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('domainRef',d.domain_ref,'name',d.name,'keywordBatch',true)
        FROM observation_domain d WHERE status='active' AND ($1 OR EXISTS (SELECT 1 FROM linggan_cli_research g
        WHERE g.member_ref=$2 AND g.domain_ref=d.domain_ref AND g.revoked_at IS NULL)) ORDER BY name")
        .bind(actor.role=="admin").bind(actor.member_ref).fetch_all(db.pool()).await.map_err(|_|unavailable())?;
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
    let items:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('memberRef',g.member_ref,'domainRef',g.domain_ref,'displayName',m.display_name,'name',d.name)
        FROM linggan_cli_research g JOIN linggan_ops_member m USING(member_ref)
        JOIN observation_domain d USING(domain_ref) WHERE revoked_at IS NULL ORDER BY granted_at DESC")
        .fetch_all(pool).await.map_err(|_|unavailable())?;
    let members:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('memberRef',member_ref,'displayName',display_name,'email',email_normalized)
        FROM linggan_ops_member WHERE state='active' AND role<>'admin' ORDER BY display_name")
        .fetch_all(pool).await.map_err(|_|unavailable())?;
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
    let r=if i.enabled{
        sqlx::query("INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
            SELECT $4,$1,$2,$3 WHERE EXISTS (SELECT 1 FROM linggan_ops_member WHERE member_ref=$1 AND state='active' AND role<>'admin')
            AND EXISTS (SELECT 1 FROM observation_domain WHERE domain_ref=$2 AND status='active') ON CONFLICT DO NOTHING")
            .bind(i.member_ref).bind(i.domain_ref).bind(actor).bind(Uuid::new_v4()).execute(pool).await
    }else{
        sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$3 WHERE member_ref=$1 AND domain_ref=$2 AND revoked_at IS NULL")
            .bind(i.member_ref).bind(i.domain_ref).bind(actor).execute(pool).await
    }.map_err(|_|unavailable())?;
    if r.rows_affected() != 1 {
        return Err(request_error(
            StatusCode::CONFLICT,
            "check_member_domain_or_existing_grant",
        ));
    }
    Ok(Json(json!({"enabled":i.enabled})).into_response())
}
