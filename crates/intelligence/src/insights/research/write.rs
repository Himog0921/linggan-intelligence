//! Internal replay and review commands for the research append-only ledger.
#[path = "write_check.rs"]
mod check;
#[path = "write_reader.rs"]
mod reader;
#[path = "write_recheck.rs"]
mod recheck;
#[path = "write_worker.rs"]
mod worker;
pub(super) use reader::{reader_evidence, reader_revision};
pub(super) use worker::{fulfill_current, worker_evidence, worker_recheck, worker_revision};

pub use super::source::{SourceSpec, observation_version};
pub use recheck::{SourceChange, SourceChangeKind, SourceChangeOutcome, recheck_source};

use super::{scope, source};
use crate::research_text::content_hash;
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

type Result<T> = sqlx::Result<T>;

#[derive(Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Accepted(Uuid),
    Unchanged(Uuid),
    Duplicate(Option<Uuid>),
    Rejected(&'static str),
    Conflict,
}

pub struct PolicyCommand {
    pub event_key: String,
    pub domain_ref: Uuid,
    pub actor_ref: Uuid,
    pub previous_policy_ref: Option<Uuid>,
    pub purpose: String,
    pub read_enabled: bool,
    pub dispatch_enabled: bool,
    pub reason: String,
}

pub struct EvidenceCommand {
    pub event_key: String,
    pub actor_ref: Uuid,
    pub source: SourceSpec,
    pub semantic_digest: Option<String>,
    /// Source event time if the platform observation actually reported one.
    pub occurred_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Dependency {
    pub fragment_key: String,
    pub group_key: String,
    pub evidence_ref: Option<Uuid>,
    pub upstream_revision_ref: Option<Uuid>,
    pub role: String,
    pub use_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projection {
    pub slot: String,
    pub ordinal: i32,
}

pub struct RevisionCommand {
    pub event_key: String,
    pub actor_ref: Uuid,
    pub profile_ref: Uuid,
    pub object_ref: Uuid,
    pub kind: String,
    pub business_key: String,
    pub previous_revision_ref: Option<Uuid>,
    pub method_version: String,
    pub schema_version: String,
    pub state: String,
    pub reason_code: Option<String>,
    pub payload: Value,
    pub origin: String,
    pub projection: Option<Projection>,
    pub dependencies: Vec<Dependency>,
}

pub struct FulfillmentCommand {
    pub actor_ref: Uuid,
    pub request_ref: Uuid,
    pub component_key: String,
    pub revision_ref: Uuid,
    pub invocation_ref: Option<Uuid>,
    pub basis: String,
}

struct Event<'a> {
    key: &'a str,
    digest: String,
    domain: Uuid,
    profile: Option<Uuid>,
    target: Uuid,
    actor: Uuid,
    change_ref: Option<Uuid>,
}

impl Event<'_> {
    async fn seen(&self, conn: &mut PgConnection) -> Result<Option<WriteOutcome>> {
        let existing: Option<(String, Option<Uuid>)> = sqlx::query_as(
            "SELECT event_digest,after_ref FROM insights_research_event WHERE event_key=$1",
        )
        .bind(self.key)
        .fetch_optional(&mut *conn)
        .await?;
        let Some((digest, after)) = existing else {
            return Ok(None);
        };
        if digest == self.digest {
            return Ok(Some(WriteOutcome::Duplicate(after)));
        }
        let key = content_hash(&json!(["event_conflict", self.key, self.digest]).to_string());
        sqlx::query(
            "INSERT INTO insights_research_event(event_key,event_kind,event_digest,domain_ref,
             profile_ref,target_ref,actor_ref,reason_code,change_ref)
             VALUES($1,'rejected',$2,$3,$4,$5,$6,'event_key_conflict',$7) ON CONFLICT(event_key) DO NOTHING",
        )
        .bind(key)
        .bind(&self.digest)
        .bind(self.domain)
        .bind(self.profile)
        .bind(self.target)
        .bind(worker::member(self.actor))
        .bind(self.change_ref)
        .execute(conn)
        .await?;
        Ok(Some(WriteOutcome::Conflict))
    }

    async fn record(
        &self,
        conn: &mut PgConnection,
        kind: &str,
        before: Option<Uuid>,
        after: Option<Uuid>,
        reason: &str,
    ) -> Result<Uuid> {
        sqlx::query_scalar(
            "INSERT INTO insights_research_event(event_key,event_kind,event_digest,domain_ref,
             profile_ref,target_ref,before_ref,after_ref,actor_ref,reason_code,change_ref)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING event_ref",
        )
        .bind(self.key)
        .bind(kind)
        .bind(&self.digest)
        .bind(self.domain)
        .bind(self.profile)
        .bind(self.target)
        .bind(before)
        .bind(after)
        .bind(worker::member(self.actor))
        .bind(reason)
        .bind(self.change_ref)
        .fetch_one(conn)
        .await
    }
}

