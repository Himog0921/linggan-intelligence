use super::{DENIED, INVALID, MISSING, Reply, STALE, Viewer, ok};
use axum::{
    Extension,
    extract::{Path, Query},
};
use linggan_intelligence::insights::research::materials;
use linggan_intelligence::insights::research::read::{self, ReadError};
use serde::Deserialize;
use uuid::Uuid;

impl From<ReadError> for super::Failure {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::NotVisible => MISSING,
            ReadError::Invalid => INVALID,
            ReadError::Forbidden => DENIED,
            ReadError::VersionChanged | ReadError::WritingVersionChanged { .. } => STALE,
            ReadError::InvalidMaterialBinding { .. } => INVALID,
            ReadError::Database(error) => error.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BriefQuery {
    evaluation_ref: Option<Uuid>,
}

pub(super) async fn brief(
    Extension(viewer): Extension<Viewer>,
    Path(profile): Path<Uuid>,
    Query(params): Query<BriefQuery>,
) -> Reply {
    let value = read::brief(&viewer, profile, params.evaluation_ref).await?;
    response(value)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EvidenceQuery {
    brief_revision: String,
}

pub(super) async fn evidence(
    Extension(viewer): Extension<Viewer>,
    Path((profile, evidence)): Path<(Uuid, Uuid)>,
    Query(params): Query<EvidenceQuery>,
) -> Reply {
    if !valid_revision(&params.brief_revision) {
        return Err(INVALID);
    }
    let value = read::evidence(&viewer, profile, evidence, &params.brief_revision).await?;
    response(value)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    revision_ref: Uuid,
}

pub(super) async fn materials(
    Extension(viewer): Extension<Viewer>,
    Query(params): Query<materials::Search>,
) -> Reply {
    if !params.valid() {
        return Err(INVALID);
    }
    response(materials::list(&viewer, &params).await?)
}

pub(super) async fn material(
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Query(params): Query<Revision>,
) -> Reply {
    response(materials::material(&viewer, id, params.revision_ref, None).await?)
}

pub(super) async fn bookmark(
    method: axum::http::Method,
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Query(params): Query<Revision>,
) -> Reply {
    response(
        materials::material(
            &viewer,
            id,
            params.revision_ref,
            Some(method == axum::http::Method::PUT),
        )
        .await?,
    )
}

pub(super) fn response(value: serde_json::Value) -> Reply {
    let mut response = ok(value)?;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

fn valid_revision(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_opaque_brief_digest_format() {
        assert!(valid_revision(&"a1".repeat(32)));
        assert!(!valid_revision(&"A1".repeat(32)));
        assert!(!valid_revision(&"a1".repeat(31)));
        assert!(!valid_revision(&"哈哈".repeat(32)));
    }
}
