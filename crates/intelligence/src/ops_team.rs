//! Team identity and membership transactions. Callers handle HTTP credentials,
//! hashing and cookie delivery. Only digests cross the session write boundary.
//! The HTTP handlers enforce administrator access and validate request fields before
//! invoking team management. Protected transactions recheck the actor's current
//! role and session under lock before performing the write.
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub mod access;
pub mod administration;
pub mod cli;
mod invitations;
pub mod offboarding;
mod sessions;
pub use invitations::*;
pub use sessions::*;

pub enum TeamOutcome {
    Applied(Value),
    Created(Value),
    Conflict(Value),
    Forbidden,
    MemberNotFound,
}

impl TeamOutcome {
    fn conflict(code: &'static str) -> Self {
        Self::Conflict(json!({"code":code}))
    }
}

pub const SESSION_TTL_SECONDS: i64 = 604_800;
pub const INVITE_TTL_SECONDS: i64 = 604_800;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticatedMember {
    session_ref: Option<Uuid>,
    pub member_ref: Uuid,
    pub display_name: String,
    pub role: String,
    pub push_cards_only: bool,
}

fn member_identity(
    member_ref: Uuid,
    display_name: String,
    role: String,
    push_cards_only: bool,
) -> AuthenticatedMember {
    AuthenticatedMember {
        session_ref: None,
        push_cards_only,
        member_ref,
        display_name,
        role,
    }
}

pub async fn lock_active_member(
    transaction: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
) -> Result<bool, sqlx::Error> {
    // Match the member-before-session lock order used by password changes and offboarding.
    let current = sqlx::query_scalar::<_, String>(
        "SELECT role FROM linggan_ops_member WHERE member_ref=$1 AND state='active' FOR SHARE",
    )
    .bind(member.member_ref)
    .fetch_optional(&mut **transaction)
    .await?;
    if current.as_deref() != Some(member.role.as_str()) {
        return Ok(false);
    }
    Ok(sqlx::query_scalar::<_, Uuid>(
        "SELECT session_ref FROM linggan_ops_session WHERE session_ref=$1 AND member_ref=$2
           AND revoked_at IS NULL AND expires_at > scope_001_now() FOR SHARE",
    )
    .bind(member.session_ref)
    .bind(member.member_ref)
    .fetch_optional(&mut **transaction)
    .await?
    .is_some())
}

async fn issue_session_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
    digest: [u8; 32],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO linggan_ops_session \
         (session_ref, member_ref, token_sha256, expires_at) \
         VALUES($1,$2,$3,scope_001_now() + make_interval(secs => $4))",
    )
    .bind(Uuid::new_v4())
    .bind(member_ref)
    .bind(digest.as_slice())
    .bind(SESSION_TTL_SECONDS as f64)
    .execute(&mut **transaction)
    .await
    .map(|_| ())
}

pub type RosterRow = (
    Uuid,
    String,
    String,
    String,
    String,
    i64,
    i64,
    Option<Uuid>,
    Option<String>,
    Option<Uuid>,
    Option<String>,
    Option<bool>,
    Option<Uuid>,
    bool,
);
pub async fn roster(database: &Database) -> Result<Vec<RosterRow>, sqlx::Error> {
    sqlx::query_as::<_, RosterRow>(
        "SELECT member.member_ref, member.email_normalized AS email, member.display_name,
                member.role, member.state, member.version,
                (SELECT count(*) FROM linggan_ops_account account
                  WHERE account.current_responsible_member_ref=member.member_ref
                    AND ((account.source_system='linggan_native' AND account.native_record_state='active')
                      OR (account.source_system='content_workbench' AND account.ledger_state='in_ledger'))) AS current_account_count,
                invitation.invite_ref AS invitation_ref,
                invitation.state AS invitation_state,
                team_group.group_ref, team_group.display_name AS group_name,
                CASE WHEN team_group.group_ref IS NOT NULL THEN EXISTS (
                    SELECT 1 FROM linggan_ops_member lead
                    JOIN LATERAL (
                        SELECT group_ref,action FROM linggan_ops_group_membership_event
                         WHERE member_ref=lead.member_ref
                         ORDER BY occurred_at DESC,event_ref DESC LIMIT 1
                    ) latest ON true
                    WHERE lead.state='active' AND lead.role='lead'
                      AND latest.action='joined' AND latest.group_ref=team_group.group_ref
                ) END,
                (SELECT request_ref FROM linggan_ops_member_deactivation_request stop
                  WHERE stop.target_member_ref=member.member_ref AND stop.outcome='accepted'
                  ORDER BY created_at DESC, request_ref DESC LIMIT 1), member.ops_test_member
           FROM linggan_ops_member member
           LEFT JOIN LATERAL (
                SELECT invite_ref, CASE
                    WHEN accepted_at IS NOT NULL THEN 'accepted'
                    WHEN revoked_at IS NOT NULL THEN 'revoked'
                    WHEN expires_at <= scope_001_now() THEN 'expired'
                    ELSE 'pending' END AS state
                  FROM linggan_ops_invite
                 WHERE member_ref=member.member_ref
                 ORDER BY issued_at DESC, invite_ref DESC LIMIT 1
           ) invitation ON true
           LEFT JOIN LATERAL (
                SELECT membership.group_ref, membership.action
                  FROM linggan_ops_group_membership_event membership
                 WHERE membership.member_ref=member.member_ref
                 ORDER BY occurred_at DESC, event_ref DESC LIMIT 1
           ) membership ON true
           LEFT JOIN linggan_ops_group team_group ON team_group.group_ref=membership.group_ref
                    AND membership.action='joined' AND team_group.state='active'
          ORDER BY CASE member.state WHEN 'active' THEN 0 WHEN 'invited' THEN 1 ELSE 2 END,
                   member.display_name, member.member_ref",
    )
    .fetch_all(database.pool())
    .await
}