// Internal commands use an active administrator and serialize revisions in their domain.
pub(super) async fn lock_domain(
    conn: &mut PgConnection,
    actor: Uuid,
    domain: Uuid,
) -> Result<bool> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT d.domain_ref FROM observation_domain d
         JOIN linggan_ops_member m ON m.member_ref=$1 AND m.state='active' AND m.role='admin'
         WHERE d.domain_ref=$2 FOR UPDATE OF d",
    )
    .bind(actor)
    .bind(domain)
    .fetch_optional(conn)
    .await
    .map(|result| result.is_some())
}

async fn finish(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    event: &Event<'_>,
    before: Option<Uuid>,
    event_kind: &str,
    reason: &'static str,
    result: WriteOutcome,
) -> Result<WriteOutcome> {
    let result = record_outcome(&mut tx, event, before, event_kind, reason, result).await?;
    tx.commit().await?;
    Ok(result)
}

async fn record_outcome(
    conn: &mut PgConnection,
    event: &Event<'_>,
    before: Option<Uuid>,
    event_kind: &str,
    reason: &'static str,
    result: WriteOutcome,
) -> Result<WriteOutcome> {
    let after = match result {
        WriteOutcome::Accepted(reference) | WriteOutcome::Unchanged(reference) => Some(reference),
        _ => None,
    };
    event
        .record(conn, event_kind, before, after, reason)
        .await?;
    Ok(result)
}

pub async fn record_policy(db: &Database, command: &PolicyCommand) -> Result<WriteOutcome> {
    let mut tx = db.pool().begin().await?;
    if command.event_key.trim().is_empty()
        || !lock_domain(&mut tx, command.actor_ref, command.domain_ref).await?
    {
        return Ok(WriteOutcome::Rejected("invalid_actor_or_event"));
    }
    let event = Event {
        key: &command.event_key,
        digest: content_hash(
            &json!([
                "policy",
                command.actor_ref,
                command.domain_ref,
                command.previous_policy_ref,
                command.purpose,
                command.read_enabled,
                command.dispatch_enabled,
                command.reason
            ])
            .to_string(),
        ),
        domain: command.domain_ref,
        profile: None,
        target: command.domain_ref,
        actor: command.actor_ref,
        change_ref: None,
    };
    if let Some(result) = event.seen(&mut tx).await? {
        tx.commit().await?;
        return Ok(result);
    }
    let current: Option<(Uuid, i32, String, bool)> = sqlx::query_as(
        "SELECT policy_ref,revision,purpose,read_enabled FROM insights_research_policy_revision
         WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1",
    )
    .bind(command.domain_ref)
    .fetch_optional(&mut *tx)
    .await?;
    let previous = current.as_ref().map(|row| row.0);
    if previous != command.previous_policy_ref {
        return finish(
            tx,
            &event,
            previous,
            "rejected",
            "previous_policy_conflict",
            WriteOutcome::Conflict,
        )
        .await;
    }
    let active: bool =
        sqlx::query_scalar("SELECT status='active' FROM observation_domain WHERE domain_ref=$1")
            .bind(command.domain_ref)
            .fetch_one(&mut *tx)
            .await?;
    if command.dispatch_enabled
        || command.reason.trim().is_empty()
        || !matches!(
            command.purpose.as_str(),
            "operating" | "expression" | "disabled"
        )
        || command.read_enabled && (command.purpose == "disabled" || !active)
    {
        return finish(
            tx,
            &event,
            previous,
            "rejected",
            "invalid_policy",
            WriteOutcome::Rejected("invalid_policy"),
        )
        .await;
    }
    let revision = current.as_ref().map_or(1, |row| row.1 + 1);
    let reference = sqlx::query_scalar(
        "INSERT INTO insights_research_policy_revision(domain_ref,revision,purpose,read_enabled,actor_ref,reason)
         VALUES($1,$2,$3,$4,$5,$6) RETURNING policy_ref",
    )
    .bind(command.domain_ref)
    .bind(revision)
    .bind(&command.purpose)
    .bind(command.read_enabled)
    .bind(command.actor_ref)
    .bind(&command.reason)
    .fetch_one(&mut *tx)
    .await?;
    finish(
        tx,
        &event,
        previous,
        "policy_recorded",
        "policy_recorded",
        WriteOutcome::Accepted(reference),
    )
    .await
}

