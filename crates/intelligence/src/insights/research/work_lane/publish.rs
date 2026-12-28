use crate::insights::research::{
    dispatch::Receipt,
    source,
    write::{self, Dependency, EvidenceCommand, Projection, RevisionCommand, WriteOutcome},
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction, types::Json};
use std::collections::BTreeSet;
use uuid::Uuid;

use super::{
    Input, METHOD, Need, SourceSpec, WorkJob, content_hash,
    context::{self, Frame},
    contract::{self, Disposition, Outcome, Output, Task},
};

pub(super) struct Published {
    pub state: &'static str,
    pub reason: &'static str,
    pub published: usize,
}

impl Published {
    fn terminal(state: &'static str, reason: &'static str) -> Self {
        Self {
            state,
            reason,
            published: 0,
        }
    }
}

pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need,
    input: &Input,
    job: &WorkJob,
    receipt: &Receipt,
) -> sqlx::Result<Published> {
    let Ok(result) =
        serde_json::from_value::<Output>(receipt.output.clone().unwrap_or(Value::Null))
    else {
        return Ok(Published::terminal("failed", "invalid_task_receipt"));
    };
    if !contract::text_valid(&result.reason, 500)
        || (result.outcome == Outcome::Tasks) == result.tasks.is_empty()
    {
        return Ok(Published::terminal("failed", "invalid_task_receipt"));
    }
    match result.outcome {
        Outcome::NoNew => return Ok(Published::terminal("no_new", "no_supported_new_task")),
        Outcome::Hold => return Ok(Published::terminal("held", "insufficient_task_evidence")),
        Outcome::Tasks => {}
    }

    let current_topics = context::current_topics(tx, need.domain, &job.topics).await?;
    let mut seen = BTreeSet::new();
    let mut held = 0;
    let mut rejected = 0;
    let mut published = 0;
    let mut drafts = result.tasks;
    drafts.sort_by_key(|draft| draft["disposition"] == "hold");
    for draft in drafts {
        let Ok(task) = serde_json::from_value::<Task>(draft) else {
            rejected += 1;
            continue;
        };
        if !task.valid() {
            rejected += 1;
            continue;
        }
        let Some((frame, topic)) = frame_for(tx, need.domain, job, &task, &current_topics).await?
        else {
            rejected += 1;
            continue;
        };
        let Some(sources) = cited_sources(tx, need, input, job, &task).await? else {
            rejected += 1;
            continue;
        };
        if !seen.insert(topic) {
            continue;
        }
        if let Some(revision) = publish(tx, need, job, topic, frame, &task, sources).await? {
            trace(tx, need, job, receipt, revision).await?;
            if task.disposition == Disposition::Hold {
                held += 1;
            } else {
                published += 1;
            }
        } else {
            rejected += 1;
        }
    }

    let (state, reason) = match (published, held, rejected) {
        (0, 0, count) if count > 0 => ("failed", "task_evidence_or_topic_unverified"),
        (_, _, count) if count > 0 => ("partial", "some_tasks_unverified"),
        (0, _, _) => ("held", "insufficient_task_evidence"),
        _ => ("published", "reader_tasks_published"),
    };
    Ok(Published {
        state,
        reason,
        published,
    })
}

async fn frame_for(
    conn: &mut PgConnection,
    domain: Uuid,
    job: &WorkJob,
    task: &Task,
    current: &[context::Topic],
) -> sqlx::Result<Option<(Frame, Uuid)>> {
    if let Some(alias) = task.match_id.as_deref() {
        let Some(approved) = context::match_alias(&job.topics, alias) else {
            return Ok(None);
        };
        return Ok(current
            .contains(approved)
            .then(|| (approved.frame.clone(), approved.topic_ref)));
    }
    let identity: Option<Uuid> = sqlx::query_scalar("SELECT insights_reading_task_topic($1,$2)")
        .bind(domain)
        .bind(Json(&task.frame))
        .fetch_one(conn)
        .await?;
    Ok(identity.map(|id| (task.frame.clone(), id)))
}

async fn cited_sources(
    conn: &mut PgConnection,
    need: &Need,
    input: &Input,
    job: &WorkJob,
    task: &Task,
) -> sqlx::Result<Option<Vec<SourceSpec>>> {
    let mut sources = Vec::new();
    for citation in &task.citations {
        let spec = job
            .basis
            .iter()
            .find(|basis| basis.kind == citation.id)
            .zip(input.material(&citation.id))
            .and_then(|(basis, text)| text.source(basis, &citation.quote, need.domain, need.work));
        let Some(spec) = spec else {
            return Ok(None);
        };
        if source::recheck(conn, &spec).await?.is_none() {
            return Ok(None);
        }
        sources.push(spec);
    }
    Ok(Some(sources))
}

