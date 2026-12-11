use super::{Command, CommandError, CorrectionReason, Outcome, Tx};
use crate::{
    content_workbench::{CreateRequest, WorkDocument, create_work_as_in},
    opportunity::{
        topic_pool::{SourceKind, TopicPoolPolicy},
        weekly_selection::create_idea,
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

struct Pick {
    id: Uuid,
    source_kind: SourceKind,
    source_ref: Uuid,
    problem: Option<Uuid>,
    week: String,
    current: bool,
    status: String,
    correction: Option<Uuid>,
    published: bool,
    rank: i32,
    current_ref: Uuid,
    version: String,
    idea: Option<Uuid>,
    restricted: bool,
}

async fn pick(tx: &mut Tx<'_>, domain: Uuid, id: Uuid) -> Result<Option<Pick>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT s.source_kind, s.source_ref, s.problem_ref, to_char(s.week,'YYYY-MM-DD') AS week,
                s.week=date_trunc('week',statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date AS current,
                s.status, s.correction_ref, s.is_published, d.rank_position, d.policy_version,
                s.creation_idea_ref, coalesce(res.current_ref, s.source_ref) AS current_ref,
                CASE s.source_kind
                    WHEN 'comment_problem' THEN (w.problem_ref IS NOT NULL OR target.problem_ref IS NOT NULL)
                    WHEN 'own_hit' THEN NOT EXISTS (
                        SELECT 1
                        FROM linggan_ops_publication pub
                        LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                        WHERE pub.publication_ref = s.source_ref
                          AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = s.domain_ref
                          AND pub.merged_into_ref IS NULL
                          AND pub.missing_since_batch_ref IS NULL
                          AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                          AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
                    )
                    WHEN 'external_hit' THEN EXISTS (
                        SELECT 1
                        FROM collection_material_retirement ret
                        WHERE ret.content_public_ref = s.source_ref
                          AND NOT EXISTS (
                              SELECT 1 FROM linggan_material_content_detail dt
                              WHERE dt.content_public_ref = s.source_ref
                                AND dt.created_at > ret.decided_at
                          )
                    )
                    WHEN 'manual_seed' THEN EXISTS (
                        SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal mw
                        WHERE mw.seed_ref = s.source_ref
                    )
                    ELSE true
                END AS restricted
         FROM linggan_opportunity_v2_pick_state s
         JOIN linggan_opportunity_v2_decision d ON d.decision_ref=s.pick_ref
         LEFT JOIN linggan_comment_problem_resolution res
           ON s.source_kind='comment_problem' AND res.problem_ref=s.problem_ref
         LEFT JOIN linggan_comment_problem_withdrawn_source w
           ON s.source_kind='comment_problem' AND w.problem_ref=s.problem_ref
         LEFT JOIN linggan_comment_problem_withdrawn_source target
           ON s.source_kind='comment_problem' AND target.problem_ref=res.current_ref
         WHERE s.domain_ref=$1 AND s.pick_ref=$2",
    )
    .bind(domain)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(|r| {
        let kind_str: String = r.try_get("source_kind")?;
        let source_kind = SourceKind::parse(&kind_str).ok_or_else(|| {
            sqlx::Error::Decode(format!("unknown opportunity source_kind: {kind_str}").into())
        })?;
        Ok(Pick {
            id,
            source_kind,
            source_ref: r.try_get("source_ref")?,
            problem: r.try_get("problem_ref")?,
            week: r.try_get("week")?,
            current: r.try_get("current")?,
            status: r.try_get("status")?,
            correction: r.try_get("correction_ref")?,
            published: r.try_get("is_published")?,
            rank: r.try_get("rank_position")?,
            current_ref: r.try_get("current_ref")?,
            version: r.try_get("policy_version")?,
            idea: r.try_get("creation_idea_ref")?,
            restricted: r.try_get("restricted")?,
        })
    })
    .transpose()
}

struct CommandContext {
    domain: Uuid,
    member: Uuid,
    request: Uuid,
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    domain: Uuid,
    member: Uuid,
    request: Uuid,
    command: &Command,
) -> Result<Outcome, CommandError> {
    let ctx = CommandContext {
        domain,
        member,
        request,
    };
    match command {
        Command::Claim { pick: id } => {
            let Some(row) = pick(tx, domain, *id).await? else {
                return Ok(Outcome::rejected(404, "pick_not_found", None));
            };
            claim(tx, &ctx, &row).await
        }
        Command::Correct {
            pick: id,
            reason,
            note,
        } => {
            // A correction and changes to the evidence of publication must have a definite order.
            lock_publication_inputs(tx).await?;
            let Some(row) = pick(tx, domain, *id).await? else {
                return Ok(Outcome::rejected(404, "pick_not_found", None));
            };
            correct(tx, &ctx, &row, *reason, note.as_deref()).await
        }
        Command::Undo { correction } => {
            lock_publication_inputs(tx).await?;
            undo(tx, &ctx, *correction).await
        }
        Command::Dispute { problem, .. } => {
            // B1/B6 have no external-answer projection on this baseline.
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_definition WHERE domain_ref=$1 AND problem_ref=$2)",
            )
            .bind(domain)
            .bind(problem)
            .fetch_one(&mut **tx)
            .await?;
            Ok(if exists {
                Outcome::rejected(422, "dispute_target_invalid", None)
            } else {
                Outcome::rejected(404, "problem_not_found", None)
            })
        }
    }
}