pub async fn register_evidence(db: &Database, command: &EvidenceCommand) -> Result<WriteOutcome> {
    register_evidence_from(db, command, None).await
}

async fn register_evidence_from(
    db: &Database,
    command: &EvidenceCommand,
    change_ref: Option<Uuid>,
) -> Result<WriteOutcome> {
    let mut tx = db.pool().begin().await?;
    let s = &command.source;
    if command.event_key.trim().is_empty()
        || !worker::authorize(
            &mut tx,
            command.actor_ref,
            s.source_domain_ref,
            s.content_public_ref,
            change_ref,
            false,
        )
        .await?
    {
        return Ok(WriteOutcome::Rejected("invalid_actor_or_event"));
    }
    let result = accept_evidence(&mut tx, command, change_ref).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn evidence_matches(
    conn: &mut PgConnection,
    evidence: Uuid,
    expected: &SourceSpec,
) -> Result<bool> {
    Ok(check::evidence_spec(conn, evidence).await?.as_ref() == Some(expected))
}

pub(super) async fn accept_evidence(
    conn: &mut PgConnection,
    command: &EvidenceCommand,
    change_ref: Option<Uuid>,
) -> Result<WriteOutcome> {
    let s = &command.source;
    let event = Event {
        key: &command.event_key,
        digest: content_hash(
            &json!([
                "source",
                command.actor_ref,
                s.source_domain_ref,
                s.content_public_ref,
                s.kind,
                s.stable_key,
                s.source_ref,
                s.source_version,
                s.raw_digest,
                s.locator,
                command.semantic_digest,
                command.occurred_at
            ])
            .to_string(),
        ),
        domain: s.source_domain_ref,
        profile: None,
        target: s.content_public_ref,
        actor: command.actor_ref,
        change_ref,
    };
    if let Some(result) = event.seen(conn).await? {
        return Ok(result);
    }
    let permitted = scope::source_scope(conn, s.source_domain_ref, s.content_public_ref)
        .await?
        .is_some_and(|scope| matches!(scope.purpose.as_deref(), Some("operating" | "expression")));
    let verified = if permitted {
        source::recheck(conn, s).await?
    } else {
        None
    };
    let Some(verified) = verified else {
        return record_outcome(
            conn,
            &event,
            None,
            "rejected",
            "source_unavailable",
            WriteOutcome::Rejected("source_unavailable"),
        )
        .await;
    };
    if let Some(reported) = &command.occurred_at
        && verified.occurred_at.as_ref() != Some(reported)
    {
        return record_outcome(
            conn,
            &event,
            None,
            "rejected",
            "source_time_unverified",
            WriteOutcome::Rejected("source_time_unverified"),
        )
        .await;
    }
    let locator_digest = content_hash(&s.locator.to_string());
    if let Some(reference) = equivalent_evidence(conn, command, &locator_digest).await? {
        return record_outcome(
            conn,
            &event,
            Some(reference),
            "source_unchanged",
            "same_effective_observation",
            WriteOutcome::Unchanged(reference),
        )
        .await;
    }
    store_evidence(conn, &event, command, &verified, &locator_digest).await
}

async fn equivalent_evidence(
    conn: &mut PgConnection,
    command: &EvidenceCommand,
    locator_digest: &str,
) -> Result<Option<Uuid>> {
    let s = &command.source;
    let equivalent: Vec<Uuid> = sqlx::query_scalar(
        "SELECT evidence_ref FROM insights_research_source_version WHERE source_domain_ref=$1
           AND content_public_ref=$2 AND kind=$3 AND stable_key=$4 AND raw_digest=$5
           AND locator_digest=$6 AND semantic_digest IS NOT DISTINCT FROM $7 AND source_version<>$8
         ORDER BY observed_at DESC,evidence_ref",
    )
    .bind(s.source_domain_ref)
    .bind(s.content_public_ref)
    .bind(&s.kind)
    .bind(&s.stable_key)
    .bind(&s.raw_digest)
    .bind(locator_digest)
    .bind(&command.semantic_digest)
    .bind(&s.source_version)
    .fetch_all(&mut *conn)
    .await?;
    for reference in equivalent {
        if check::withdrawals(conn, reference).await?.is_empty()
            && let Some(spec) = check::evidence_spec(conn, reference).await?
            && source::recheck(conn, &spec).await?.is_some()
        {
            return Ok(Some(reference));
        }
    }
    Ok(None)
}

async fn store_evidence(
    conn: &mut PgConnection,
    event: &Event<'_>,
    command: &EvidenceCommand,
    verified: &source::VerifiedSource,
    locator_digest: &str,
) -> Result<WriteOutcome> {
    let s = &command.source;
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO insights_research_source_version(source_domain_ref,content_public_ref,kind,stable_key,
            source_ref,source_version,raw_digest,semantic_digest,locator,locator_digest,observed_at,occurred_at)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::text::timestamptz,$12::text::timestamptz)
         ON CONFLICT(source_domain_ref,content_public_ref,kind,stable_key,source_version,locator_digest)
         DO NOTHING RETURNING evidence_ref",
    )
    .bind(s.source_domain_ref)
    .bind(s.content_public_ref)
    .bind(&s.kind)
    .bind(&s.stable_key)
    .bind(s.source_ref)
    .bind(&s.source_version)
    .bind(&s.raw_digest)
    .bind(&command.semantic_digest)
    .bind(&s.locator)
    .bind(locator_digest)
    .bind(&verified.observed_at)
    .bind(&verified.occurred_at)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(reference) = inserted {
        return record_outcome(
            conn,
            event,
            None,
            "source_recorded",
            "source_verified",
            WriteOutcome::Accepted(reference),
        )
        .await;
    }
    let (reference, semantic): (Uuid, Option<String>) = sqlx::query_as(
        "SELECT evidence_ref,semantic_digest FROM insights_research_source_version WHERE
            source_domain_ref=$1 AND content_public_ref=$2 AND kind=$3 AND stable_key=$4
            AND source_version=$5 AND locator_digest=$6",
    )
    .bind(s.source_domain_ref)
    .bind(s.content_public_ref)
    .bind(&s.kind)
    .bind(&s.stable_key)
    .bind(&s.source_version)
    .bind(locator_digest)
    .fetch_one(&mut *conn)
    .await?;
    if semantic != command.semantic_digest {
        return record_outcome(
            conn,
            event,
            Some(reference),
            "rejected",
            "source_metadata_conflict",
            WriteOutcome::Conflict,
        )
        .await;
    }
    record_outcome(
        conn,
        event,
        Some(reference),
        "source_unchanged",
        "same_source_version",
        WriteOutcome::Unchanged(reference),
    )
    .await
}

