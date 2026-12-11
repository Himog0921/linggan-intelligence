use super::{
    Generation, POLICY_VERSION, ReadError, SAMPLE_SMALL, Tx, begin, generation, rules,
    week::decisions, week_meta,
};
use crate::opportunity::topic_pool::TopicPoolPolicy;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageQuery {
    pub cursor: Option<String>,
    pub limit: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Scope {
    #[default]
    All,
    Recent,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    Likes,
    Newest,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentQuery {
    #[serde(default)]
    scope: Scope,
    #[serde(default)]
    sort: Sort,
    pub cursor: Option<String>,
    pub limit: Option<u16>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Listing {
    Comments { scope: Scope, sort: Sort },
    Works,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    domain: Uuid,
    requested: Uuid,
    problem: Uuid,
    snapshot: Uuid,
    listing: Listing,
    offset: i64,
}

struct PagePosition {
    context: Cursor,
    limit: i64,
    restarted: bool,
}

impl PagePosition {
    fn read(
        mut context: Cursor,
        limit: Option<u16>,
        token: Option<&str>,
    ) -> Result<Self, ReadError> {
        let limit = limit.unwrap_or(10);
        if !(1..=50).contains(&limit) {
            return Err(ReadError::Query);
        }
        let mut restarted = false;
        if let Some(token) = token {
            let raw = URL_SAFE_NO_PAD
                .decode(token)
                .map_err(|_| ReadError::Cursor)?;
            let prior: Cursor = serde_json::from_slice(&raw).map_err(|_| ReadError::Cursor)?;
            if prior.domain != context.domain
                || prior.requested != context.requested
                || prior.listing != context.listing
                || prior.offset <= 0
            {
                return Err(ReadError::Cursor);
            }
            restarted = prior.snapshot != context.snapshot || prior.problem != context.problem;
            if !restarted {
                context.offset = prior.offset;
            }
        }
        Ok(Self {
            context,
            limit: i64::from(limit),
            restarted,
        })
    }

    fn response(mut self, items: Value, total: i64, as_of: &str) -> Result<Value, ReadError> {
        self.context.offset = self
            .context
            .offset
            .checked_add(self.limit)
            .ok_or(ReadError::Cursor)?;
        let has_more = self.context.offset < total;
        let next = if has_more {
            Some(URL_SAFE_NO_PAD.encode(serde_json::to_vec(&self.context)?))
        } else {
            None
        };
        Ok(json!({"items":items,"total":total,"page":{
            "limit":self.limit,"hasMore":has_more,"nextCursor":next,"asOf":as_of,"restarted":self.restarted
        }}))
    }
}

async fn problem(
    tx: &mut Tx<'_>,
    domain: Uuid,
    requested: Uuid,
) -> Result<(Uuid, String), ReadError> {
    let row = sqlx::query_as(
        "SELECT current.problem_ref, current.label
         FROM linggan_comment_problem_resolution r
         JOIN linggan_comment_problem_definition current ON current.problem_ref=r.current_ref
         WHERE r.problem_ref=$2 AND current.domain_ref=$1 AND current.origin_invocation_ref IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source w
                           WHERE w.problem_ref IN (r.problem_ref,r.current_ref))",
    ).bind(domain).bind(requested).fetch_optional(&mut **tx).await?;
    row.ok_or(ReadError::Problem)
}

async fn problem_generation(
    tx: &mut Tx<'_>,
    domain: Uuid,
    problem: Uuid,
) -> Result<Generation, ReadError> {
    let generation = generation(tx, domain).await?.ok_or(ReadError::Snapshot)?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_opportunity_v2_snapshot
           WHERE domain_ref=$1 AND problem_ref=$2 AND snapshot_ref=$3)",
    )
    .bind(domain)
    .bind(problem)
    .bind(generation.id)
    .fetch_one(&mut **tx)
    .await?;
    if !exists {
        return Err(ReadError::Problem);
    }
    Ok(generation)
}

pub async fn read_comments(
    db: &Database,
    domain: Uuid,
    requested: Uuid,
    query: &CommentQuery,
) -> Result<Value, ReadError> {
    read_evidence(
        db,
        domain,
        requested,
        Listing::Comments {
            scope: query.scope,
            sort: query.sort,
        },
        query.limit,
        query.cursor.as_deref(),
    )
    .await
}

