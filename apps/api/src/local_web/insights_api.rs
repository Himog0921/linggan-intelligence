//! The public discovery surface is a member session, including on loopback.
use super::{
    LocalWebState,
    local_asset_delivery::{QualifiedAssetRequest, deliver},
    ops_api, ops_auth,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, post, put},
};
use linggan_intelligence::{
    insights::{
        discovery::{Page, Viewer},
        rules::Rules,
        work_summary::SubjectBatch,
    },
    research_text::content_hash,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

mod editorial;
mod research;
mod writing_plans;

type Params = BTreeMap<String, String>;
type Reply = Result<Response, Failure>;
struct Failure(StatusCode, &'static str, &'static str);
const INVALID: Failure = Failure(
    StatusCode::UNPROCESSABLE_ENTITY,
    "invalid_filter",
    "请检查筛选条件和请求参数。",
);
const MISSING: Failure = Failure(
    StatusCode::NOT_FOUND,
    "not_visible",
    "内容不存在或已不可见。",
);
const DENIED: Failure = Failure(StatusCode::FORBIDDEN, "forbidden", "没有此操作权限。");
const STALE: Failure = Failure(
    StatusCode::CONFLICT,
    "version_changed",
    "内容已更新，请刷新后确认。",
);
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0,Json(json!({"code":self.1,"message":self.2,"retryable":self.0.is_server_error(),"request_ref":Uuid::new_v4()}))).into_response()
    }
}
impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        let code = error.as_database_error().and_then(|e| e.code());
        if matches!(code.as_deref(), Some("22007" | "22008" | "22P02")) {
            return INVALID;
        }
        eprintln!("discovery unavailable: {code:?}");
        Failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "发现暂时不可用，请稍后重试。",
        )
    }
}
// PostgreSQL bigint counters must survive JS without loss of precision.
// Leave paging sizes, rule thresholds and basis points as integers.
fn serialize_counts(value: &mut Value) {
    match value {
        Value::Array(rows) => rows.iter_mut().for_each(serialize_counts),
        Value::Object(fields) => {
            for (key, field) in fields {
                match key.as_str() {
                    "config" => {}
                    "distribution" | "overdue_by_reason" => stringify_totals(field),
                    "total"
                    | "processed"
                    | "reused"
                    | "excluded"
                    | "failed"
                    | "observed_total"
                    | "detail_total"
                    | "discovery_total"
                    | "independent_comments"
                    | "sample_before"
                    | "hook_before"
                    | "sample_after"
                    | "hook_after"
                    | "first_collected_count"
                    | "submitted_count"
                    | "accepted_count"
                    | "duplicate_count"
                    | "newly_published_count"
                    | "unknown_time_count"
                    | "revised_count" => stringify_totals(field),
                    _ => serialize_counts(field),
                }
            }
        }
        _ => {}
    }
}
fn stringify_totals(value: &mut Value) {
    match value {
        Value::Object(fields) => fields.values_mut().for_each(stringify_totals),
        Value::Number(n) => *value = Value::String(n.to_string()),
        _ => {}
    }
}
fn ok(mut value: Value) -> Reply {
    serialize_counts(&mut value);
    Ok(Json(value).into_response())
}
fn admin(v: &Viewer) -> Result<(), Failure> {
    if v.members.is_some() {
        Err(DENIED)
    } else {
        Ok(())
    }
}

pub(super) fn member_path(m: &Method, path: &str) -> bool {
    if *m == Method::GET && matches!(path, "/insights" | "/insights/discovery") {
        return true;
    }
    let Some(rest) = path.strip_prefix("/api/insights/") else {
        return false;
    };
    match (m, rest.split('/').collect::<Vec<_>>().as_slice()) {
        (
            &Method::GET,
            ["domains"]
            | ["topics"]
            | ["writing-handoffs"]
            | ["materials"]
            | ["semantic", "summary"]
            | ["discovery", "notes" | "title-examples"],
        ) => true,
        (&Method::GET | &Method::POST, ["writing-plans" | "writing-assets"])
        | (&Method::POST, ["work-summaries"]) => true,
        (
            &Method::GET,
            ["discovery", "notes", id] | ["discovery", "notes", id, "research" | "cover"],
        )
        | (&Method::PUT | &Method::DELETE, ["discovery", "notes", id, "bookmark"])
        | (&Method::GET | &Method::PUT, ["domains", id, "research-policy"])
        | (&Method::POST, ["materials", id, "topics"])
        | (&Method::POST, ["discovery", "notes", id, "request-research"])
        | (
            &Method::GET,
            ["materials", id]
            | ["topics", id]
            | ["topics", id, "evidence"]
            | ["questions", id, "coverage"],
        )
        | (&Method::GET | &Method::PUT, ["selections" | "writing-plans", id])
        | (&Method::PUT, ["writing-plans", id, "visibility"])
        | (&Method::PUT | &Method::DELETE, ["topics", id, "bookmark"])
        | (
            &Method::POST,
            ["topics", id, "feedback" | "questions"]
            | ["questions", id, "observations" | "decisions"]
            | ["selections", id, "research"],
        )
        | (&Method::PUT | &Method::DELETE, ["materials", id, "bookmark"])
        | (&Method::DELETE, ["research-requests", id]) => Uuid::parse_str(id).is_ok(),
        (
            &Method::GET,
            ["discovery", "notes", id, "images", img]
            | ["discovery", "notes", id, "research", "evidence", img],
        ) => Uuid::parse_str(id).is_ok() && Uuid::parse_str(img).is_ok(),
        _ => false,
    }
}

