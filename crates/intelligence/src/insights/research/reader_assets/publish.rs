use super::{
    discovery::{Observation, checked_observation, unique_span},
    *,
};
use crate::{
    ai_foundation::comment_understanding::{MAX_SIGNALS_PER_TARGET, RESULT_CONTRACT},
    comment_cleaning::{CLEANER_VERSION, CleanComment, clean},
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
use uuid::Uuid;

use super::super::{
    schedule::comment_legacy::with_offline_comment_receipt,
    source::{SourceSpec, observation_version},
    write::{self, Dependency, EvidenceCommand, RevisionCommand, WriteOutcome},
};

pub(in crate::insights::research) const MATERIAL_SCHEMA: &str = "insights-reader-material.v1";
pub(in crate::insights::research) const TASK_SCHEMA: &str = "insights-reader-task.v1";

#[derive(Default, Debug)]
pub(in crate::insights::research) struct Publication {
    pub materials: usize,
    pub tasks: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Receipt {
    pub binding: Uuid,
    pub result: Uuid,
    pub invocation: Uuid,
}

pub(super) struct Target {
    pub domain: Uuid,
    pub profile: Uuid,
    pub work: Uuid,
    pub key: String,
    pub source: Uuid,
    raw: String,
    cleaned: CleanComment,
    detail: Value,
    pub context: Option<String>,
    change: Option<Uuid>,
    unit: Uuid,
    unit_origin: String,
    discovery_unit: Option<Uuid>,
    discovery_origin: Option<String>,
    pub receipt: Option<Receipt>,
    need: Uuid,
}

pub(in crate::insights::research) async fn publish_in(
    tx: &mut Transaction<'_, Postgres>,
    need: Uuid,
) -> sqlx::Result<Publication> {
    publish_selected_in(tx, need, None, None).await
}

pub(in crate::insights::research) async fn publish_discovery_in(
    tx: &mut Transaction<'_, Postgres>,
    need: Uuid,
    review: Uuid,
    discovery: Uuid,
) -> sqlx::Result<Publication> {
    publish_selected_in(tx, need, Some(review), Some(discovery)).await
}

async fn publish_selected_in(
    tx: &mut Transaction<'_, Postgres>,
    need: Uuid,
    review: Option<Uuid>,
    discovery: Option<Uuid>,
) -> sqlx::Result<Publication> {
    let Some(row) = sqlx::query(with_offline_comment_receipt!("target.sql"))
        .bind(need)
        .bind(DISCOVERY_METHOD)
        .bind(CLEANER_VERSION)
        .bind(review)
        .bind(discovery)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(Publication::default());
    };
    if discovery.is_some() && row.try_get::<Option<Uuid>, _>("discovery_unit")? != discovery {
        return Ok(Publication::default());
    }
    let Some(mut target) = Target::from_row(&row, need)? else {
        return Ok(Publication::default());
    };
    let result: Value = row.try_get("result")?;
    if result["contract"] != RESULT_CONTRACT || result["outcome"] != "signals" {
        return Ok(Publication::default());
    }
    let Some(signals) = result["signals"]
        .as_array()
        .filter(|signals| !signals.is_empty() && signals.len() <= MAX_SIGNALS_PER_TARGET)
    else {
        return Ok(Publication::default());
    };
    let context = super::context::legacy_context(tx, &mut target).await?;

    let mut publication = Publication::default();
    let mut assets = Vec::new();
    for signal in signals {
        let Some(signal) = Signal::new(signal, &target) else {
            continue;
        };
        if let Some(asset) = target
            .material(
                tx,
                &signal.span,
                context.as_ref().map(|_| &signal),
                None,
                context.as_deref().unwrap_or_default(),
                target.unit,
            )
            .await?
        {
            publication.materials += 1;
            assets.push(asset);
        }
    }
    if let Some(unit) = target.discovery_unit
        && let Some(result) = row.try_get::<Option<Value>, _>("discovery_result")?
    {
        target
            .publish_discovery(tx, unit, &result, &mut assets, &mut publication)
            .await?;
    }
    Ok(publication)
}

struct Span {
    start: usize,
    end: usize,
    quote: String,
}

struct Signal<'a> {
    kind: &'a str,
    statement: &'a str,
    span: Span,
}

