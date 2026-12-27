//! The authenticated insights router supplies the member and their permitted domains.
use super::{research::response, *};
use linggan_intelligence::insights::research::{composition, review, topics};

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route(
            "/api/insights/domains/{id}/research-policy",
            get(policy).put(update_policy),
        )
        .route("/api/insights/materials/{id}/topics", post(confirm))
        .route("/api/insights/topics", get(list_topics))
        .route("/api/insights/topics/{id}", get(topic))
        .route("/api/insights/topics/{id}/evidence", get(topic))
        .route("/api/insights/topics/{id}/bookmark", put(save).delete(save))
        .route("/api/insights/topics/{id}/feedback", post(feedback))
        .route("/api/insights/topics/{id}/questions", post(propose))
        .route("/api/insights/questions/{id}/coverage", get(coverage))
        .route("/api/insights/questions/{id}/observations", post(observe))
        .route("/api/insights/questions/{id}/decisions", post(decide))
        .route("/api/insights/selections/{id}", get(selection).put(replace))
        .route("/api/insights/selections/{id}/research", post(request))
}
async fn list_topics(Extension(v): Extension<Viewer>, Query(q): Query<topics::Search>) -> Reply {
    if !q.valid() {
        return Err(INVALID);
    }
    response(topics::list(&v, &q).await?)
}
async fn topic(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    response(review::detail(&v, id).await?)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    revision: String,
}
async fn save(
    method: Method,
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Query(q): Query<Version>,
) -> Reply {
    response(review::bookmark(&v, id, &q.revision, method == Method::PUT).await?)
}
async fn feedback(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<review::Feedback>,
) -> Reply {
    response(review::feedback(&v, id, body).await?)
}
async fn propose(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<review::Proposal>,
) -> Reply {
    response(review::propose(&v, id, body).await?)
}
async fn coverage(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    response(review::coverage(&v, id).await?)
}
async fn observe(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<review::Observation>,
) -> Reply {
    response(review::observe(&v, id, body).await?)
}
async fn decide(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<review::Decision>,
) -> Reply {
    admin(&v)?;
    response(review::decide(&v, id, body).await?)
}
async fn selection(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    response(composition::get(&v, id).await?)
}
async fn replace(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<composition::Save>,
) -> Reply {
    response(composition::put(&v, id, &body).await?)
}
async fn request(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<composition::Request>,
) -> Reply {
    let mut result = response(composition::request(&v, id, &body).await?)?;
    *result.status_mut() = StatusCode::ACCEPTED;
    Ok(result)
}

async fn confirm(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<topics::Confirm>,
) -> Reply {
    admin(&v)?;
    response(topics::confirm(&v, id, &body).await?)
}
async fn policy(Extension(v): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    admin(&v)?;
    response(review::policy(&v, id, None).await?)
}
async fn update_policy(
    Extension(v): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(body): Json<review::PolicyUpdate>,
) -> Reply {
    admin(&v)?;
    response(review::policy(&v, id, Some(body)).await?)
}