pub async fn accept_revision(db: &Database, command: &RevisionCommand) -> Result<WriteOutcome> {
    accept_revision_from(db, command, None).await
}

async fn accept_revision_from(
    db: &Database,
    command: &RevisionCommand,
    change_ref: Option<Uuid>,
) -> Result<WriteOutcome> {
    let mut tx = db.pool().begin().await?;
    let result = accept_in(&mut tx, command, change_ref).await?;
    tx.commit().await?;
    Ok(result)
}

// Also used by Owner adjudication to persist the review and ledger version together.
pub(super) async fn accept_in(
    tx: &mut PgConnection,
    command: &RevisionCommand,
    change_ref: Option<Uuid>,
) -> Result<WriteOutcome> {
    let (domain, content): (Uuid, Uuid) = match sqlx::query_as(
        "SELECT domain_ref,subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$1 AND source_kind='external_material'",
    ).bind(command.profile_ref).fetch_optional(&mut *tx).await? {
        Some(profile) => profile,
        None => return Ok(WriteOutcome::Rejected("profile_unavailable")),
    };
    if command.event_key.trim().is_empty()
        || !worker::authorize(
            &mut *tx,
            command.actor_ref,
            domain,
            content,
            change_ref,
            false,
        )
        .await?
    {
        return Ok(WriteOutcome::Rejected("invalid_actor_or_event"));
    }
    apply_revision(tx, command, change_ref, domain, content).await
}

