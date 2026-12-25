use super::*;

pub enum Revocation {
    Forbidden,
    Revoked,
    NotPending,
}

pub async fn revoke_invitation(
    database: &Database,
    actor: &AuthenticatedMember,
    invite_ref: Uuid,
) -> Result<Revocation, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    if !lock_active_member(&mut tx, actor).await? {
        return Ok(Revocation::Forbidden);
    }
    let revoked = sqlx::query(
        "UPDATE linggan_ops_invite SET revoked_at=scope_001_now(), revoked_reason='administrator'
              WHERE invite_ref=$1 AND accepted_at IS NULL AND revoked_at IS NULL
                AND expires_at > scope_001_now()",
    )
    .bind(invite_ref)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    tx.commit().await?;
    Ok(if revoked {
        Revocation::Revoked
    } else {
        Revocation::NotPending
    })
}

pub async fn persist_invitation(
    database: &linggan_storage_postgres::Database,
    member: &AuthenticatedMember,
    email: &str,
    display_name: &str,
    role: &str,
    digest: [u8; 32],
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    let mut transaction = database.pool().begin().await?;
    if !lock_active_member(&mut transaction, member).await? {
        return Ok::<_, sqlx::Error>(None);
    }
    let existing = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT member_ref, state FROM linggan_ops_member WHERE email_normalized=$1 FOR UPDATE",
    )
    .bind(email)
    .fetch_optional(&mut *transaction)
    .await?;
    let member_ref = match existing {
        Some((_, state)) if state == "active" => return Ok::<_, sqlx::Error>(None),
        Some((_, state)) if state == "disabled" => return Ok(None),
        Some((member_ref, _)) => {
            sqlx::query(
                "UPDATE linggan_ops_member SET display_name=$2, role=$3, version=version+1 \
                 WHERE member_ref=$1",
            )
            .bind(member_ref)
            .bind(display_name)
            .bind(role)
            .execute(&mut *transaction)
            .await?;
            member_ref
        }
        None => {
            let member_ref = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO linggan_ops_member \
                 (member_ref,email_normalized,display_name,role,state) \
                 VALUES($1,$2,$3,$4,'invited')",
            )
            .bind(member_ref)
            .bind(email)
            .bind(display_name)
            .bind(role)
            .execute(&mut *transaction)
            .await?;
            member_ref
        }
    };
    sqlx::query(
        "UPDATE linggan_ops_invite SET revoked_at=scope_001_now(), revoked_reason='superseded' \
         WHERE member_ref=$1 AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(member_ref)
    .execute(&mut *transaction)
    .await?;
    let invite_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_invite \
         (invite_ref,member_ref,token_sha256,invited_by_member_ref,expires_at) \
         VALUES($1,$2,$3,$4,scope_001_now()+make_interval(secs => $5))",
    )
    .bind(invite_ref)
    .bind(member_ref)
    .bind(digest.as_slice())
    .bind(member.member_ref)
    .bind(INVITE_TTL_SECONDS as f64)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Some((invite_ref, member_ref)))
}

pub enum InvitationAcceptance {
    Accepted(Uuid),
    AlreadyAccepted,
    Gone,
}

pub async fn accept_invitation(
    database: &Database,
    digest: [u8; 32],
    password_hash: String,
    session: [u8; 32],
) -> Result<InvitationAcceptance, sqlx::Error> {
    let mut transaction = database.pool().begin().await?;
    let member_ref = sqlx::query_scalar::<_, Uuid>(
        "SELECT member_ref FROM linggan_ops_invite WHERE token_sha256=$1",
    )
    .bind(digest.as_slice())
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(member_ref) = member_ref else {
        return Ok::<_, sqlx::Error>(InvitationAcceptance::Gone);
    };
    let member_state: String =
        sqlx::query_scalar("SELECT state FROM linggan_ops_member WHERE member_ref=$1 FOR UPDATE")
            .bind(member_ref)
            .fetch_one(&mut *transaction)
            .await?;
    let (invite_ref, accepted, unavailable) = sqlx::query_as::<_, (Uuid, bool, bool)>(
        "SELECT invite_ref, accepted_at IS NOT NULL,
                    (revoked_at IS NOT NULL OR expires_at <= scope_001_now())
               FROM linggan_ops_invite WHERE token_sha256=$1 FOR UPDATE",
    )
    .bind(digest.as_slice())
    .fetch_one(&mut *transaction)
    .await?;
    if accepted || member_state == "active" {
        return Ok(InvitationAcceptance::AlreadyAccepted);
    }
    if unavailable || member_state != "invited" {
        return Ok(InvitationAcceptance::Gone);
    }
    sqlx::query(
            "UPDATE linggan_ops_member SET state='active', password_hash=$2, activated_at=scope_001_now(), version=version+1 \
             WHERE member_ref=$1 AND state='invited'",
        )
        .bind(member_ref)
        .bind(&password_hash)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
            "UPDATE linggan_ops_invite SET accepted_at=scope_001_now() WHERE invite_ref=$1 AND accepted_at IS NULL",
        )
        .bind(invite_ref)
        .execute(&mut *transaction)
        .await?;
    issue_session_transaction(&mut transaction, member_ref, session).await?;
    transaction.commit().await?;
    Ok(InvitationAcceptance::Accepted(member_ref))
}