impl<'a> Signal<'a> {
    fn new(raw: &'a Value, target: &Target) -> Option<Self> {
        let kind = raw["kind"].as_str()?;
        let statement = raw["proposition"]
            .as_str()
            .filter(|text| !text.trim().is_empty() && !text.contains(['█', '�']))?;
        if raw["sourceRef"] != json!(target.source)
            || !matches!(
                kind,
                "problem"
                    | "need"
                    | "experience"
                    | "solution"
                    | "belief"
                    | "emotion"
                    | "context"
                    | "quote"
                    | "question"
            )
        {
            return None;
        }
        let start = usize::try_from(raw["evidenceSpan"]["start"].as_u64()?).ok()?;
        let end = usize::try_from(raw["evidenceSpan"]["end"].as_u64()?).ok()?;
        let cleaned: String = target
            .cleaned
            .text
            .chars()
            .zip(&target.cleaned.offsets)
            .filter(|(_, (from, to))| start <= *from && *to <= end)
            .map(|(scalar, _)| scalar)
            .collect();
        let (from, to, quote) = target.cleaned.resolve(&cleaned, &target.raw).ok()?;
        (usize::try_from(from).ok()? == start && usize::try_from(to).ok()? == end).then_some(Self {
            kind,
            statement,
            span: Span { start, end, quote },
        })
    }
}

#[derive(Clone, Copy)]
struct Asset {
    object: Uuid,
    evidence: Uuid,
    start: usize,
    end: usize,
}

impl Target {
    fn from_row(row: &sqlx::postgres::PgRow, need: Uuid) -> sqlx::Result<Option<Self>> {
        let raw: String = row.try_get("raw_text")?;
        let detail: Value = row.try_get("detail")?;
        let source: Uuid = row.try_get("source_ref")?;
        let current_source: Uuid = row.try_get("current_source_ref")?;
        let domain: Uuid = row.try_get("domain_ref")?;
        let raw_digest = content_hash(&raw);
        let cleaned = clean(&raw);
        if raw.contains(['█', '�'])
            || detail["raw_digest"] != raw_digest
            || detail["source_version"]
                != observation_version("comment", current_source, &raw_digest)
            || detail["research_text_digest"] != content_hash(&cleaned.text)
            || !matches!(cleaned.state.as_str(), "direct" | "context")
        {
            return Ok(None);
        }
        let context_basis: String = row.try_get("context_basis")?;
        let context = detail["context"]["version"].as_str().map(str::to_owned);
        if context.as_deref().unwrap_or_default() != context_basis {
            return Ok(None);
        }
        let receipt = row
            .try_get::<Option<Uuid>, _>("binding_ref")?
            .zip(row.try_get::<Option<Uuid>, _>("result_ref")?)
            .zip(row.try_get::<Option<Uuid>, _>("invocation_ref")?)
            .map(|((binding, result), invocation)| Receipt {
                binding,
                result,
                invocation,
            });
        Ok(Some(Target {
            domain,
            profile: row.try_get("profile_ref")?,
            work: row.try_get("work_ref")?,
            key: row.try_get("target_key")?,
            source,
            raw,
            cleaned,
            detail,
            context,
            change: row.try_get("last_change")?,
            unit: row.try_get("unit_ref")?,
            unit_origin: row.try_get("origin")?,
            discovery_unit: row.try_get("discovery_unit")?,
            discovery_origin: row.try_get("discovery_origin")?,
            receipt,
            need,
        }))
    }