pub(super) async fn work_task_revision(
    conn: &mut PgConnection,
    command: &RevisionCommand,
    change: Uuid,
    job: Uuid,
    domain: Uuid,
    work: Uuid,
) -> Result<WriteOutcome> {
    let authorized: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT FROM insights_research_work_task_scope s
           JOIN insights_research_need n USING(domain_ref,profile_ref,work_ref,policy_revision)
           JOIN insights_research_work_task_job w ON w.need_ref=n.need_ref
           JOIN insights_research_dispatch_job j ON j.job_ref=w.job_ref
           JOIN linggan_ai_batch_item_control c ON c.item_ref=j.item_ref
           JOIN insights_research_dispatch_receipt r ON r.job_ref=j.job_ref AND r.invocation_ref=c.invocation_ref
           WHERE s.last_change=$1 AND s.profile_ref=$2 AND s.domain_ref=$3 AND s.work_ref=$4
             AND j.job_ref=$5 AND j.lane='work_l2' AND j.method=$6 AND r.state='returned')",
    )
    .bind(change)
    .bind(command.profile_ref)
    .bind(domain)
    .bind(work)
    .bind(job)
    .bind(super::work_lane::METHOD)
    .fetch_one(&mut *conn)
    .await?;
    if !authorized || command.schema_version != super::work_lane::METHOD {
        return Ok(WriteOutcome::Rejected("invalid_work_task_authority"));
    }
    apply_revision(conn, command, Some(change), domain, work).await
}

async fn apply_revision(
    conn: &mut PgConnection,
    command: &RevisionCommand,
    change_ref: Option<Uuid>,
    domain: Uuid,
    content: Uuid,
) -> Result<WriteOutcome> {
    if command.schema_version == super::work_lane::METHOD
        && (!command.actor_ref.is_nil()
            || command.kind != "task"
            || command.origin != "computed"
            || change_ref.is_none())
    {
        return Ok(WriteOutcome::Rejected("invalid_work_task_authority"));
    }
    let mut dependencies = command.dependencies.clone();
    dependencies.sort();
    let event = revision_event(command, domain, &dependencies, change_ref);
    if let Some(result) = event.seen(conn).await? {
        return Ok(result);
    }
    if let Some(reason) = check::shape(command, &dependencies) {
        return record_outcome(
            conn,
            &event,
            None,
            "rejected",
            reason,
            WriteOutcome::Rejected(reason),
        )
        .await;
    }

    if let Some(reason) = revision_target_conflict(conn, command, domain).await? {
        return record_outcome(
            conn,
            &event,
            None,
            "rejected",
            reason,
            WriteOutcome::Conflict,
        )
        .await;
    }
    verify_and_accept_revision(conn, &event, command, content, &dependencies).await
}