pub struct ResponsibilityAudit<'a> {
    pub actor_ref: Uuid,
    pub request_ref: Uuid,
    pub reason: &'a str,
    pub deactivation_request_ref: Option<Uuid>,
}

/// Callers lock the account and validate the expected version and recipient before this write.
pub async fn persist_responsibility(
    tx: &mut Transaction<'_, Postgres>,
    account_ref: Uuid,
    previous: Option<Uuid>,
    next: Option<Uuid>,
    current_version: i64,
    audit: ResponsibilityAudit<'_>,
) -> Result<i64, sqlx::Error> {
    let version = current_version + 1;
    sqlx::query(
        "UPDATE linggan_ops_account SET current_responsible_member_ref=$2,responsibility_version=$3
          WHERE account_ref=$1",
    )
    .bind(account_ref)
    .bind(next)
    .bind(version)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO linggan_ops_account_responsibility_change
            (change_ref,account_ref,previous_member_ref,next_member_ref,changed_by_member_ref,
             reason,request_ref,resulting_version,deactivation_request_ref)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(Uuid::new_v4())
    .bind(account_ref)
    .bind(previous)
    .bind(next)
    .bind(audit.actor_ref)
    .bind(audit.reason)
    .bind(audit.request_ref)
    .bind(version)
    .bind(audit.deactivation_request_ref)
    .execute(&mut **tx)
    .await?;
    Ok(version)
}

pub async fn member_scope<'e>(
    executor: impl sqlx::Executor<'e, Database = sqlx::Postgres>,
    member: &AuthenticatedMember,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    if member.role == "admin" {
        return Ok(None);
    }
    if member.role != "lead" {
        return Ok(Some(vec![member.member_ref]));
    }
    let members: Vec<Uuid> = sqlx::query_scalar(
        "WITH latest AS (SELECT DISTINCT ON (member_ref) member_ref,group_ref,action \
                           FROM linggan_ops_group_membership_event \
                          ORDER BY member_ref,occurred_at DESC,event_ref DESC) \
         SELECT member.member_ref FROM latest lead_group \
         JOIN linggan_ops_group group_row ON group_row.group_ref=lead_group.group_ref AND group_row.state='active' \
         JOIN latest current_group ON current_group.group_ref=lead_group.group_ref AND current_group.action='joined' \
         JOIN linggan_ops_member member ON member.member_ref=current_group.member_ref AND member.state='active' \
         JOIN linggan_ops_member actor ON actor.member_ref=lead_group.member_ref \
              AND actor.state='active' AND actor.role='lead' \
         WHERE lead_group.member_ref=$1 AND lead_group.action='joined' ORDER BY member.member_ref",
    )
    .bind(member.member_ref)
    .fetch_all(executor)
    .await?;
    Ok(Some(if members.is_empty() {
        vec![member.member_ref]
    } else {
        members
    }))
}