async fn lock_publication_inputs(tx: &mut Tx<'_>) -> Result<(), CommandError> {
    // Linked revisions are immutable. Refuse to wait on in-flight edits to publication evidence.
    sqlx::query(
        "LOCK TABLE linggan_ops_account,linggan_ops_publication,
                    linggan_creation_publication_link,linggan_creation_publication_unlink
         IN SHARE MODE NOWAIT",
    )
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .and_then(|err| err.code())
            .as_deref()
            == Some("55P03")
        {
            CommandError::Busy
        } else {
            error.into()
        }
    })?;
    Ok(())
}

fn claim_draft_request(command: Uuid, pick: Uuid, member: Uuid) -> Uuid {
    let digest = Sha256::digest(format!("opportunity_claim_draft:{command}:{pick}:{member}"));
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

async fn claim(tx: &mut Tx<'_>, ctx: &CommandContext, row: &Pick) -> Result<Outcome, CommandError> {
    if row.status == "withdrawn" || row.published {
        return Ok(Outcome::rejected(409, "pick_not_claimable", Some(row.id)));
    }
    let already_claimed: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM linggan_opportunity_v2_decision
           WHERE pick_ref=$1 AND result='claimed' AND actor_member_ref=$2
         )",
    )
    .bind(row.id)
    .bind(ctx.member)
    .fetch_one(&mut **tx)
    .await?;
    if already_claimed {
        let mut result = Outcome::applied(row.id, None);
        result.code = Some("already_claimed_by_you".into());
        return Ok(result);
    }
    if row.restricted {
        return Ok(Outcome::rejected(409, "pick_not_claimable", Some(row.id)));
    }
    let work = match row.idea {
        Some(idea_ref) => {
            // The source title may be revocable evidence; use the same neutral slot title
            // as create_idea so withdrawing the source later never leaks text in drafts.
            let title = format!("机会卡 {} · 第 {} 名", row.week, row.rank);
            let made = create_work_as_in(
                tx,
                &CreateRequest {
                    request_id: claim_draft_request(ctx.request, row.id, ctx.member),
                    domain_ref: ctx.domain,
                    document: WorkDocument {
                        title,
                        idea_ref: Some(idea_ref),
                        idea_name: None,
                        ..WorkDocument::default()
                    },
                },
                Some(ctx.member),
            )
            .await?;
            Some(made.work_id)
        }
        None => None,
    };
    let event = append(
        tx,
        ctx,
        row,
        Event::Claim {
            idea: row.idea,
            work,
        },
    )
    .await?;
    Ok(Outcome::applied(row.id, Some(event)))
}

async fn correct(
    tx: &mut Tx<'_>,
    ctx: &CommandContext,
    row: &Pick,
    reason: CorrectionReason,
    note: Option<&str>,
) -> Result<Outcome, CommandError> {
    if row.correction.is_some() {
        return Ok(Outcome::rejected(409, "already_corrected", Some(row.id)));
    }
    if row.status == "withdrawn" {
        return Ok(Outcome::rejected(409, "pick_withdrawn", Some(row.id)));
    }
    let note = note.map(str::trim);
    if note.is_some_and(|note| note.chars().count() > 200 || note.contains(['\r', '\n']))
        || (matches!(reason, CorrectionReason::Other) && note.unwrap_or("").is_empty())
    {
        return Ok(Outcome::rejected(
            422,
            "correction_note_required",
            Some(row.id),
        ));
    }
    let queue = if row.current && !row.published {
        let policy = TopicPoolPolicy::load_in(tx, ctx.domain).await?;
        pick_queue_head(tx, ctx.domain, &row.week, row.source_kind, policy.fallback_order).await?
    } else {
        None
    };
    let shortfall = row.current && !row.published && queue.is_none();
    let correction = append(
        tx,
        ctx,
        row,
        Event::Correct {
            reason,
            note,
            shortfall,
        },
    )
    .await?;
    let mut result = Outcome::applied(row.id, Some(correction));
    result.shortfall = shortfall;
    if let Some(queued) = queue {
        result.backfill = Some(backfill(tx, ctx, row, queued, correction, reason, note).await?);
    }
    Ok(result)
}