fn revision_event<'a>(
    command: &'a RevisionCommand,
    domain: Uuid,
    dependencies: &[Dependency],
    change_ref: Option<Uuid>,
) -> Event<'a> {
    Event {
        key: &command.event_key,
        digest: content_hash(
            &json!([
                "revision",
                command.actor_ref,
                command.profile_ref,
                command.object_ref,
                command.kind,
                command.business_key,
                command.previous_revision_ref,
                command.method_version,
                command.schema_version,
                command.state,
                command.reason_code,
                command.origin,
                command.payload,
                command.projection,
                dependencies
            ])
            .to_string(),
        ),
        domain,
        profile: Some(command.profile_ref),
        target: command.object_ref,
        actor: command.actor_ref,
        change_ref,
    }
}

async fn revision_target_conflict(
    conn: &mut PgConnection,
    command: &RevisionCommand,
    domain: Uuid,
) -> Result<Option<&'static str>> {
    let identity: Option<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT object_ref,domain_ref,kind,business_key FROM insights_research_object
         WHERE object_ref=$1 OR (domain_ref=$2 AND kind=$3 AND business_key=$4) FOR UPDATE",
    )
    .bind(command.object_ref)
    .bind(domain)
    .bind(&command.kind)
    .bind(&command.business_key)
    .fetch_optional(&mut *conn)
    .await?;
    if identity.is_some_and(|row| {
        row != (
            command.object_ref,
            domain,
            command.kind.clone(),
            command.business_key.clone(),
        )
    }) {
        return Ok(Some("object_identity_conflict"));
    }
    if check::projection_conflict(conn, command).await? {
        return Ok(Some("projection_conflict"));
    }
    Ok(None)
}

async fn verify_and_accept_revision(
    conn: &mut PgConnection,
    event: &Event<'_>,
    command: &RevisionCommand,
    content: Uuid,
    dependencies: &[Dependency],
) -> Result<WriteOutcome> {
    let current = head(conn, command.object_ref).await?;
    let previous = current.as_ref().map(|r| r.reference);
    if previous != command.previous_revision_ref {
        return record_outcome(
            conn,
            event,
            previous,
            "rejected",
            "previous_revision_conflict",
            WriteOutcome::Conflict,
        )
        .await;
    }
    if current
        .as_ref()
        .is_some_and(|current| matches!(current.state.as_str(), "ready" | "partial"))
        && matches!(command.state.as_str(), "waiting" | "failed")
    {
        return record_outcome(
            conn,
            event,
            previous,
            "rejected",
            "candidate_pending",
            WriteOutcome::Rejected("candidate_pending"),
        )
        .await;
    }
    let Some(target) = scope::source_scope(conn, event.domain, content).await? else {
        return record_outcome(
            conn,
            event,
            previous,
            "rejected",
            "profile_unavailable",
            WriteOutcome::Rejected("profile_unavailable"),
        )
        .await;
    };
    if let Some(reason) = check::verify(conn, command, event.domain, &target, dependencies).await? {
        return record_outcome(
            conn,
            event,
            previous,
            "rejected",
            reason,
            WriteOutcome::Rejected(reason),
        )
        .await;
    }
    if let Some(current) = current.as_ref()
        && check::equivalent(conn, command, current, dependencies).await?
    {
        return record_outcome(
            conn,
            event,
            previous,
            "revision_unchanged",
            "same_effective_input",
            WriteOutcome::Unchanged(current.reference),
        )
        .await;
    }

    store_revision(conn, event, command, current.as_ref(), dependencies).await
}