    async fn publish_discovery(
        &self,
        tx: &mut PgConnection,
        unit: Uuid,
        result: &Value,
        assets: &mut Vec<Asset>,
        publication: &mut Publication,
    ) -> sqlx::Result<()> {
        for value in result["observations"].as_array().into_iter().flatten() {
            let Some(key) = value["materialKey"].as_str() else {
                continue;
            };
            let Some(observation) = checked_observation(
                value.clone(),
                &DiscoveryTarget {
                    key,
                    raw: &self.raw,
                    clean_state: &self.cleaned.state,
                },
            ) else {
                continue;
            };
            let Some((start, end)) = unique_span(&self.raw, &observation.quote) else {
                continue;
            };
            let span = Span {
                start,
                end,
                quote: observation.quote.clone(),
            };
            let existing = observation.task.as_ref().and_then(|_| {
                assets
                    .iter()
                    .find(|asset| asset.start == span.start && asset.end == span.end)
            });
            let asset = if let Some(asset) = existing {
                *asset
            } else {
                let Some(asset) = self
                    .material(tx, &span, None, Some(&observation), &[], unit)
                    .await?
                else {
                    continue;
                };
                publication.materials +=
                    usize::from(!assets.iter().any(|old| old.object == asset.object));
                assets.push(asset);
                asset
            };
            if let Some(task) = &observation.task
                && self
                    .task(tx, &asset, &span, task, &observation, unit)
                    .await?
            {
                publication.tasks += 1;
            }
        }
        Ok(())
    }

