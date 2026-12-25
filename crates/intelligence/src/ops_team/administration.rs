use super::*;

pub const RESET_TTL_SECONDS: i64 = 3_600;

pub enum ResetIssue {
    Issued(Uuid),
    Forbidden,
    Missing,
    Inactive,
}
pub async fn issue_reset(
    database: &Database,
    actor: &AuthenticatedMember,
    member_ref: Uuid,
    digest: [u8; 32],
) -> Result<ResetIssue, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    // Same member lock order as offboarding: sorted refs, target exclusive, then the session.
    super::offboarding::lock_actor_and_target(&mut tx, actor.member_ref, member_ref).await?;
    if !lock_active_member(&mut tx, actor).await? {
        return Ok(ResetIssue::Forbidden);
    }
    let target_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM linggan_ops_member WHERE member_ref=$1")
            .bind(member_ref)
            .fetch_optional(&mut *tx)
            .await?;
    match target_state.as_deref() {
        None => return Ok(ResetIssue::Missing),
        Some("active") => {}
        // Invited members receive a new invitation instead; disabled members stay disabled.
        Some(_) => return Ok(ResetIssue::Inactive),
    }
    sqlx::query(
            "UPDATE linggan_ops_password_reset SET revoked_at=scope_001_now(), revoked_reason='superseded'
              WHERE member_ref=$1 AND consumed_at IS NULL AND revoked_at IS NULL",
        )
        .bind(member_ref)
        .execute(&mut *tx)
        .await?;
    let reset_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_password_reset
               (reset_ref,member_ref,token_sha256,expires_at,issued_by_member_ref)
             VALUES($1,$2,$3,scope_001_now()+make_interval(secs => $4),$5)",
    )
    .bind(reset_ref)
    .bind(member_ref)
    .bind(digest.as_slice())
    .bind(RESET_TTL_SECONDS as f64)
    .bind(actor.member_ref)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ResetIssue::Issued(reset_ref))
}

/// The lookup result carried across password hashing without holding a connection.
pub struct ResetTarget {
    member_ref: Uuid,
    digest: [u8; 32],
}

pub async fn reset_target(
    database: &Database,
    digest: [u8; 32],
) -> Result<Option<ResetTarget>, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT member_ref FROM linggan_ops_password_reset WHERE token_sha256=$1",
    )
    .bind(digest.as_slice())
    .fetch_optional(database.pool())
    .await
    .map(|member| member.map(|member_ref| ResetTarget { member_ref, digest }))
}

pub enum ResetAcceptance {
    Accepted(AuthenticatedMember, String),
    Gone,
}

pub async fn accept_reset(
    database: &Database,
    reset_target: ResetTarget,
    password_hash: String,
    session: [u8; 32],
) -> Result<ResetAcceptance, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    let ResetTarget {
        member_ref: target,
        digest,
    } = reset_target;
    // Member before token, matching invitation acceptance and offboarding.
    let member = sqlx::query_as::<_, (Uuid, String, String, String, String, bool)>(
            "SELECT member_ref, display_name, role, state, email_normalized, push_cards_only FROM linggan_ops_member
              WHERE member_ref=$1 FOR UPDATE",
        )
        .bind(target)
        .fetch_one(&mut *tx)
        .await?;
    let reset = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT reset_ref,
                    consumed_at IS NULL AND revoked_at IS NULL AND expires_at > scope_001_now()
               FROM linggan_ops_password_reset WHERE token_sha256=$1 FOR UPDATE",
    )
    .bind(digest.as_slice())
    .fetch_one(&mut *tx)
    .await?;
    if !reset.1 || member.3 != "active" {
        return Ok::<_, sqlx::Error>(ResetAcceptance::Gone);
    }
    sqlx::query(
        "UPDATE linggan_ops_member SET password_hash=$2, version=version+1
              WHERE member_ref=$1 AND state='active'",
    )
    .bind(target)
    .bind(&password_hash)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE linggan_ops_password_reset SET consumed_at=scope_001_now() WHERE reset_ref=$1",
    )
    .bind(reset.0)
    .execute(&mut *tx)
    .await?;
    // Whoever held the old password, on any device, is signed out.
    sqlx::query(
            "UPDATE linggan_ops_session SET revoked_at=scope_001_now(), revoked_reason='credential_reset'
              WHERE member_ref=$1 AND revoked_at IS NULL",
        )
        .bind(target)
        .execute(&mut *tx)
        .await?;
    issue_session_transaction(&mut tx, target, session).await?;
    tx.commit().await?;
    Ok(ResetAcceptance::Accepted(
        member_identity(member.0, member.1, member.2, member.5),
        member.4,
    ))
}

pub type GroupRow = (Uuid, String, i64, Vec<String>);
pub async fn groups(database: &Database) -> Result<Vec<GroupRow>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, String, i64, Vec<String>)>(
        "WITH latest AS (
            SELECT DISTINCT ON (member_ref) member_ref, group_ref, action
              FROM linggan_ops_group_membership_event
             ORDER BY member_ref, occurred_at DESC, event_ref DESC)
         SELECT team_group.group_ref, team_group.display_name,
                count(member.member_ref) FILTER (WHERE member.state <> 'disabled'),
                coalesce(array_agg(member.display_name ORDER BY member.display_name)
                    FILTER (WHERE member.role='lead' AND member.state='active'), '{}')
           FROM linggan_ops_group team_group
           LEFT JOIN latest ON latest.group_ref=team_group.group_ref AND latest.action='joined'
           LEFT JOIN linggan_ops_member member ON member.member_ref=latest.member_ref
          WHERE team_group.state='active'
          GROUP BY team_group.group_ref, team_group.display_name
          ORDER BY team_group.display_name, team_group.group_ref",
    )
    .fetch_all(database.pool())
    .await
}

pub async fn create_group(
    database: &Database,
    actor: &AuthenticatedMember,
    request_id: Uuid,
    name: &str,
) -> Result<TeamOutcome, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    if !lock_active_member(&mut tx, actor).await? {
        return Ok::<_, sqlx::Error>(TeamOutcome::Forbidden);
    }
    // Serialize group creation so the name check and insert agree.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('linggan_ops_group_create'))")
        .execute(&mut *tx)
        .await?;
    let replay = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT group_ref, display_name FROM linggan_ops_group WHERE create_request_ref=$1",
    )
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((group_ref, stored)) = replay {
        tx.commit().await?;
        return Ok(if stored == name {
            TeamOutcome::Applied(json!({"groupRef":group_ref,"displayName":stored,"replayed":true}))
        } else {
            TeamOutcome::Conflict(json!({"code":"ops_request_id_reused"}))
        });
    }
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM linggan_ops_group WHERE display_name=$1)")
            .bind(name)
            .fetch_one(&mut *tx)
            .await?;
    if taken {
        return Ok(TeamOutcome::Conflict(
            json!({"code":"ops_group_name_taken"}),
        ));
    }
    let group_ref = Uuid::new_v4();
    sqlx::query(
            "INSERT INTO linggan_ops_group (group_ref,display_name,state,created_by_member_ref,create_request_ref)
             VALUES($1,$2,'active',$3,$4)",
        )
        .bind(group_ref)
        .bind(name)
        .bind(actor.member_ref)
        .bind(request_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(TeamOutcome::Created(
        json!({"groupRef":group_ref,"displayName":name,"replayed":false}),
    ))
}