async fn undo(
    tx: &mut Tx<'_>,
    ctx: &CommandContext,
    correction: Uuid,
) -> Result<Outcome, CommandError> {
    let target: Option<(Uuid, bool, bool, bool)> = sqlx::query_as(
        "SELECT pick_ref,active,withdrew,backfill_committed FROM linggan_opportunity_v2_correction_state
         WHERE domain_ref=$1 AND decision_ref=$2",
    )
    .bind(ctx.domain)
    .bind(correction)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((pick_id, active, withdrew, backfill_committed)) = target else {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM linggan_opportunity_v2_decision WHERE domain_ref=$1 AND decision_ref=$2)",
        )
        .bind(ctx.domain)
        .bind(correction)
        .fetch_one(&mut **tx)
        .await?;
        return Ok(if exists {
            Outcome::rejected(409, "not_undoable", None)
        } else {
            Outcome::rejected(404, "decision_not_found", None)
        });
    };
    if !active {
        return Ok(Outcome::rejected(409, "not_undoable", Some(pick_id)));
    }
    if withdrew && backfill_committed {
        return Ok(Outcome::rejected(
            409,
            "backfill_already_claimed",
            Some(pick_id),
        ));
    }
    let Some(row) = pick(tx, ctx.domain, pick_id).await? else {
        return Ok(Outcome::rejected(409, "not_undoable", None));
    };
    let event = append(tx, ctx, &row, Event::Undo(correction)).await?;
    Ok(Outcome::applied(row.id, Some(event)))
}

enum Event<'a> {
    Claim {
        idea: Option<Uuid>,
        work: Option<Uuid>,
    },
    Correct {
        reason: CorrectionReason,
        note: Option<&'a str>,
        shortfall: bool,
    },
    Undo(Uuid),
}

async fn append(
    tx: &mut Tx<'_>,
    ctx: &CommandContext,
    pick: &Pick,
    event: Event<'_>,
) -> Result<Uuid, sqlx::Error> {
    let (result, status, rule, related, reason, note, idea, work) = match event {
        Event::Claim { idea, work } => (
            "claimed",
            Some("writing"),
            "claim",
            None,
            None,
            None,
            idea,
            work,
        ),
        Event::Correct {
            reason,
            note,
            shortfall,
        } => {
            let (status, rule) = if pick.published {
                ("published", "recorded_wrong")
            } else if shortfall {
                ("withdrawn", "marked_wrong_shortfall")
            } else {
                ("withdrawn", "marked_wrong")
            };
            (
                "corrected",
                Some(status),
                rule,
                None,
                Some(reason.code()),
                note,
                None,
                None,
            )
        }
        Event::Undo(correction) => (
            "undone",
            None,
            "undo",
            Some(correction),
            None,
            None,
            None,
            None,
        ),
    };
    sqlx::query_scalar(
        "INSERT INTO linggan_opportunity_v2_decision
          (decision_ref,request_ref,domain_ref,problem_ref,source_kind,source_ref,week,result,
           pick_status,matched_rule,policy_version,actor_type,actor_member_ref,creation_idea_ref,
           creation_work_ref,pick_ref,related_decision_ref,correction_reason,note,rank_position,decided_at)
         VALUES (gen_random_uuid(),$1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,'human',$11,$12,$13,$14,$15,$16,$17,$18,clock_timestamp())
         RETURNING decision_ref",
    )
    .bind(ctx.request)
    .bind(ctx.domain)
    .bind(pick.problem)
    .bind(pick.source_kind.as_str())
    .bind(pick.source_ref)
    .bind(&pick.week)
    .bind(result)
    .bind(status)
    .bind(rule)
    .bind(&pick.version)
    .bind(ctx.member)
    .bind(idea)
    .bind(work)
    .bind(pick.id)
    .bind(related)
    .bind(reason)
    .bind(note)
    .bind(pick.rank)
    .fetch_one(&mut **tx)
    .await
}