pub(super) fn routes(state: &LocalWebState) -> Router<LocalWebState> {
    Router::new()
        .route(
            "/insights",
            get(|| async { Redirect::temporary("/insights/discovery") }),
        )
        .merge(editorial::routes())
        .merge(writing_plans::routes())
        .route("/api/insights/domains", get(domains))
        .route("/api/insights/work-summaries", post(work_summaries))
        .route("/api/insights/materials", get(research::materials))
        .route("/api/insights/materials/{id}", get(research::material))
        .route(
            "/api/insights/materials/{id}/bookmark",
            put(research::bookmark).delete(research::bookmark),
        )
        .route(
            "/api/insights/discovery/title-examples",
            get(title_examples),
        )
        .route("/api/insights/discovery/notes", get(list))
        .route("/api/insights/discovery/notes/{profile}", get(detail))
        .route(
            "/api/insights/discovery/notes/{profile}/research",
            get(research::brief),
        )
        .route(
            "/api/insights/discovery/notes/{profile}/research/evidence/{evidence}",
            get(research::evidence),
        )
        .route("/api/insights/discovery/notes/{profile}/cover", get(cover))
        .route(
            "/api/insights/discovery/notes/{profile}/images/{image}",
            get(image),
        )
        .route(
            "/api/insights/discovery/notes/{profile}/bookmark",
            put(bookmark).delete(bookmark),
        )
        .route(
            "/api/insights/discovery/notes/{profile}/request-research",
            post(nominate),
        )
        .route("/api/insights/research-requests/{id}", delete(cancel))
        .route("/api/insights/semantic/summary", get(summary))
        .route("/api/insights/semantic/recompute", post(recompute))
        .route("/api/insights/semantic/runs/{id}", get(run))
        .route("/api/insights/comment-plans", get(plans))
        .route("/api/insights/comment-plans/{id}/retry", post(retry))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .layer(middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}

async fn viewer(
    state: &LocalWebState,
    h: &axum::http::HeaderMap,
    verified: Option<&ops_auth::AuthenticatedMember>,
) -> Result<Viewer, Failure> {
    let actor = ops_auth::current_member_or_request(state, h, verified)
        .await
        .map_err(|r| Failure(r.status(), "session_required", "请重新登录。"))?;
    let db = state.database.database().ok_or(MISSING)?;
    let members = ops_api::member_scope(db.pool(), &actor).await?;
    Ok(Viewer::new(db.clone(), actor.member_ref, members).await?)
}
async fn authenticate(State(state): State<LocalWebState>, mut req: Request, next: Next) -> Reply {
    let verified = req
        .extensions()
        .get::<ops_auth::AuthenticatedMember>()
        .cloned();
    let v = viewer(&state, req.headers(), verified.as_ref()).await?;
    req.extensions_mut().insert(v);
    let response = next.run(req).await;
    if response
        .extensions()
        .get::<writing_plans::BindingErrorResponse>()
        .is_some()
    {
        return Ok(response);
    }
    // Path, query and JSON extractor rejections otherwise echo the raw input
    // as plain text and skip the public discovery error contract.
    if matches!(
        response.status(),
        StatusCode::BAD_REQUEST
            | StatusCode::UNSUPPORTED_MEDIA_TYPE
            | StatusCode::UNPROCESSABLE_ENTITY
    ) {
        return Err(INVALID);
    }
    Ok(response)
}
async fn domains(Extension(v): Extension<Viewer>) -> Reply {
    ok(json!({"domains":v.options,"admin":v.members.is_none(),"selected_domain":v.domains.first()}))
}

async fn work_summaries(Extension(v): Extension<Viewer>, Json(batch): Json<SubjectBatch>) -> Reply {
    if !batch.valid() {
        return Err(INVALID);
    }
    if !v.domains.contains(&batch.domain_ref) {
        return Err(MISSING);
    }
    ok(json!({"items":v.work_summaries(&batch).await?,"domain_ref":batch.domain_ref}))
}

fn parse_id(q: &Params, key: &str) -> Result<Option<Uuid>, Failure> {
    q.get(key)
        .map(|s| s.parse().map_err(|_| INVALID))
        .transpose()
}
fn valid_categories(q: &Params) -> bool {
    let categories: &[(&str, &[&str])] = &[
        (
            "external_tier",
            &[
                "data_pending",
                "hook_induced",
                "viral_allround",
                "high_discussion",
                "high_save_utility",
                "like_breakout",
                "regular_sample",
            ],
        ),
        (
            "own_perf_tier",
            &[
                "read_qualified",
                "high_engage_potential",
                "regular_perf",
                "immature",
                "data_pending",
            ],
        ),
        (
            "cover_ctr_tier",
            &["cover_excellent", "cover_pass", "cover_weak", "ctr_pending"],
        ),
        (
            "diagnosis",
            &[
                "read_hit_weak_cover",
                "excellent_cover_retest",
                "dual_benchmark",
            ],
        ),
        (
            "study_state",
            &[
                "available",
                "observation_only",
                "missing",
                "stale",
                "restricted",
            ],
        ),
        (
            "hook_check_state",
            &[
                "NOT_APPLICABLE",
                "UNCHECKED_LOW_SAMPLE",
                "CHECKED_CLEAN",
                "CHECKED_HOOK_INDUCED",
            ],
        ),
    ];
    categories.iter().all(|(key, allowed)| {
        q.get(*key)
            .is_none_or(|values| values.split(',').all(|v| allowed.contains(&v)))
    })
}
fn filter(v: &Viewer, q: &mut Params) -> Result<Value, Failure> {
    let d = parse_id(q, "domain_ref")?
        .or_else(|| v.domains.first().copied())
        .ok_or(MISSING)?;
    if !v.domains.contains(&d) {
        return Err(MISSING);
    }
    q.insert("domain_ref".into(), d.to_string());
    let source = q
        .get("source_kind")
        .cloned()
        .unwrap_or_else(|| "all".into());
    let source = source.as_str();
    let cross_industry = q.get("cross_industry").is_some_and(|x| x == "true");
    let own_groups = ["own_perf_tier", "cover_ctr_tier", "diagnosis"];
    let external_groups = ["external_tier", "hook_check_state"];
    if source == "own_publication" {
        for key in external_groups {
            q.remove(key);
        }
        if cross_industry {
            q.remove("cross_industry");
        }
    } else if source == "external_material" || cross_industry {
        for key in own_groups {
            q.remove(key);
        }
    }
    let own = own_groups.iter().any(|k| q.contains_key(*k));
    let ext = external_groups.iter().any(|k| q.contains_key(*k))
        || q.get("cross_industry").is_some_and(|x| x == "true");
    if !valid_categories(q)
        || q.get("study_kind").is_some_and(|raw| {
            !raw.split(',').all(|kind| {
                !kind.is_empty()
                    && kind.len() <= 64
                    && kind.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                    })
            })
        })
        || q.get("method_ref")
            .is_some_and(|key| key.is_empty() || key.len() > 128 || key.contains(char::from(0)))
        || (own && ext)
        || !matches!(source, "all" | "external_material" | "own_publication")
        || !matches!(
            q.get("scope").map(String::as_str),
            None | Some("current" | "authorized")
        )
        || ["featured", "bookmarked", "cross_industry"]
            .iter()
            .any(|k| {
                q.get(*k)
                    .is_some_and(|x| !matches!(x.as_str(), "true" | "false"))
            })
        || q.get("from").zip(q.get("to")).is_some_and(|(a, b)| a >= b)
    {
        return Err(INVALID);
    }
    match q.get("sort").map(String::as_str) {
        None | Some("event" | "published") => {}
        Some("like_count" | "comment_count" | "collect_count") if source == "external_material" => {
        }
        Some("view_count" | "cover_ctr_bps") if source == "own_publication" => {}
        _ => return Err(INVALID),
    }
    let all = source == "all";
    if !q.contains_key("scope") {
        q.insert(
            "scope".into(),
            if all || ext && q.contains_key("cross_industry") {
                "authorized"
            } else {
                "current"
            }
            .into(),
        );
    }
    let searched = ["study_state", "study_kind", "method_ref", "q"]
        .iter()
        .any(|key| q.contains_key(*key));
    q.entry("featured".to_string())
        .or_insert_with(|| (!(ext || own || searched)).to_string());
    if q.get("bookmarked").is_some_and(|s| s == "true") {
        q.insert("featured".into(), "false".into());
    }
    Ok(json!(q))
}
async fn title_examples(Extension(v): Extension<Viewer>, Query(q): Query<Params>) -> Reply {
    let domain = parse_id(&q, "domain_ref")?.ok_or(INVALID)?;
    if !v.domains.contains(&domain) {
        return Err(MISSING);
    }
    let parts = |key: &str| {
        q.get(key)
            .into_iter()
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let terms = parts("q").collect::<Vec<_>>();
    let profiles = parts("profiles")
        .map(|id| id.parse::<Uuid>().map_err(|_| INVALID))
        .collect::<Result<Vec<_>, _>>()?;
    if terms.len() > 16
        || profiles.len() > 16
        || terms.iter().any(|term| term.chars().count() > 24)
        || q.keys()
            .any(|k| !matches!(k.as_str(), "q" | "profiles" | "domain_ref"))
    {
        return Err(INVALID);
    }
    let items = v.title_examples(domain, &terms, &profiles).await?;
    ok(json!({"domain_ref": domain, "items": items}))
}

async fn list(Extension(v): Extension<Viewer>, Query(mut q): Query<Params>) -> Reply {
    let cursor = q.remove("cursor");
    let limit = q
        .remove("limit")
        .map(|x| x.parse::<i64>().map_err(|_| INVALID))
        .transpose()?
        .unwrap_or(24);
    if !(1..=100).contains(&limit) {
        return Err(INVALID);
    }
    let filter = filter(&v, &mut q)?;
    let key = |time: &str, id: &Value, pos: &Value| {
        content_hash(
            &json!([v.member, v.members, v.domains, filter, limit, time, id, pos]).to_string(),
        )
    };
    let (cutoff, anchor, position) = if let Some(c) = cursor {
        let (hash, ts, id, pos): (String, String, Uuid, Option<String>) =
            serde_json::from_str(&c).map_err(|_| INVALID)?;
        if hash != key(&ts, &json!(id), &json!(pos)) || v.changed_since(&filter, &ts).await? {
            return Err(STALE);
        }
        (ts, Some(id), pos)
    } else {
        (v.now().await?, None, None)
    };
    let mut items = v
        .list(Page {
            filter: &filter,
            cutoff: &cutoff,
            anchor,
            position,
            profile: None,
            previous: None,
            limit: limit + 1,
        })
        .await?;
    let more = items.len() > limit as usize;
    items.truncate(limit as usize);
    let next = items.last().filter(|_| more).map(|last| {
        json!([
            key(&cutoff, &last["profile_ref"], &last["position"]),
            cutoff,
            last["profile_ref"],
            last["position"]
        ])
        .to_string()
    });
    let progress = v.progress().await?;
    ok(
        json!({"items":items,"has_more":more,"next_cursor":next,"as_of":cutoff,"scope":filter["scope"],
 "filters":filter,"building":progress.is_some(),"progress":progress}),
    )
}
async fn summary(Extension(v): Extension<Viewer>, Query(mut q): Query<Params>) -> Reply {
    let f = filter(&v, &mut q)?;
    let mut data = v.summary(&f, &v.now().await?).await?;
    data["scope"] = f["scope"].clone();
    ok(data)
}
async fn lookup(
    v: &Viewer,
    id: Uuid,
    previous: Option<Uuid>,
    domain: Option<Uuid>,
) -> Result<Value, Failure> {
    if domain.is_some_and(|domain| !v.domains.contains(&domain)) {
        return Err(MISSING);
    }
    v.list(Page {
        filter: &json!({"domain_ref":domain}),
        cutoff: &v.now().await?,
        anchor: None,
        position: None,
        profile: Some(id),
        previous,
        limit: 1,
    })
    .await?
    .pop()
    .ok_or(MISSING)
}
async fn detail(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Query(q): Query<Params>,
) -> Reply {
    ok(lookup(
        &v,
        id,
        parse_id(&q, "evaluation_ref")?,
        parse_id(&q, "domain_ref")?,
    )
    .await?)
}
async fn image(
    State(state): State<LocalWebState>,
    Extension(v): Extension<Viewer>,
    Path((p, i)): Path<(Uuid, Uuid)>,
) -> Reply {
    deliver_image(state, v, p, Some(i)).await
}
async fn cover(
    State(state): State<LocalWebState>,
    Extension(v): Extension<Viewer>,
    Path(p): Path<Uuid>,
) -> Reply {
    deliver_image(state, v, p, None).await
}
async fn deliver_image(state: LocalWebState, v: Viewer, p: Uuid, image: Option<Uuid>) -> Reply {
    let (i, sha256) = v.image(p, image).await?.ok_or(MISSING)?;
    Ok(deliver(
        state,
        QualifiedAssetRequest::Materialization {
            materialization_ref: i,
            sha256,
        },
    )
    .await)
}
async fn bookmark(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>, method: Method) -> Reply {
    let desired = method == Method::PUT;
    if desired {
        lookup(&v, id, None, None).await?;
    }
    ok(v.bookmark(id, desired).await?)
}
async fn nominate(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(payload): Json<Value>,
) -> Reply {
    let item = lookup(&v, id, None, None).await?;
    if item["source_kind"] != "external_material" {
        return Err(DENIED);
    }
    let version = payload["evaluation_ref"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or(INVALID)?;
    if payload
        .get("note")
        .is_some_and(|n| !n.is_null() && !n.is_string())
    {
        return Err(INVALID);
    }
    let request = v
        .nominate(id, version, payload["note"].as_str().map(String::from))
        .await?
        .ok_or(STALE)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"request_ref":request,"status":"pending","message":"已登记，精研开放后处理"})),
    )
        .into_response())
}
async fn cancel(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    ok(v.cancel(id).await?.ok_or(MISSING)?)
}
async fn recompute(Extension(v): Extension<Viewer>, Json(input): Json<Value>) -> Reply {
    admin(&v)?;
    let domain = input
        .get("domain_ref")
        .filter(|x| !x.is_null())
        .map(|x| serde_json::from_value(x.clone()).map_err(|_| INVALID))
        .transpose()?;
    if domain.is_some_and(|d| !v.domains.contains(&d)) {
        return Err(MISSING);
    }
    if !input.is_object()
        || input
            .get("rule_version")
            .is_some_and(|v| v.as_str().is_none_or(|s| s.trim().is_empty()))
        || (input.get("resume_run_ref").is_some()
            && input
                .as_object()
                .unwrap()
                .keys()
                .any(|k| !matches!(k.as_str(), "resume_run_ref" | "domain_ref")))
        || input
            .get("mode")
            .zip(input.get("preview"))
            .is_some_and(|(mode, preview)| (mode == "preview") != (preview == true))
        || input
            .get("mode")
            .is_some_and(|m| !matches!(m.as_str(), Some("preview" | "full")))
        || input.get("preview").is_some_and(|p| !p.is_boolean())
    {
        return Err(INVALID);
    }
    if let Some(config) = input.get("config") {
        let r: Rules = serde_json::from_value(config.clone()).map_err(|_| INVALID)?;
        if domain.is_none()
            || !r.valid()
            || input["rule_version"].as_str().is_none_or(str::is_empty)
        {
            return Err(INVALID);
        }
    }
    let id = v.recompute(&input, domain).await?.ok_or(INVALID)?;
    Ok((StatusCode::ACCEPTED, Json(json!({"run_ref":id}))).into_response())
}
async fn run(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    admin(&v)?;
    ok(v.run(id).await?.ok_or(MISSING)?)
}
async fn plans(Extension(v): Extension<Viewer>, Query(q): Query<Params>) -> Reply {
    admin(&v)?;
    if q.get("due")
        .is_some_and(|x| !matches!(x.as_str(), "true" | "false"))
        || q.get("status").is_some_and(|x| {
            !matches!(
                x.as_str(),
                "scheduled"
                    | "blocked"
                    | "queued"
                    | "running"
                    | "satisfied"
                    | "exhausted"
                    | "partial"
                    | "retry_wait"
                    | "failed"
                    | "cancelled"
            )
        })
    {
        return Err(INVALID);
    }
    ok(v.plans(
        parse_id(&q, "domain_ref")?,
        q.get("status").map(String::as_str),
        parse_id(&q, "content_public_ref")?,
        q.get("due").is_some_and(|s| s == "true"),
    )
    .await?)
}
async fn retry(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    admin(&v)?;
    let next = v.retry(id).await?.ok_or(STALE)?;
    ok(json!({"plan_ref":id,"status":"scheduled","next_attempt_at":next}))
}