pub async fn read_works(
    db: &Database,
    domain: Uuid,
    requested: Uuid,
    query: &PageQuery,
) -> Result<Value, ReadError> {
    read_evidence(
        db,
        domain,
        requested,
        Listing::Works,
        query.limit,
        query.cursor.as_deref(),
    )
    .await
}

async fn read_evidence(
    db: &Database,
    domain: Uuid,
    requested: Uuid,
    listing: Listing,
    limit: Option<u16>,
    token: Option<&str>,
) -> Result<Value, ReadError> {
    if limit.is_some_and(|limit| !(1..=50).contains(&limit)) {
        return Err(ReadError::Query);
    }
    let (mut tx, _) = begin(db, domain).await?;
    let (problem, _) = problem(&mut tx, domain, requested).await?;
    let generation = problem_generation(&mut tx, domain, problem).await?;
    let cursor = Cursor {
        domain,
        requested,
        problem,
        snapshot: generation.id,
        listing,
        offset: 0,
    };
    let page = PagePosition::read(cursor, limit, token)?;
    let (items, total): (Value, i64) = match listing {
        Listing::Comments { scope, sort } => {
            sqlx::query_as(include_str!("comments.sql"))
                .bind(domain)
                .bind(problem)
                .bind(generation.id)
                .bind(&generation.as_of)
                .bind(page.limit)
                .bind(page.context.offset)
                .bind(scope == Scope::Recent)
                .bind(sort == Sort::Likes)
                .fetch_one(&mut *tx)
                .await?
        }
        Listing::Works => {
            sqlx::query_as(include_str!("works.sql"))
                .bind(domain)
                .bind(problem)
                .bind(generation.id)
                .bind(&generation.as_of)
                .bind(page.limit)
                .bind(page.context.offset)
                .fetch_one(&mut *tx)
                .await?
        }
    };
    let mut response = page.response(items, total, &generation.as_of)?;
    if problem != requested {
        response["redirectedFrom"] = json!(requested);
    }
    Ok(response)
}

pub async fn read_detail(
    db: &Database,
    domain: Uuid,
    requested: Uuid,
    requested_week: &str,
) -> Result<Value, ReadError> {
    read_detail_for(db, domain, requested, requested_week, None).await
}

pub async fn read_detail_for(
    db: &Database,
    domain: Uuid,
    requested: Uuid,
    requested_week: &str,
    viewer: Option<Uuid>,
) -> Result<Value, ReadError> {
    let (mut tx, _) = begin(db, domain).await?;
    let week = week_meta(&mut tx, requested_week).await?;
    let date = week["week"].as_str().ok_or(ReadError::Week)?;
    let (problem, label) = problem(&mut tx, domain, requested).await?;
    let generation = problem_generation(&mut tx, domain, problem).await?;
    let active_policy = TopicPoolPolicy::load_in(&mut tx, domain).await?;
    let row = sqlx::query(include_str!("detail.sql"))
        .bind(domain)
        .bind(problem)
        .bind(generation.id)
        .bind(&generation.as_of)
        .bind(date)
        .bind(active_policy.weekly_quota)
        .bind(POLICY_VERSION)
        .bind(SAMPLE_SMALL)
        .fetch_one(&mut *tx)
        .await?;
    let choices = decisions(
        &mut tx,
        domain,
        date,
        Some(problem),
        week["isCurrent"] == true,
        None,
        viewer,
    )
    .await?;
    let pick = choices["picks"].as_array().and_then(|picks| picks.first());
    Ok(json!({
        "problemRef":problem,"redirectedFrom":(problem!=requested).then_some(requested),"problem":label,"week":date,
        "rules":rules(row.try_get::<&str,_>("policy_version")?,row.try_get("quota")?,&active_policy),
        "data":{"snapshotRef":generation.id,"asOf":generation.as_of},
        "readouts":row.try_get::<Value,_>("readouts")?,
        "kind":row.try_get::<Option<&str>,_>("kind")?,"sampleSmall":row.try_get::<Option<bool>,_>("sample_small")?,
        "pick":pick,"why":row.try_get::<Value,_>("why")?,
        "voices":row.try_get::<Value,_>("voices")?,"angles":[],
        "existing":{"external":null,"own":null},"history":row.try_get::<Value,_>("history")?
    }))
}