struct Queued {
    source_kind: SourceKind,
    source_ref: Uuid,
    problem: Option<Uuid>,
    rank: i32,
    works: Option<i64>,
    facts: Value,
}

async fn pick_queue_head(
    tx: &mut Tx<'_>,
    domain: Uuid,
    week: &str,
    preferred_kind: SourceKind,
    fallback_order: [SourceKind; 3],
) -> Result<Option<Queued>, sqlx::Error> {
    let mut order: Vec<&'static str> = Vec::with_capacity(4);
    order.push(preferred_kind.as_str());
    for kind in fallback_order {
        let s = kind.as_str();
        if !order.contains(&s) {
            order.push(s);
        }
    }
    let manual = SourceKind::ManualSeed.as_str();
    if !order.contains(&manual) {
        order.push(manual);
    }

    let row = sqlx::query(
        "SELECT q.source_kind, q.source_ref, q.problem_ref, q.rank_position, d.works, d.why_facts
         FROM linggan_opportunity_v2_available_queue q
         JOIN linggan_opportunity_v2_decision d USING(decision_ref)
         WHERE q.domain_ref=$1 AND q.week=$2::date AND d.why_facts IS NOT NULL AND q.rank_position IS NOT NULL
         ORDER BY array_position($3::text[], q.source_kind) NULLS LAST, q.rank_position, q.source_ref, q.decision_ref
         LIMIT 1",
    )
    .bind(domain)
    .bind(week)
    .bind(&order)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(|r| {
        let kind_str: String = r.try_get("source_kind")?;
        let source_kind = SourceKind::parse(&kind_str).ok_or_else(|| {
            sqlx::Error::Decode(format!("unknown queued source_kind: {kind_str}").into())
        })?;
        Ok(Queued {
            source_kind,
            source_ref: r.try_get("source_ref")?,
            problem: r.try_get("problem_ref")?,
            rank: r.try_get("rank_position")?,
            works: r.try_get("works")?,
            facts: r.try_get("why_facts")?,
        })
    })
    .transpose()
}

async fn backfill(
    tx: &mut Tx<'_>,
    ctx: &CommandContext,
    row: &Pick,
    mut queued: Queued,
    correction: Uuid,
    reason: CorrectionReason,
    note: Option<&str>,
) -> Result<Uuid, CommandError> {
    let idea = create_idea(
        tx,
        ctx.domain,
        format!("机会卡 {} · 第 {} 名", row.week, queued.rank),
    )
    .await?;
    queued.facts["rank"]["inQueue"] = json!(false);
    if queued.source_kind != row.source_kind
        && row.source_kind != SourceKind::ManualSeed
        && queued.facts.get("source").is_some_and(Value::is_object)
    {
        queued.facts["source"]["fallbackFrom"] = json!(row.source_kind.as_str());
    }
    // Resolve the title at read time; the decision may outlive permission to display it.
    queued.facts["backfill"] = json!({
        "replacedPickRef": row.id,
        "replacedProblem": "",
        "replacedProblemRef": row.current_ref,
        "replacedSourceKind": row.source_kind.as_str(),
        "replacedSourceRef": row.current_ref,
        "replacedRank": row.rank,
        "cause": "marked_wrong",
        "reason": reason,
        "note": note,
    });
    let id = sqlx::query_scalar(
        "INSERT INTO linggan_opportunity_v2_decision
           (decision_ref,request_ref,domain_ref,problem_ref,source_kind,source_ref,week,result,
            pick_status,matched_rule,policy_version,actor_type,creation_idea_ref,
            related_decision_ref,rank_position,works,why_facts,decided_at)
         VALUES (gen_random_uuid(),gen_random_uuid(),$1,$2,$3,$4,$5::date,'backfilled','awaiting_claim',
                 'marked_wrong_backfill',$6,'system',$7,$8,$9,$10,$11,clock_timestamp())
         RETURNING decision_ref",
    )
    .bind(ctx.domain)
    .bind(queued.problem)
    .bind(queued.source_kind.as_str())
    .bind(queued.source_ref)
    .bind(&row.week)
    .bind(&row.version)
    .bind(idea)
    .bind(correction)
    .bind(queued.rank)
    .bind(queued.works)
    .bind(queued.facts)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}
