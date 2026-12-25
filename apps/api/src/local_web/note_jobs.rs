//! Authenticated, one-note research. Reads never advance a job.
mod scope;
pub(super) use scope::{Scope, access};
pub(super) use scope::{member_route, research_read};
mod targets;
mod worker;
use super::{LocalWebState, ops_auth};
use linggan_intelligence::ops_ledger::account_profile;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use linggan_intelligence::{
    ai_foundation::content_understanding as l1,
    ops_ledger::{has_xhs_signature, xhs_note_id, xhs_profile_id},
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use url::Url;
use uuid::Uuid;
pub(super) use worker::advance;
pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/collection/targets", post(targets::add))
        .route("/api/collection/targets/preview", post(targets::preview))
        .route("/api/local/note-jobs/diagnostics", get(diagnostics))
        .route("/api/local/note-jobs/preview", post(preview))
        .route("/api/local/note-jobs", post(create).get(list))
        .route("/api/local/note-jobs/{job}", get(show))
        .route("/api/local/note-jobs/{job}/resume", post(resume))
        .layer(axum::middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}
type Reply = Result<Json<Value>, Response>;
fn error(code: &str) -> Response {
    let status = match code {
        "research_permission_required" | "admin_required" => StatusCode::FORBIDDEN,
        "job_not_found" => StatusCode::NOT_FOUND,
        "request_conflict" | "job_not_resumable" => StatusCode::CONFLICT,
        "database_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"code":code}))).into_response()
}
fn db_error(_: sqlx::Error) -> Response {
    error("database_unavailable")
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticQuery {
    domain_ref: Option<Uuid>,
}

async fn diagnostics(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Query(q): Query<DiagnosticQuery>,
) -> Reply {
    let (db, _) = access(&s, &h, Scope::Check(q.domain_ref)).await?;
    let schema: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('version',max(migration_id),
         'noteJobs',to_regclass('linggan_note_job') IS NOT NULL AND to_regclass('collection_direct_note') IS NOT NULL)
         FROM linggan_local_schema_migration"
    ).fetch_one(db.pool()).await.map_err(db_error)?;
    let domain_active = match q.domain_ref {
        Some(d) => Some(is_active(db, d).await?),
        None => None,
    };
    let gaps = l1::configuration_gaps(db).await.ok();
    let signals = scope::signals(db).await;
    Ok(Json(
        json!({"signals":signals,"contract":"note-jobs.v1","schema":schema,"domainActive":domain_active,"l1Gaps":gaps}),
    ))
}

async fn is_active(db: &Database, d: Uuid) -> Result<bool, Response> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')",
    )
    .bind(d)
    .fetch_one(db.pool())
    .await
    .map_err(db_error)
}

async fn active(db: &Database, d: Uuid) -> Result<(), Response> {
    let ok = is_active(db, d).await?;
    if !ok {
        return Err(error("domain_not_active"));
    }
    Ok(())
}
async fn resolve(raw: &str, apply: bool) -> Result<Option<Url>, Response> {
    resolve_with(raw, apply, account_profile::redirect_location).await
}