    async fn material(
        &self,
        conn: &mut PgConnection,
        span: &Span,
        signal: Option<&Signal<'_>>,
        discovery: Option<&Observation>,
        context: &[Uuid],
        unit: Uuid,
    ) -> sqlx::Result<Option<Asset>> {
        let quote_context = self
            .context
            .as_deref()
            .filter(|_| self.cleaned.state == "context");
        let Some(evidence) = self.evidence(conn, self.spec(span, quote_context)).await? else {
            return Ok(None);
        };
        let statement_evidence = if signal.is_some() && quote_context != self.context.as_deref() {
            self.evidence(conn, self.spec(span, self.context.as_deref()))
                .await?
        } else {
            Some(evidence)
        };
        let signal = signal.filter(|_| statement_evidence.is_some());
        let (observed_at, occurred_at): (String, Option<String>) = sqlx::query_as(
            "SELECT to_char(observed_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
                    to_char(occurred_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
             FROM insights_research_source_version WHERE evidence_ref=$1",
        )
        .bind(evidence)
        .fetch_one(&mut *conn)
        .await?;
        let signal_kind = signal.map(|signal| signal.kind);
        let kind = match signal_kind {
            Some("experience") => "experience",
            Some("need" | "problem" | "question") => "need",
            Some("context" | "solution" | "emotion" | "belief") => "scene",
            _ => "quote",
        };
        let (statement, claim_kind) = signal
            .map_or((span.quote.as_str(), "source_claim"), |signal| {
                (signal.statement, "reader_report")
            });
        let mut fragments = vec![fragment("quote", &span.quote, "source_claim")];
        let mut dependencies = vec![edge("quote", evidence, "support", "quote")];
        let statement_key = if let Some(id) = statement_evidence.filter(|_| signal.is_some()) {
            fragments.push(fragment("statement", statement, claim_kind));
            dependencies.push(edge("statement", evidence, "support", "fact"));
            if id != evidence {
                dependencies.push(edge("statement", id, "context", "context"));
            }
            dependencies.extend(
                context
                    .iter()
                    .map(|id| edge("statement", *id, "context", "context")),
            );
            "statement"
        } else {
            "quote"
        };
        let mut payload = json!({
            "target_key": self.key,
            "material_kind": kind,
            "signal_kind": signal_kind,
            "source_refs": [evidence],
            "statement": statement,
            "speaker_key": self.detail["speaker_key"],
            "participants": null,
            "event_key": null,
            "scene": if signal_kind == Some("context") { Some(statement) } else { None },
            "trigger": null,
            "action": if signal_kind == Some("solution") { Some(statement) } else { None },
            "condition": null,
            "outcome": null,
            "turn": null,
            "occurred_at": occurred_at,
            "observed_at": observed_at,
            "relation_state": "separate",
            "segments": [{
                "fragment_key": statement_key,
                "evidence_ref": evidence,
                "sequence": 1,
            }],
            "fragments": fragments,
        });
        if let Some(observation) = discovery.filter(|entry| entry.task.is_none()) {
            payload["limits"] = json!(observation.limits);
        }
        let identity = json!([span.start, span.end, span.quote, signal_kind, statement]);
        let outcome = self
            .revision(conn, "material", identity, payload, dependencies, unit)
            .await?;
        Ok(outcome.map(|(object, _)| Asset {
            object,
            evidence,
            start: span.start,
            end: span.end,
        }))
    }

    async fn task(
        &self,
        conn: &mut PgConnection,
        asset: &Asset,
        span: &Span,
        task: &super::discovery::Task,
        observation: &Observation,
        unit: Uuid,
    ) -> sqlx::Result<bool> {
        // Match only after extraction. A nearby decision is recorded for review,
        // and never substitutes its evidence or joins different readers' stories.
        let identity = json!([task.actor, task.situation, task.decision]);
        let business_key = self.business_key("task", &identity);
        let comparison = super::compare::task_comparison(conn, self, &business_key, task).await?;
        let disposition = if comparison == "existing" {
            "add_angle"
        } else {
            "propose"
        };
        let payload = json!({
            "target_key": self.key,
            "material_ref": asset.object,
            "origin": "independent",
            "reader": task.actor,
            "scene": task.situation,
            "decision": task.decision,
            "answer_scope": task.answer_boundary,
            "disposition": disposition,
            "next_action": task.next_action,
            "editorial_use": observation.editorial_use,
            "limits": observation.limits,
            "comparison": {"state":comparison},
            "fragment_key": "task",
            "fragments": [fragment("quote", &span.quote, "source_claim")],
            "evidence_refs": [asset.evidence],
        });
        let dependencies = vec![
            edge("task", asset.evidence, "support", "fact"),
            edge("quote", asset.evidence, "support", "quote"),
        ];
        Ok(self
            .revision(conn, "task", identity, payload, dependencies, unit)
            .await?
            .is_some())
    }

    fn spec(&self, span: &Span, context: Option<&str>) -> SourceSpec {
        let raw_digest = content_hash(&self.raw);
        SourceSpec {
            source_domain_ref: self.domain,
            content_public_ref: self.work,
            kind: "comment".into(),
            stable_key: self.key.clone(),
            source_ref: self.source,
            source_version: observation_version("comment", self.source, &raw_digest),
            raw_digest,
            locator: json!({
                "start": span.start,
                "end": span.end,
                "quote_digest": content_hash(&span.quote),
                "context_version": context,
            }),
        }
    }

    pub(super) async fn evidence(
        &self,
        conn: &mut PgConnection,
        spec: SourceSpec,
    ) -> sqlx::Result<Option<Uuid>> {
        let key = content_hash(
            &json!([
                "reader.source",
                spec.source_domain_ref,
                spec.content_public_ref,
                spec.kind,
                spec.stable_key,
                spec.source_version,
                spec.locator,
            ])
            .to_string(),
        );
        accepted(
            write::reader_evidence(
                conn,
                self.change,
                &EvidenceCommand {
                    event_key: key,
                    actor_ref: Uuid::nil(),
                    semantic_digest: None,
                    occurred_at: None,
                    source: spec,
                },
            )
            .await?,
        )
    }

    fn business_key(&self, kind: &str, identity: &Value) -> String {
        let hash = content_hash(&json!([self.work, self.key, kind, identity]).to_string());
        format!("reader:{hash}")
    }

    async fn revision_provenance(
        &self,
        conn: &mut PgConnection,
        unit: Uuid,
    ) -> sqlx::Result<(&'static str, &'static str, Option<Receipt>)> {
        let discovery = Some(unit) == self.discovery_unit;
        let (method, unit_origin) = if discovery {
            (
                DISCOVERY_METHOD,
                self.discovery_origin.as_deref().unwrap_or_default(),
            )
        } else {
            ("comment-understanding.v1", self.unit_origin.as_str())
        };
        let (origin, receipt) = match unit_origin {
            "production" => (
                "computed",
                super::dispatch_receipt::bind_in(conn, self.need, unit).await?,
            ),
            "legacy" => ("imported", self.receipt),
            "codex_session" => ("computed", None),
            _ => ("fixture", None),
        };
        Ok((method, origin, receipt))
    }

    async fn revision(
        &self,
        conn: &mut PgConnection,
        kind: &str,
        identity: Value,
        mut payload: Value,
        dependencies: Vec<Dependency>,
        unit: Uuid,
    ) -> sqlx::Result<Option<(Uuid, Uuid)>> {
        let (method, origin, receipt) = self.revision_provenance(conn, unit).await?;
        payload["need_ref"] = json!(self.need);
        payload["research_unit_ref"] = json!(unit);
        if unit == self.unit
            && let Some(offline) = self.detail["legacy"].get("offline_provenance")
        {
            payload["offline_provenance"] = offline.clone();
        }
        let business_key = self.business_key(kind, &identity);
        let current: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT o.object_ref,r.revision_ref,
                    (r.state='ready' AND r.payload->'research_unit_ref'=$4
                     AND r.payload->'need_ref'=$5 AND r.payload->'source_refs'=$6) IS TRUE
             FROM insights_research_object o
             JOIN insights_research_revision r USING(object_ref)
             WHERE o.domain_ref=$1 AND o.kind=$2 AND o.business_key=$3
             ORDER BY r.revision DESC LIMIT 1",
        )
        .bind(self.domain)
        .bind(kind)
        .bind(&business_key)
        .bind(&payload["research_unit_ref"])
        .bind(&payload["need_ref"])
        .bind(&payload["source_refs"])
        .fetch_optional(&mut *conn)
        .await?;
        // Session import already published every signal. Discovery may cite
        // that same evidence, but must not overwrite later experience annotations.
        if kind == "material"
            && self.unit_origin == "codex_session"
            && self.discovery_unit.is_some()
            && unit == self.unit
        {
            return Ok(
                current.and_then(|(object, revision, same)| same.then_some((object, revision)))
            );
        }
        let object = current.map_or_else(Uuid::new_v4, |(object, _, _)| object);
        let previous = current.map(|(_, revision, _)| revision);
        let event_key = content_hash(
            &json!([
                self.domain,
                self.profile,
                business_key,
                previous,
                unit,
                payload,
                dependencies,
            ])
            .to_string(),
        );
        let fragments: Vec<_> = dependencies
            .iter()
            .map(|edge| edge.fragment_key.as_str())
            .collect();
        let schema = if kind == "material" {
            MATERIAL_SCHEMA
        } else {
            TASK_SCHEMA
        };
        let Some(revision) = accepted(
            write::reader_revision(
                conn,
                self.change,
                self.domain,
                self.work,
                &RevisionCommand {
                    event_key,
                    actor_ref: Uuid::nil(),
                    profile_ref: self.profile,
                    object_ref: object,
                    kind: kind.into(),
                    business_key,
                    previous_revision_ref: previous,
                    method_version: method.into(),
                    schema_version: schema.into(),
                    state: "ready".into(),
                    reason_code: None,
                    payload,
                    origin: origin.into(),
                    projection: None,
                    dependencies: dependencies.clone(),
                },
            )
            .await?,
        )?
        else {
            return Ok(None);
        };
        if let Some(receipt) = receipt {
            sqlx::query(
                "INSERT INTO insights_research_provenance
                 (revision_ref,fragment_key,binding_ref,result_ref,invocation_ref,relation)
                 SELECT $1,key,$2,$3,$4,'supports' FROM (SELECT DISTINCT unnest($5::text[]) AS key) f
                 ON CONFLICT DO NOTHING",
            ).bind(revision).bind(receipt.binding).bind(receipt.result).bind(receipt.invocation)
             .bind(fragments).execute(conn).await?;
        }
        Ok(Some((object, revision)))
    }
}

fn accepted(outcome: WriteOutcome) -> sqlx::Result<Option<Uuid>> {
    match outcome {
        WriteOutcome::Accepted(reference)
        | WriteOutcome::Unchanged(reference)
        | WriteOutcome::Duplicate(Some(reference)) => Ok(Some(reference)),
        WriteOutcome::Conflict => Err(sqlx::Error::Protocol(
            "reader research changed during publication".into(),
        )),
        _ => Ok(None),
    }
}

fn fragment(key: &str, text: &str, claim_kind: &str) -> Value {
    json!({"fragment_key":key,"text":text,"claim_kind":claim_kind})
}

fn edge(key: &str, evidence: Uuid, role: &str, use_kind: &str) -> Dependency {
    Dependency {
        fragment_key: key.into(),
        group_key: "direct".into(),
        evidence_ref: Some(evidence),
        upstream_revision_ref: None,
        role: role.into(),
        use_kind: use_kind.into(),
    }
}
