//! Authenticated opportunity commands append events and a replayable receipt in one transaction.
mod events;

use super::v2_read::{WITHDRAWN_LABEL, week::decisions};
use crate::{comment_study_source::ADHD_DOMAIN_REF, content_workbench::WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionReason {
    WrongMerge,
    NotTargetAudience,
    AngleUnfit,
    RecentlyDone,
    Other,
}

impl CorrectionReason {
    fn code(self) -> &'static str {
        match self {
            Self::WrongMerge => "wrong_merge",
            Self::NotTargetAudience => "not_target_audience",
            Self::AngleUnfit => "angle_unfit",
            Self::RecentlyDone => "recently_done",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisputeKind {
    NotAnsweringThisProblem,
    WrongAnswerStatus,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Claim {
        pick: Uuid,
    },
    Correct {
        pick: Uuid,
        reason: CorrectionReason,
        note: Option<String>,
    },
    Undo {
        correction: Uuid,
    },
    Dispute {
        problem: Uuid,
        work: Uuid,
        kind: DisputeKind,
        note: Option<String>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Workbench(#[from] WorkbenchError),
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
    #[error(transparent)]
    InvalidDomain(#[from] uuid::Error),
    #[error("command receipt status is invalid")]
    InvalidReceipt,
    #[error("source withdrawal visibility is incomplete")]
    IncompleteVisibility,
}

struct Outcome {
    status: u16,
    code: Option<&'static str>,
    decision: Option<Uuid>,
    pick: Option<Uuid>,
    backfill: Option<Uuid>,
    shortfall: bool,
}

impl Outcome {
    fn rejected(status: u16, code: &'static str, pick: Option<Uuid>) -> Self {
        Self {
            status,
            code: Some(code),
            decision: None,
            pick,
            backfill: None,
            shortfall: false,
        }
    }

    fn applied(pick: Uuid, decision: Option<Uuid>) -> Self {
        Self {
            status: 200,
            code: None,
            decision,
            pick: Some(pick),
            backfill: None,
            shortfall: false,
        }
    }
}

async fn lock(tx: &mut Tx<'_>, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Caller authenticates and locks the current active member/session in `tx`.
pub async fn execute_in(
    tx: &mut Tx<'_>,
    member: Uuid,
    member_name: &str,
    request: Uuid,
    command: &Command,
) -> Result<Reply, CommandError> {
    let filtered: bool = sqlx::query_scalar(
        "SELECT row_security_active('linggan_material_comment_restriction'::regclass)",
    )
    .fetch_one(&mut **tx)
    .await?;
    if filtered {
        return Err(CommandError::IncompleteVisibility);
    }
    let domain = Uuid::parse_str(ADHD_DOMAIN_REF)?;
    let actor = json!({"type":"human","memberRef":member,"displayName":member_name});
    lock(tx, &format!("opportunity_v2_request:{request}")).await?;
    let fingerprint: String =
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
            .bind(serde_json::to_string(command)?)
            .fetch_one(&mut **tx)
            .await?;
    let prior: Option<(Uuid, String, i16, Value)> = sqlx::query_as(
        "SELECT actor_member_ref,request_fingerprint,http_status,response
         FROM linggan_opportunity_v2_command_receipt WHERE request_ref=$1",
    )
    .bind(request)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((prior_actor, prior_fingerprint, status, prior_body)) = prior {
        if prior_actor == member && prior_fingerprint == fingerprint {
            return Ok(Reply {
                status: u16::try_from(status).map_err(|_| CommandError::InvalidReceipt)?,
                body: mask_withdrawn_sources(tx, domain, prior_body).await?,
            });
        }
        return Ok(Reply {
            status: 409,
            body: body(
                request,
                actor,
                Outcome::rejected(409, "request_identity_conflict", None),
                None,
                None,
            ),
        });
    }
    // Corrections compete for the same ranked queue, including commands on different picks.
    lock(tx, &format!("opportunity_v2_commands:{domain}")).await?;
    let outcome = events::apply(tx, domain, member, request, command).await?;
    let pick = match outcome.pick {
        Some(pick) => pick_card(tx, domain, pick, None).await?.0,
        None => None,
    };
    let backfill = match outcome.backfill {
        Some(pick) => backfill_link(tx, domain, pick, None).await?.0,
        None => None,
    };
    let status = outcome.status;
    let response = body(request, actor, outcome, pick, backfill);
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_command_receipt
           (request_ref,actor_member_ref,request_fingerprint,http_status,response) VALUES($1,$2,$3,$4,$5)",
    ).bind(request).bind(member).bind(fingerprint)
        .bind(i16::try_from(status).map_err(|_| CommandError::InvalidReceipt)?)
        .bind(&response).execute(&mut **tx).await?;
    Ok(Reply {
        status,
        body: response,
    })
}

fn body(
    request: Uuid,
    actor: Value,
    outcome: Outcome,
    pick: Option<Value>,
    backfill: Option<Value>,
) -> Value {
    json!({
        "requestRef":request,"outcome":if outcome.status == 200 {"applied"} else {"rejected"},
        "code":outcome.code,"decisionRef":outcome.decision,"actor":actor,"pick":pick,
        "backfill":backfill,"shortfall":outcome.shortfall,"effectiveWeek":null
    })
}

async fn pick_card(
    tx: &mut Tx<'_>,
    domain: Uuid,
    pick: Uuid,
    prior_problem: Option<Uuid>,
) -> Result<(Option<Value>, bool), sqlx::Error> {
    let week: Option<(String, bool)> = sqlx::query_as(
        "SELECT to_char(week,'YYYY-MM-DD'),
                week=date_trunc('week',statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date
         FROM linggan_opportunity_v2_pick_state WHERE domain_ref=$1 AND pick_ref=$2",
    )
    .bind(domain)
    .bind(pick)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((week, is_current)) = week else {
        return Ok((None, prior_problem.is_some()));
    };
    let model = decisions(
        tx,
        domain,
        &week,
        None,
        is_current,
        Some(pick),
        prior_problem,
    )
    .await?;
    let card = model["picks"]
        .as_array()
        .and_then(|picks| picks.first().cloned());
    Ok((card, model["priorProblemRestricted"] == true))
}

// Keep the original outcome on replay. Q-54/Q-55 still govern source content.
async fn mask_withdrawn_sources(
    tx: &mut Tx<'_>,
    domain: Uuid,
    mut response: Value,
) -> Result<Value, sqlx::Error> {
    if let Some(pick) = receipt_ref(&response["pick"], "pickRef") {
        // Read the prior source restriction and current display in one PostgreSQL snapshot.
        let (current, prior_restricted) = pick_card(
            tx,
            domain,
            pick,
            receipt_ref(&response["pick"], "problemRef"),
        )
        .await?;
        let current = current.unwrap_or(Value::Null);
        if prior_restricted || current["problem"] == WITHDRAWN_LABEL {
            keep_visible_pick_fields(&mut response["pick"], &current);
        } else if current["why"]["backfill"]["replacedProblem"] == WITHDRAWN_LABEL {
            response["pick"]["why"]["backfill"] = current["why"]["backfill"].clone();
        }
    }
    if let Some(pick) = receipt_ref(&response["backfill"], "pickRef") {
        let (current, prior_restricted) = backfill_link(
            tx,
            domain,
            pick,
            receipt_ref(&response["backfill"], "problemRef"),
        )
        .await?;
        let current = current.unwrap_or(Value::Null);
        if prior_restricted || current["problem"] == WITHDRAWN_LABEL {
            response["backfill"] = current;
        }
    }
    Ok(response)
}

fn keep_visible_pick_fields(receipt: &mut Value, current: &Value) {
    if current.is_null() {
        *receipt = Value::Null;
        return;
    }
    for key in [
        "problemRef",
        "problem",
        "rank",
        "total",
        "recentNew",
        "works",
        "kind",
        "sampleSmall",
        "draft",
        "why",
    ] {
        receipt[key] = current[key].clone();
    }
    receipt["actions"] = json!([]);
}

fn receipt_ref(card: &Value, key: &str) -> Option<Uuid> {
    Uuid::parse_str(card[key].as_str()?).ok()
}

async fn backfill_link(
    tx: &mut Tx<'_>,
    domain: Uuid,
    pick: Uuid,
    prior_problem: Option<Uuid>,
) -> Result<(Option<Value>, bool), sqlx::Error> {
    let rank: i32 = sqlx::query_scalar(
        "SELECT rank_position FROM linggan_opportunity_v2_decision WHERE domain_ref=$1 AND decision_ref=$2",
    ).bind(domain).bind(pick).fetch_one(&mut **tx).await?;
    let (card, prior_restricted) = pick_card(tx, domain, pick, prior_problem).await?;
    Ok((card.map(|card|json!({
        "pickRef":card["pickRef"],"problemRef":card["problemRef"],"problem":card["problem"],"rank":rank
    })), prior_restricted))
}