async fn resolve_with(
    raw: &str,
    apply: bool,
    redirect: impl AsyncFn(&Url) -> Option<String>,
) -> Result<Option<Url>, Response> {
    let mut u = Url::parse(raw).map_err(|_| error("invalid_share"))?;
    for count in 0..=3 {
        if !account_profile::is_standard_web_url(&u) {
            return Err(error("invalid_share"));
        }
        if account_profile::is_xhs_host(&u) {
            u.set_fragment(None);
            return Ok(Some(u));
        }
        if !account_profile::is_short_host(&u) || count == 3 {
            break;
        }
        if !apply {
            return Ok(None);
        }
        u.set_scheme("https").map_err(|_| error("invalid_share"))?;
        let location = redirect(&u).await.ok_or_else(|| error("link_unresolved"))?;
        u = u.join(&location).map_err(|_| error("link_unresolved"))?;
    }
    Err(error("link_unresolved"))
}
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    domain_ref: Uuid,
    request_id: Option<Uuid>,
    link: Option<String>,
    work_ref: Option<Uuid>,
    #[serde(default)]
    l1: bool,
    #[serde(default)]
    add_author: bool,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    research_only: bool,
}
async fn prepare(
    db: &Database,
    i: &Input,
    apply: bool,
) -> Result<(Value, Option<String>), Response> {
    active(db, i.domain_ref).await?;
    if i.link.is_some() == i.work_ref.is_some()
        || i.research_only && (!i.l1 || i.work_ref.is_none() || i.refresh || i.add_author)
    {
        return Err(error("invalid_note_input"));
    }
    let mut note = None;
    let mut locator = None;
    if let Some(raw) = &i.link
        && let Some(u) = resolve(raw, apply).await?
    {
        note = Some(xhs_note_id(u.as_str()).ok_or_else(|| error("expected_note_link"))?);
        if has_xhs_signature(u.as_str()) {
            locator = Some(u.to_string())
        }
    }
    if let Some(id) = note.as_deref()
        && unavailable_note(db, id).await.map_err(db_error)?
    {
        return Err(error("works_outside_domain"));
    }
    let found:Option<(Uuid,String,bool)>=sqlx::query_as("SELECT c.public_ref,c.content_external_id,
 EXISTS(SELECT 1 FROM linggan_material_content_detail d WHERE d.content_public_ref=c.public_ref)
 FROM linggan_material_content c WHERE c.platform='xhs' AND (c.public_ref=$1 OR c.content_external_id=$2)
 AND EXISTS(SELECT 1 FROM insights_research_usage u WHERE u.content_public_ref=c.public_ref AND u.domain_ref=$3)")
 .bind(i.work_ref).bind(note.as_deref()).bind(i.domain_ref).fetch_optional(db.pool()).await.map_err(db_error)?;
    if i.work_ref.is_some() && found.is_none() {
        return Err(error("works_outside_domain"));
    }
    let work = found.as_ref().map(|f| f.0);
    let mut reuse = i.research_only || (!i.refresh && found.as_ref().is_some_and(|f| f.2));
    let mut gaps = vec![];
    if let Some(w) = work
        && let Some(doc) = linggan_evidence::research_dossier::read(db, w)
            .await
            .map_err(db_error)?
    {
        let missing = doc.media_inventory.iter().any(|slot| {
            slot["component"] == "image"
                && slot["sourceState"] != "restricted"
                && slot["localReadable"] != true
        });
        let readiness = linggan_evidence::research_dossier::l1_material_readiness(&doc);
        if missing {
            gaps.push("image_missing")
        }
        if readiness.state == linggan_evidence::research_dossier::MaterialState::Blocked {
            gaps.push("material_blocked")
        }
        if !i.research_only && !gaps.is_empty() {
            reuse = false
        }
    }
    if let Some((_, external, _)) = found {
        note = Some(external)
    }
    let automation: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM linggan_content_understanding_automation WHERE domain_ref=$1",
    )
    .bind(i.domain_ref)
    .fetch_optional(db.pool())
    .await
    .map_err(db_error)?;
    let intent = json!({"materialGaps":gaps,"workRef":work,"noteId":note,"reuse":reuse,"l1":i.l1,"researchOnly":i.research_only,"refresh":i.refresh,"addAuthor":i.add_author,"domainRef":i.domain_ref,"automation":automation,"workLimit":1,"commentMode":"none","resolved":note.is_some(),"hasLocator":locator.is_some()});
    Ok((intent, locator))
}
// A signed URL must not turn a known unavailable work into a fresh research candidate.
async fn unavailable_note(db: &Database, id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_ownership_history WHERE platform='xhs' AND native_id=$1)
             OR EXISTS(SELECT FROM linggan_material_content c
                       JOIN insights_unavailable_content x ON x.content_public_ref=c.public_ref
                       WHERE c.platform='xhs' AND c.content_external_id=$1)"
    ).bind(id).fetch_one(db.pool()).await
}