async fn store_revision(
    conn: &mut PgConnection,
    event: &Event<'_>,
    command: &RevisionCommand,
    current: Option<&Revision>,
    dependencies: &[Dependency],
) -> Result<WriteOutcome> {
    let previous = current.map(|r| r.reference);
    sqlx::query(
        "INSERT INTO insights_research_object(object_ref,domain_ref,kind,business_key) VALUES($1,$2,$3,$4)
         ON CONFLICT(object_ref) DO NOTHING",
    )
    .bind(command.object_ref).bind(event.domain).bind(&command.kind).bind(&command.business_key)
    .execute(&mut *conn).await?;
    let next = Revision {
        reference: Uuid::new_v4(),
        object: command.object_ref,
        number: current.map_or(1, |r| r.number + 1),
        method: command.method_version.clone(),
        schema: command.schema_version.clone(),
        state: command.state.clone(),
        reason: command.reason_code.clone(),
        payload: command.payload.clone(),
    };
    insert_revision(
        conn,
        &next,
        previous,
        &event.digest,
        &command.origin,
        command.actor_ref,
        dependencies,
    )
    .await?;
    update_projection(
        conn,
        command.profile_ref,
        &next,
        command.projection.as_ref(),
    )
    .await?;
    record_outcome(
        conn,
        event,
        previous,
        "revision_accepted",
        "declared_dependencies_verified",
        WriteOutcome::Accepted(next.reference),
    )
    .await
}

#[derive(Clone)]
struct Revision {
    reference: Uuid,
    object: Uuid,
    number: i32,
    method: String,
    schema: String,
    state: String,
    reason: Option<String>,
    payload: Value,
}

async fn head(conn: &mut PgConnection, object: Uuid) -> Result<Option<Revision>> {
    sqlx::query(
        "SELECT revision_ref,object_ref,revision,method_version,schema_version,state,reason_code,payload
         FROM insights_research_revision WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1",
    ).bind(object).fetch_optional(conn).await?.map(|row| {
        Ok(Revision {
            reference: row.try_get("revision_ref")?, object: row.try_get("object_ref")?,
            number: row.try_get("revision")?, method: row.try_get("method_version")?,
            schema: row.try_get("schema_version")?, state: row.try_get("state")?,
            reason: row.try_get("reason_code")?, payload: row.try_get("payload")?,
        })
    }).transpose()
}

async fn insert_revision(
    conn: &mut PgConnection,
    revision: &Revision,
    previous: Option<Uuid>,
    input: &str,
    origin: &str,
    actor: Uuid,
    dependencies: &[Dependency],
) -> Result<()> {
    sqlx::query(
        "INSERT INTO insights_research_revision(revision_ref,object_ref,revision,previous_revision_ref,input_key,
            method_version,schema_version,state,reason_code,payload,origin,actor_ref)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(revision.reference).bind(revision.object).bind(revision.number).bind(previous)
    .bind(input).bind(&revision.method).bind(&revision.schema).bind(&revision.state)
    .bind(&revision.reason).bind(&revision.payload).bind(origin).bind(worker::member(actor))
    .execute(&mut *conn).await?;
    for edge in dependencies {
        sqlx::query(
            "INSERT INTO insights_research_dependency(revision_ref,fragment_key,group_key,evidence_ref,
                upstream_revision_ref,role,use_kind) VALUES($1,$2,$3,$4,$5,$6,$7)",
        ).bind(revision.reference).bind(&edge.fragment_key).bind(&edge.group_key).bind(edge.evidence_ref)
        .bind(edge.upstream_revision_ref).bind(&edge.role).bind(&edge.use_kind)
        .execute(&mut *conn).await?;
    }
    Ok(())
}

async fn update_projection(
    conn: &mut PgConnection,
    profile: Uuid,
    revision: &Revision,
    projection: Option<&Projection>,
) -> Result<()> {
    if let Some(projection) = projection {
        sqlx::query(
            "INSERT INTO insights_research_brief_item(profile_ref,slot,object_ref,revision_ref,ordinal)
             VALUES($1,$2,$3,$4,$5) ON CONFLICT(profile_ref,slot,object_ref) DO UPDATE
             SET revision_ref=excluded.revision_ref,ordinal=excluded.ordinal,updated_at=scope_001_now()",
        ).bind(profile).bind(&projection.slot).bind(revision.object).bind(revision.reference)
         .bind(projection.ordinal).execute(conn).await?;
    }
    Ok(())
}

