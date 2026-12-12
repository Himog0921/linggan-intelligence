//! Replay only admitted assignment windows whose original source is still qualified.
use super::{
    ENCODING_VERSION, Outcome, Selection, ShadowError, catalog::Catalog, ranking::Candidate,
};
use crate::{
    ai_foundation::{
        store::FoundationError, topic_comment_source, topic_research,
        topic_research_packet::assignment_unit,
    },
    pi_adapter::WEMM_REVISION,
    research_text::content_hash,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

pub(super) async fn counts(
    tx: &mut Transaction<'_, Postgres>,
    selection: &Selection,
) -> Result<(i64, i64, i64), ShadowError> {
    Ok(sqlx::query_as(concat!(
        "SELECT count(*) FILTER(WHERE shadow.outcome IS NULL),
                count(*) FILTER(WHERE shadow.outcome='ranked'),
                count(*) FILTER(WHERE shadow.outcome<>'ranked') ",
        include_str!("completed_windows.sql"),
    ))
    .bind(selection.domain)
    .bind(WEMM_REVISION)
    .bind(ENCODING_VERSION)
    .bind(selection.since.as_deref())
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) struct Window {
    pub reference: Uuid,
    invocation: Uuid,
    versions: Value,
    dispatch: Value,
    official: Value,
    source_kind: String,
}

pub(super) async fn pending(
    tx: &mut Transaction<'_, Postgres>,
    selection: &Selection,
) -> Result<Vec<Window>, ShadowError> {
    let rows: Vec<(Uuid, Uuid, Value, Value, Value, String)> = sqlx::query_as(concat!(
        "SELECT w.window_ref,r.invocation_ref,u.catalog_versions,d.context,r.core_json,u.source_kind ",
        include_str!("completed_windows.sql"),
        " AND shadow.outcome IS NULL ORDER BY r.created_at,w.window_ref LIMIT $5",
    ))
        .bind(selection.domain)
        .bind(WEMM_REVISION)
        .bind(ENCODING_VERSION)
        .bind(selection.since.as_deref())
        .bind(i64::from(selection.max_windows))
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows
        .into_iter()
        .map(
            |(reference, invocation, versions, dispatch, official, source_kind)| Window {
                reference,
                invocation,
                versions,
                dispatch,
                official,
                source_kind,
            },
        )
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct QuerySignal {
    pub statement: String,
    discussion_index: usize,
    unit_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedSignal {
    unit_id: String,
    status: String,
    assignments: Vec<Candidate>,
}

pub(super) struct Signal {
    pub statement: String,
    pub index: usize,
    pub recorded_status: Option<String>,
    pub recorded_match: Option<Candidate>,
}

pub(super) enum Preparation {
    Eligible(Vec<Signal>),
    Withheld(Outcome),
}

pub(super) async fn still_eligible(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
) -> Result<bool, ShadowError> {
    match topic_research::frozen_in(tx, window).await {
        Ok(_) => Ok(true),
        Err(FoundationError::Database(error)) => Err(error.into()),
        Err(_) => Ok(false),
    }
}

pub(super) async fn prepare(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    window: &Window,
    catalog: &Catalog,
) -> Result<Preparation, ShadowError> {
    let withheld = |reason| Ok(Preparation::Withheld(reason));
    if window.versions != catalog.versions {
        return withheld(Outcome::CatalogChanged);
    }
    if window.dispatch["contract"] != assignment_unit::CONTRACT
        || topic_comment_source::catalog_versions(&window.dispatch["candidates"]) != window.versions
    {
        return withheld(Outcome::SourceChanged);
    }
    let expected_window = json!(window.reference);
    let Some(context) = window.dispatch["sources"]
        .as_array()
        .and_then(|sources| {
            sources
                .iter()
                .find(|candidate| candidate["windowRef"] == expected_window)
        })
        .map(|source| &source["context"])
    else {
        return withheld(Outcome::SourceChanged);
    };
    let input = match topic_research::frozen_in(tx, window.reference).await {
        Ok(input) => input,
        Err(FoundationError::Database(error)) => return Err(error.into()),
        Err(_) => return withheld(Outcome::SourceUnavailable),
    };
    if input.domain["domainRef"] != json!(domain)
        || topic_comment_source::is_comment(&input) != (window.source_kind == "comment")
    {
        return withheld(Outcome::SourceChanged);
    }
    let packet =
        match assignment_unit::source_packet(tx, window.reference, &input, &catalog.raw).await {
            Ok(packet) => packet,
            Err(FoundationError::Database(error)) => return Err(error.into()),
            Err(_) => return withheld(Outcome::SourceChanged),
        };
    if packet.context["unitIds"] != context["unitIds"] {
        return withheld(Outcome::SourceChanged);
    }
    let Ok(queries) =
        serde_json::from_value::<Vec<QuerySignal>>(packet.payload["input"]["units"].clone())
    else {
        return withheld(Outcome::SourceChanged);
    };
    let Ok(official) =
        serde_json::from_value::<Vec<RecordedSignal>>(window.official["units"].clone())
    else {
        return withheld(Outcome::SourceChanged);
    };
    if queries.is_empty() || queries.iter().any(|row| row.statement.trim().is_empty()) {
        return withheld(Outcome::SourceChanged);
    }
    let mut recorded: HashMap<_, _> = official
        .into_iter()
        .map(|row| (row.unit_id.clone(), row))
        .collect();
    let signals = queries
        .into_iter()
        .map(|row| {
            let official = recorded.remove(&row.unit_id);
            let matched = official.as_ref().and_then(|r| {
                (r.status == "matched")
                    .then(|| r.assignments.first().copied())
                    .flatten()
            });
            Signal {
                statement: row.statement,
                index: row.discussion_index,
                recorded_status: official.map(|r| r.status),
                recorded_match: matched,
            }
        })
        .collect();
    Ok(Preparation::Eligible(signals))
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    window: &Window,
    outcome: Outcome,
    rankings: Option<Value>,
) -> Result<usize, ShadowError> {
    let versions = window
        .versions
        .as_array()
        .ok_or(ShadowError::InvalidCatalog)?;
    let result = sqlx::query(
        "INSERT INTO linggan_topic_g4_shadow_result(
          window_ref,invocation_ref,model_revision,encoding_version,catalog_sha256,catalog_size,outcome,rankings)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING",
    )
    .bind(window.reference)
    .bind(window.invocation)
    .bind(WEMM_REVISION)
    .bind(ENCODING_VERSION)
    .bind(content_hash(&window.versions.to_string()))
    .bind(i32::try_from(versions.len()).map_err(|_| ShadowError::InvalidCatalog)?)
    .bind(outcome.as_str())
    .bind(rankings)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() as usize)
}

pub(super) async fn receipt(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    window: Uuid,
) -> Result<Value, ShadowError> {
    let raw: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'invocationRef',s.invocation_ref,'windowRef',s.window_ref,'sourceKind',u.source_kind,
            'modelRevision',s.model_revision,'encodingVersion',s.encoding_version,'outcome',s.outcome,
            'catalogHash',s.catalog_sha256,'catalogSize',s.catalog_size,'createdAt',s.created_at,
            'rankings',s.rankings)
         FROM linggan_topic_g4_shadow_result s
         JOIN linggan_topic_assignment_unit_window w USING(window_ref)
         JOIN linggan_topic_assignment_unit u USING(unit_ref)
         WHERE u.domain_ref=$1 AND s.window_ref=$2 AND s.model_revision=$3 AND s.encoding_version=$4",
    )
    .bind(domain).bind(window).bind(WEMM_REVISION).bind(ENCODING_VERSION)
    .fetch_optional(&mut **tx).await?;
    let Some(mut receipt) = raw else {
        return Ok(json!({"windowRef":window,"outcome":"not_observed"}));
    };
    if receipt["outcome"] == "ranked" {
        if receipt["catalogHash"] != Catalog::read(tx, domain).await?.hash {
            receipt["outcome"] = json!(Outcome::CatalogChanged.as_str());
        } else if !still_eligible(tx, window).await? {
            receipt["outcome"] = json!(Outcome::SourceUnavailable.as_str());
        }
    }
    if receipt["outcome"] != "ranked" {
        receipt["rankings"] = Value::Null;
    }
    Ok(receipt)
}