async fn preview(State(s): State<LocalWebState>, h: HeaderMap, Json(i): Json<Input>) -> Reply {
    let (db, _) = access(&s, &h, Scope::Domain(i.domain_ref)).await?;
    let mut v = prepare(db, &i, false).await?.0;
    v["mayIncurCost"] = json!(i.l1 || v["automation"] == true);
    v["actions"] = json!({"collect":!v["reuse"].as_bool().unwrap_or(false),"addAuthor":i.add_author,"requestL1":i.l1});
    if let Some(w) = v["workRef"].as_str().and_then(|w| w.parse().ok())
        && let Ok(view) = l1::latest(db, i.domain_ref, w, None).await
    {
        let a = &view["analysis"];
        v["existingL1"] = json!({"requestRef":a["requestRef"],"sourceChanged":a["sourceChanged"],"state":a["state"]});
        v["readiness"] = view["materialReadiness"].clone()
    }
    Ok(Json(v))
}
async fn create(State(s): State<LocalWebState>, h: HeaderMap, Json(i): Json<Input>) -> Reply {
    let (db, actor) = access(&s, &h, Scope::Domain(i.domain_ref)).await?;
    let key = i
        .request_id
        .filter(|k| !k.is_nil())
        .ok_or_else(|| error("request_id_required"))?;
    let hash = hex::encode(Sha256::digest(json!(i).to_string()));
    if let Some((job, old)) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT job_ref,fingerprint FROM linggan_note_job WHERE actor_ref=$1 AND request_id=$2",
    )
    .bind(actor)
    .bind(key)
    .fetch_optional(db.pool())
    .await
    .map_err(db_error)?
    {
        if old != hash {
            return Err(error("request_conflict"));
        }
        return one(db, actor, job).await;
    }
    let (intent, locator) = prepare(db, &i, true).await?;
    let work = intent["workRef"]
        .as_str()
        .and_then(|s| s.parse::<Uuid>().ok());
    if intent["reuse"] == false && work.is_none() && locator.is_none() {
        return Err(error("signed_share_required"));
    }
    let job = Uuid::new_v4();
    let mut saved = intent.clone();
    saved["locator"] = json!(locator);
    let data = json!({"stage":"prepare","workRef":work,"scope":intent,"collection":{"state":if i.research_only{"not_requested"}else{"pending"}},"target":{"state":if i.add_author{"pending"}else{"not_requested"}},"l1":{"state":if i.l1{"pending"}else{"not_requested"}}});
    sqlx::query("INSERT INTO linggan_note_job(job_ref,actor_ref,domain_ref,request_id,fingerprint,intent,work_ref,command_ref,status,progress) VALUES($1,$2,$3,$4,$5,$6,$7,$8,'accepted',$9)")
 .bind(job).bind(actor).bind(i.domain_ref).bind(key).bind(hash).bind(saved).bind(work).bind(Uuid::new_v4()).bind(data).execute(db.pool()).await.map_err(db_error)?;
    one(db, actor, job).await
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filter {
    domain_ref: Uuid,
    request_id: Option<Uuid>,
    limit: Option<i64>,
}
async fn list(State(s): State<LocalWebState>, h: HeaderMap, Query(q): Query<Filter>) -> Reply {
    let (db, actor) = access(&s, &h, Scope::Domain(q.domain_ref)).await?;
    let jobs:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('jobRef',job_ref,'workRef',work_ref,'status',status,'stage',progress->'stage','asOf',updated_at) FROM linggan_note_job WHERE actor_ref=$1 AND domain_ref=$2 AND ($3::uuid IS NULL OR request_id=$3) ORDER BY created_at DESC LIMIT $4").bind(actor).bind(q.domain_ref).bind(q.request_id).bind(q.limit.unwrap_or(10).clamp(1,100)).fetch_all(db.pool()).await.map_err(db_error)?;
    if q.request_id.is_some() {
        let job = jobs.first().ok_or_else(|| error("job_not_found"))?;
        return one(
            db,
            actor,
            serde_json::from_value(job["jobRef"].clone()).map_err(|_| error("job_not_found"))?,
        )
        .await;
    }
    Ok(Json(json!({"items":jobs})))
}
async fn show(State(s): State<LocalWebState>, h: HeaderMap, Path(job): Path<Uuid>) -> Reply {
    let (db, actor) = access(&s, &h, Scope::Job(job)).await?;
    one(db, actor, job).await
}
async fn attach_card(db: &Database, v: &mut Value) -> Result<(), Response> {
    let [Some(domain), Some(work), Some(request)] = [
        &v["domainRef"],
        &v["data"]["workRef"],
        &v["data"]["l1"]["requestRef"],
    ]
    .map(|item| item.as_str().and_then(|s| s.parse::<Uuid>().ok())) else {
        return Err(error("invalid_receipt"));
    };
    let view = l1::read_request(db, domain, work, None, Some(request))
        .await
        .map_err(|_| error("l1_read_unavailable"))?;
    let a = &view["analysis"];
    let card = &a["result"]["card"];
    let out = &mut v["data"]["l1"];
    out["sourceChanged"] = a["sourceChanged"].clone();
    if a["requestRef"] != json!(request) || !card["core"].is_object() || a["state"] != "succeeded" {
        out["state"] = json!("unknown");
        v["status"] = json!("unknown");
        v["data"]["gaps"] = json!([{"code":"l1_result_unavailable"}]);
        return Ok(());
    }
    out["summary"] = card["core"]["summary"]["text"].clone();
    out["knowledgeUnits"] = card["core"]["knowledgeUnits"].clone();
    out["evidence"] = card["evidence"].clone();
    out["sourceSnapshot"] = card["sourceSnapshot"].clone();
    out["methodVersion"] = card["generation"]["methodVersion"].clone();
    out["cost"] = Value::Null;
    Ok(())
}
async fn one(db: &Database, actor: Uuid, job: Uuid) -> Reply {
    let mut v:Value=sqlx::query_scalar("SELECT jsonb_build_object('status',status,'jobRef',job_ref,'domainRef',domain_ref,'requestId',request_id,'data',progress,'asOf',updated_at) FROM linggan_note_job WHERE job_ref=$1 AND actor_ref=$2").bind(job).bind(actor).fetch_optional(db.pool()).await.map_err(db_error)?.ok_or_else(||error("job_not_found"))?;
    if matches!(
        v["data"]["l1"]["state"].as_str(),
        Some("succeeded" | "reused")
    ) {
        attach_card(db, &mut v).await?;
    }
    v["gaps"] = v["data"]["gaps"].clone();
    v["next"] = match v["status"].as_str() {
        Some("waiting" | "accepted") => {
            json!({"action":"jobs.wait","args":{"jobRef":job},"requiresApply":false,"message":"继续等待原任务，无需重复提交"})
        }
        Some("blocked" | "partial") => {
            json!({"action":"jobs.show","args":{"jobRef":job},"requiresApply":false,"message":"检查缺口，处理后按原任务接续"})
        }
        _ => Value::Null,
    };
    Ok(Json(v))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resume {
    request_id: Uuid,
    link: Option<String>,
}
async fn resume(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Path(job): Path<Uuid>,
    Json(i): Json<Resume>,
) -> Reply {
    let (db, actor) = access(&s, &h, Scope::Job(job)).await?;
    let old = one(db, actor, job).await?.0;
    let data = &old["data"];
    let fingerprint = hex::encode(Sha256::digest(json!([job, i.link]).to_string()));
    if data["resumeId"] == json!(i.request_id) {
        if data["resumeHash"] != fingerprint {
            return Err(error("request_conflict"));
        }
        return Ok(Json(old));
    }
    if !matches!(old["status"].as_str(), Some("blocked" | "partial")) {
        return Err(error("job_not_resumable"));
    }
    let mut locator = None;
    if let Some(link) = i.link {
        let url = resolve(&link, true)
            .await?
            .ok_or_else(|| error("link_unresolved"))?;
        if data["stage"] != "collection"
            || !has_xhs_signature(url.as_str())
            || xhs_note_id(url.as_str()).is_none_or(|id| data["scope"]["noteId"] != id)
        {
            return Err(error("note_scope_mismatch"));
        }
        locator = Some(url.to_string());
    }
    let recapture = data["stage"] == "collection";
    let retry_l1 = data["stage"] == "l1";
    sqlx::query("UPDATE linggan_note_job SET status='accepted',updated_at=scope_001_now(),progress=(progress-'gaps')||jsonb_build_object('resumeId',$3::uuid,'resumeHash',$7::text)||CASE WHEN $6 THEN jsonb_build_object('l1',jsonb_build_object('state','pending')) ELSE '{}'::jsonb END,intent=intent||jsonb_build_object('attempt',$3::uuid)||CASE WHEN $4::text IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('locator',$4::text) END,run_ref=CASE WHEN $5 THEN NULL ELSE run_ref END,command_ref=CASE WHEN $6 THEN gen_random_uuid() ELSE command_ref END,l1_input=CASE WHEN $6 THEN NULL ELSE l1_input END,l1_request=CASE WHEN $6 THEN NULL ELSE l1_request END WHERE job_ref=$1 AND actor_ref=$2 AND status IN ('blocked','partial')").bind(job).bind(actor).bind(i.request_id).bind(locator).bind(recapture).bind(retry_l1).bind(fingerprint).execute(db.pool()).await.map_err(db_error)?;
    one(db, actor, job).await
}

#[tokio::test]
async fn share_preview_stays_local_and_apply_keeps_signed_note_destination() {
    let short = "https://xhslink.com/o/OfflineOnly";
    let preview = resolve_with(short, false, async |_| {
        panic!("preview contacted the platform")
    })
    .await
    .unwrap();
    assert!(preview.is_none());
    let destination = "https://www.xiaohongshu.com/discovery/item/abcdef123456789012345678?xsec_token=synthetic&xsec_source=app_share";
    let url = resolve_with(short, true, async |u| {
        assert_eq!(u.as_str(), short);
        Some(destination.to_owned())
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(url.as_str(), destination);
    assert_eq!(
        xhs_note_id(url.as_str()).as_deref(),
        Some("abcdef123456789012345678")
    );
    assert!(has_xhs_signature(url.as_str()));
}