async fn publish(
    conn: &mut PgConnection,
    need: &Need,
    job: &WorkJob,
    topic: Uuid,
    frame: Frame,
    task: &Task,
    sources: Vec<SourceSpec>,
) -> sqlx::Result<Option<Uuid>> {
    let mut refs = BTreeSet::new();
    for spec in sources {
        let key = content_hash(
            &json!([
                METHOD,
                "source",
                spec.source_domain_ref,
                spec.content_public_ref,
                spec.source_version,
                spec.locator,
            ])
            .to_string(),
        );
        let source = write::accept_evidence(
            conn,
            &EvidenceCommand {
                event_key: key,
                actor_ref: Uuid::nil(),
                source: spec,
                semantic_digest: None,
                occurred_at: None,
            },
            Some(need.change),
        )
        .await?;
        let Some(reference) = accepted(source) else {
            return Ok(None);
        };
        refs.insert(reference);
    }
    let business_key = format!("original-task:{}:{topic}", need.profile);
    let (object, previous, ordinal) = object(conn, need, &business_key).await?;
    let dependencies = refs
        .iter()
        .map(|reference| Dependency {
            fragment_key: "task".into(),
            group_key: "original_text".into(),
            evidence_ref: Some(*reference),
            upstream_revision_ref: None,
            role: "support".into(),
            use_kind: "quote".into(),
        })
        .collect::<Vec<_>>();
    let payload = json!({
        "origin":"original",
        "reader":frame.reader,
        "scene":frame.scene,
        "decision":frame.decision,
        "answer_scope":frame.answer_scope,
        "disposition":task.disposition.as_str(),
        "reason":task.reason,
        "next_action":task.next_action,
        "next_check":task.next_check,
        "editorial_use":task.editorial_use,
        "limits":task.limits,
        "fragment_key":"task",
        "evidence_refs":refs,
        "fragments":[],
    });
    let outcome = write::work_task_revision(
        conn,
        &RevisionCommand {
            event_key: content_hash(
                &json!([
                    METHOD,
                    job.reference,
                    object,
                    previous,
                    payload,
                    dependencies
                ])
                .to_string(),
            ),
            actor_ref: Uuid::nil(),
            profile_ref: need.profile,
            object_ref: object,
            kind: "task".into(),
            business_key,
            previous_revision_ref: previous,
            method_version: METHOD.into(),
            schema_version: METHOD.into(),
            state: "ready".into(),
            reason_code: None,
            payload,
            origin: "computed".into(),
            projection: Some(Projection {
                slot: "task".into(),
                ordinal,
            }),
            dependencies,
        },
        need.change,
        job.reference,
        need.domain,
        need.work,
    )
    .await?;
    Ok(accepted(outcome))
}

async fn object(
    conn: &mut PgConnection,
    need: &Need,
    business_key: &str,
) -> sqlx::Result<(Uuid, Option<Uuid>, i32)> {
    let existing = sqlx::query_as::<_, (Uuid, Uuid, i32)>(
        "SELECT o.object_ref,r.revision_ref,i.ordinal
         FROM insights_research_object o JOIN insights_research_revision r USING(object_ref)
         JOIN insights_research_brief_item i ON i.object_ref=o.object_ref AND i.profile_ref=$2 AND i.slot='task'
         WHERE o.domain_ref=$1 AND o.kind='task' AND o.business_key=$3
         ORDER BY r.revision DESC LIMIT 1",
    )
    .bind(need.domain)
    .bind(need.profile)
    .bind(business_key)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((id, previous, ordinal)) = existing {
        return Ok((id, Some(previous), ordinal));
    }
    let ordinal = sqlx::query_scalar(
        "SELECT coalesce(max(ordinal),-1)+1 FROM insights_research_brief_item
         WHERE profile_ref=$1 AND slot='task'",
    )
    .bind(need.profile)
    .fetch_one(conn)
    .await?;
    Ok((Uuid::new_v4(), None, ordinal))
}

fn accepted(outcome: WriteOutcome) -> Option<Uuid> {
    match outcome {
        WriteOutcome::Accepted(reference)
        | WriteOutcome::Unchanged(reference)
        | WriteOutcome::Duplicate(Some(reference)) => Some(reference),
        _ => None,
    }
}

async fn trace(
    conn: &mut PgConnection,
    need: &Need,
    job: &WorkJob,
    receipt: &Receipt,
    revision: Uuid,
) -> sqlx::Result<()> {
    let binding: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_research_binding(need_ref,producer_kind,command_ref,supplier_request_ref,
            batch_ref,item_ref,method,input_fingerprint,disposition,accepted_result_ref)
         SELECT $1,'work_reader_task',$2,$2,$3,$4,$5,fingerprint,'produced',$2
         FROM insights_research_work_task_job WHERE job_ref=$2
         ON CONFLICT(need_ref,producer_kind,input_fingerprint)
         DO UPDATE SET accepted_result_ref=excluded.accepted_result_ref
         RETURNING binding_ref",
    )
    .bind(need.reference)
    .bind(job.reference)
    .bind(receipt.batch)
    .bind(receipt.item)
    .bind(METHOD)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO insights_research_provenance
            (revision_ref,fragment_key,binding_ref,result_ref,invocation_ref,relation)
         VALUES($1,'task',$2,$3,$4,'supports') ON CONFLICT DO NOTHING",
    )
    .bind(revision)
    .bind(binding)
    .bind(job.reference)
    .bind(receipt.invocation)
    .execute(conn)
    .await?;
    Ok(())
}
