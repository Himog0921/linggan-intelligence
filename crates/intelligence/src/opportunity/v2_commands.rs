//! Authenticated opportunity commands append events and a replayable receipt in one transaction.
mod events;

use super::v2_read::week::decisions;
use crate::{comment_study_source::ADHD_DOMAIN_REF, content_workbench::WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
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
    #[error("publication inputs are busy")]
    Busy,
    #[error("source withdrawal visibility is incomplete")]
    IncompleteVisibility,
}

struct Outcome {
    status: u16,
    code: Option<String>,
    decision: Option<Uuid>,
    pick: Option<Uuid>,
    backfill: Option<Uuid>,
    shortfall: bool,
    effective_week: Option<String>,
}

impl Outcome {
    fn rejected(status: u16, code: &'static str, pick: Option<Uuid>) -> Self {
        Self {
            status,
            code: Some(code.into()),
            decision: None,
            pick,
            backfill: None,
            shortfall: false,
            effective_week: None,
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
            effective_week: None,
        }
    }

    fn kind(&self) -> &'static str {
        if self.status == 200 {
            "applied"
        } else {
            "rejected"
        }
    }

    fn respond(
        self,
        request: Uuid,
        actor: Value,
        pick: Option<Value>,
        backfill: Option<Value>,
    ) -> Reply {
        Reply {
            status: self.status,
            body: json!({
                "requestRef": request,
                "outcome": self.kind(),
                "code": self.code,
                "decisionRef": self.decision,
                "actor": actor,
                "pick": pick,
                "backfill": backfill,
                "shortfall": self.shortfall,
                "effectiveWeek": self.effective_week
            }),
        }
    }
}

impl Reply {
    /// Transient response only; the caller must discard the failed transaction.
    pub fn busy(request: Uuid, member: Uuid, member_name: &str) -> Self {
        Outcome::rejected(409, "opportunity_command_busy", None).respond(
            request,
            actor(member, member_name),
            None,
            None,
        )
    }
}

fn actor(member: Uuid, member_name: &str) -> Value {
    json!({"type":"human","memberRef":member,"displayName":member_name})
}

pub(super) fn domain_lock_key(domain: Uuid) -> String {
    format!("opportunity_v2_commands:{domain}")
}

async fn lock(tx: &mut Tx<'_>, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn resolve_command_domain(tx: &mut Tx<'_>, command: &Command) -> Result<Uuid, CommandError> {
    let found: Option<Uuid> = match command {
        Command::Claim { pick } | Command::Correct { pick, .. } => {
            sqlx::query_scalar(
                "SELECT domain_ref FROM linggan_opportunity_v2_decision WHERE decision_ref=$1",
            )
            .bind(pick)
            .fetch_optional(&mut **tx)
            .await?
        }
        Command::Undo { correction } => {
            sqlx::query_scalar(
                "SELECT domain_ref FROM linggan_opportunity_v2_decision WHERE decision_ref=$1",
            )
            .bind(correction)
            .fetch_optional(&mut **tx)
            .await?
        }
        Command::Dispute { problem, .. } => {
            sqlx::query_scalar(
                "SELECT domain_ref FROM linggan_comment_problem_definition WHERE problem_ref=$1",
            )
            .bind(problem)
            .fetch_optional(&mut **tx)
            .await?
        }
    };
    match found {
        Some(domain) => Ok(domain),
        None => Ok(Uuid::parse_str(ADHD_DOMAIN_REF)?),
    }
}

/// Caller authenticates and locks the current active member/session in `tx`.
/// Automatically resolves the target pick/correction's domain for multi-domain support.
pub async fn execute_in(
    tx: &mut Tx<'_>,
    member: Uuid,
    member_name: &str,
    request: Uuid,
    command: &Command,
) -> Result<Reply, CommandError> {
    let domain = resolve_command_domain(tx, command).await?;
    execute_in_domain(tx, domain, member, member_name, request, command).await
}