async fn edges(conn: &mut PgConnection, revision: Uuid) -> Result<Vec<Dependency>> {
    let mut dependencies: Vec<Dependency> = sqlx::query(
        "SELECT fragment_key,group_key,evidence_ref,upstream_revision_ref,role,use_kind
         FROM insights_research_dependency WHERE revision_ref=$1",
    )
    .bind(revision)
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|r| {
        Ok(Dependency {
            fragment_key: r.try_get("fragment_key")?,
            group_key: r.try_get("group_key")?,
            evidence_ref: r.try_get("evidence_ref")?,
            upstream_revision_ref: r.try_get("upstream_revision_ref")?,
            role: r.try_get("role")?,
            use_kind: r.try_get("use_kind")?,
        })
    })
    .collect::<Result<_>>()?;
    dependencies.sort();
    Ok(dependencies)
}

pub async fn link_fulfillment(db: &Database, command: &FulfillmentCommand) -> Result<WriteOutcome> {
    let mut tx = db.pool().begin().await?;
    let request: Option<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT p.domain_ref,p.subject_ref,p.profile_ref,r.member_ref,r.status
         FROM insights_research_request r JOIN insights_note_semantic_profile p USING(profile_ref)
         WHERE r.request_ref=$1 AND p.source_kind='external_material' FOR UPDATE OF r",
    )
    .bind(command.request_ref)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((domain, content, profile, member, status)) = request else {
        return Ok(WriteOutcome::Rejected("request_unavailable"));
    };
    if status != "pending"
        || !lock_domain(&mut tx, command.actor_ref, domain).await?
        || !matches!(command.basis.as_str(), "existing" | "shared" | "produced")
        || command.basis == "produced" && command.invocation_ref.is_none()
        || scope::authorized_domains(&mut tx, member, &[domain])
            .await?
            .is_empty()
    {
        return Ok(WriteOutcome::Rejected("request_unavailable"));
    }
    let Some(target) = scope::source_scope(&mut tx, domain, content).await? else {
        return Ok(WriteOutcome::Rejected("profile_unavailable"));
    };
    if target.purpose.as_deref() == Some("disabled")
        || !check::result_available(&mut tx, command, domain, profile, &target).await?
    {
        return Ok(WriteOutcome::Rejected("result_unavailable"));
    }
    if let Some(invocation) = command.invocation_ref {
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM linggan_model_invocation WHERE invocation_ref=$1
               AND budget_domain_ref=$2 AND state='succeeded' AND dispatch_state='started'
               AND result->>'insightsResearchRevisionRef'=$3)",
        )
        .bind(invocation)
        .bind(domain)
        .bind(command.revision_ref.to_string())
        .fetch_one(&mut *tx)
        .await?;
        if !valid {
            return Ok(WriteOutcome::Rejected("invocation_unavailable"));
        }
    }
    let inserted = sqlx::query(
        "INSERT INTO insights_research_fulfillment(request_ref,component_key,revision_ref,invocation_ref,basis)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
    ).bind(command.request_ref).bind(&command.component_key).bind(command.revision_ref)
    .bind(command.invocation_ref).bind(&command.basis).execute(&mut *tx).await?;
    let outcome = if inserted.rows_affected() == 1 {
        WriteOutcome::Accepted(command.revision_ref)
    } else {
        let old: (Option<Uuid>, String) = sqlx::query_as(
            "SELECT invocation_ref,basis FROM insights_research_fulfillment
             WHERE request_ref=$1 AND component_key=$2 AND revision_ref=$3",
        )
        .bind(command.request_ref)
        .bind(&command.component_key)
        .bind(command.revision_ref)
        .fetch_one(&mut *tx)
        .await?;
        if old == (command.invocation_ref, command.basis.clone()) {
            WriteOutcome::Duplicate(Some(command.revision_ref))
        } else {
            WriteOutcome::Conflict
        }
    };
    tx.commit().await?;
    Ok(outcome)
}