/// Execute an opportunity command scoped explicitly to `domain`.
pub async fn execute_in_domain(
    tx: &mut Tx<'_>,
    domain: Uuid,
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
    let actor = actor(member, member_name);
    lock(tx, &format!("opportunity_v2_request:{request}")).await?;
    let fingerprint: String =
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
            .bind(serde_json::to_string(&json!({
                "domain": domain,
                "command": command,
            }))?)
            .fetch_one(&mut **tx)
            .await?;
    let prior = sqlx::query(
        "SELECT actor_member_ref,request_fingerprint,http_status,code,decision_ref,pick_ref,
                backfill_pick_ref,shortfall,effective_week::text AS effective_week
         FROM linggan_opportunity_v2_command_receipt WHERE request_ref=$1",
    )
    .bind(request)
    .fetch_optional(&mut **tx)
    .await?;
    let outcome = if let Some(row) = prior {
        if row.try_get::<Uuid, _>("actor_member_ref")? != member
            || row.try_get::<&str, _>("request_fingerprint")? != fingerprint
        {
            return Ok(Outcome::rejected(409, "request_identity_conflict", None)
                .respond(request, actor, None, None));
        }
        Outcome {
            status: u16::try_from(row.try_get::<i16, _>("http_status")?)
                .map_err(|_| CommandError::InvalidReceipt)?,
            code: row.try_get("code")?,
            decision: row.try_get("decision_ref")?,
            pick: row.try_get("pick_ref")?,
            backfill: row.try_get("backfill_pick_ref")?,
            shortfall: row.try_get("shortfall")?,
            effective_week: row.try_get("effective_week")?,
        }
    } else {
        // Corrections compete for the same ranked queue, including commands on different picks.
        lock(tx, &domain_lock_key(domain)).await?;
        let outcome = events::apply(tx, domain, member, request, command).await?;
        sqlx::query(
            "INSERT INTO linggan_opportunity_v2_command_receipt
               (request_ref,actor_member_ref,request_fingerprint,http_status,outcome,code,
                decision_ref,pick_ref,backfill_pick_ref,shortfall,effective_week)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::date)",
        )
        .bind(request)
        .bind(member)
        .bind(fingerprint)
        .bind(i16::try_from(outcome.status).map_err(|_| CommandError::InvalidReceipt)?)
        .bind(outcome.kind())
        .bind(&outcome.code)
        .bind(outcome.decision)
        .bind(outcome.pick)
        .bind(outcome.backfill)
        .bind(outcome.shortfall)
        .bind(&outcome.effective_week)
        .execute(&mut **tx)
        .await?;
        outcome
    };
    let pick = match outcome.pick {
        Some(pick) => pick_card(tx, domain, pick, Some(member)).await?,
        None => None,
    };
    let backfill = match outcome.backfill {
        Some(pick) => backfill_link(tx, domain, pick).await?,
        None => None,
    };
    Ok(outcome.respond(request, actor, pick, backfill))
}

async fn pick_card(
    tx: &mut Tx<'_>,
    domain: Uuid,
    pick: Uuid,
    viewer: Option<Uuid>,
) -> Result<Option<Value>, sqlx::Error> {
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
        return Ok(None);
    };
    let model = decisions(tx, domain, &week, None, is_current, Some(pick), viewer).await?;
    Ok(model["picks"]
        .as_array()
        .and_then(|picks| picks.first().cloned()))
}

async fn backfill_link(
    tx: &mut Tx<'_>,
    domain: Uuid,
    pick: Uuid,
) -> Result<Option<Value>, sqlx::Error> {
    let rank: i32 = sqlx::query_scalar(
        "SELECT rank_position FROM linggan_opportunity_v2_decision WHERE domain_ref=$1 AND decision_ref=$2",
    )
    .bind(domain)
    .bind(pick)
    .fetch_one(&mut **tx)
    .await?;
    Ok(pick_card(tx, domain, pick, None).await?.map(|card| {
        json!({
            "pickRef": card["pickRef"],
            "problemRef": card["problemRef"],
            "problem": card["problem"],
            "sourceKind": card["sourceKind"],
            "sourceRef": card["sourceRef"],
            "rank": rank
        })
    }))
}
