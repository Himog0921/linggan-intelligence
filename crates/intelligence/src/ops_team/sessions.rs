use super::*;

pub async fn login_hash(database: &Database, email: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT password_hash FROM linggan_ops_member WHERE email_normalized=$1 AND state='active'",
    )
    .bind(email)
    .fetch_optional(database.pool())
    .await
}

pub async fn login_verified(
    database: &Database,
    email: &str,
    hash: String,
    session: [u8; 32],
) -> Result<Option<AuthenticatedMember>, sqlx::Error> {
    let mut transaction = database.pool().begin().await?;
    let member = sqlx::query_as::<_, (Uuid, String, String, String, bool)>(
        "SELECT member_ref, display_name, role, password_hash, push_cards_only \
             FROM linggan_ops_member \
             WHERE email_normalized=$1 AND state='active' FOR SHARE",
    )
    .bind(email)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(member) = member else {
        return Ok(None);
    };
    // A password change or deactivation during verification must prevent session issuance.
    if member.3 != hash {
        return Ok(None);
    }
    issue_session_transaction(&mut transaction, member.0, session).await?;
    transaction.commit().await?;
    Ok(Some(member_identity(
        member.0, member.1, member.2, member.4,
    )))
}

pub async fn credential_hash(
    database: &Database,
    member_ref: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT password_hash FROM linggan_ops_member WHERE member_ref=$1 AND state='active'",
    )
    .bind(member_ref)
    .fetch_optional(database.pool())
    .await
}

pub enum PasswordChange {
    Changed,
    InvalidCredentials,
}

pub async fn change_password(
    database: &Database,
    member_ref: Uuid,
    hash: String,
    password_hash: String,
    session: [u8; 32],
) -> Result<PasswordChange, sqlx::Error> {
    let mut transaction = database.pool().begin().await?;
    let stored = sqlx::query_as::<_, (String, String)>(
        "SELECT password_hash, state FROM linggan_ops_member WHERE member_ref=$1 FOR UPDATE",
    )
    .bind(member_ref)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((current_hash, state)) = stored else {
        return Ok(PasswordChange::InvalidCredentials);
    };
    if state != "active" || current_hash != hash {
        return Ok(PasswordChange::InvalidCredentials);
    }
    sqlx::query(
            "UPDATE linggan_ops_member SET password_hash=$2, version=version+1 WHERE member_ref=$1 AND state='active'",
        )
        .bind(member_ref)
        .bind(password_hash)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
            "UPDATE linggan_ops_session SET revoked_at=scope_001_now(), revoked_reason='credential_reset' \
             WHERE member_ref=$1 AND revoked_at IS NULL",
        )
        .bind(member_ref)
        .execute(&mut *transaction)
        .await?;
    // A reset link issued before this change must not override the password just chosen.
    sqlx::query(
            "UPDATE linggan_ops_password_reset SET revoked_at=scope_001_now(), revoked_reason='superseded' \
             WHERE member_ref=$1 AND consumed_at IS NULL AND revoked_at IS NULL",
        )
        .bind(member_ref)
        .execute(&mut *transaction)
        .await?;
    issue_session_transaction(&mut transaction, member_ref, session).await?;
    transaction.commit().await?;
    Ok(PasswordChange::Changed)
}

pub async fn logout(database: &Database, digest: [u8; 32]) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE linggan_ops_session SET revoked_at=scope_001_now(), revoked_reason='logout' \
             WHERE token_sha256=$1 AND revoked_at IS NULL",
    )
    .bind(digest.as_slice())
    .execute(database.pool())
    .await
    .map(|_| ())
}

pub async fn current_member(
    database: &Database,
    digest: [u8; 32],
) -> Result<Option<AuthenticatedMember>, sqlx::Error> {
    let member = sqlx::query_as::<_, (Uuid, String, String, Uuid, bool)>(
        "SELECT member.member_ref, member.display_name, member.role, session.session_ref, member.push_cards_only \
         FROM linggan_ops_session AS session \
         JOIN linggan_ops_member AS member ON member.member_ref=session.member_ref \
         WHERE session.token_sha256=$1 AND session.revoked_at IS NULL \
           AND session.expires_at > scope_001_now() AND member.state='active'",
    )
    .bind(digest.as_slice())
    .fetch_optional(database.pool())
    .await
?;
    let Some(member) = member else {
        return Ok(None);
    };
    // Activity tracking is best effort when a write holds a shared session lock.
    // Session revocation is checked above and again by each protected write.
    sqlx::query(
        "WITH touch AS (
            SELECT session_ref FROM linggan_ops_session
             WHERE token_sha256=$1 AND revoked_at IS NULL FOR UPDATE SKIP LOCKED
         )
         UPDATE linggan_ops_session session SET last_seen_at=scope_001_now()
           FROM touch WHERE session.session_ref=touch.session_ref",
    )
    .bind(digest.as_slice())
    .execute(database.pool())
    .await?;
    Ok(Some(AuthenticatedMember {
        session_ref: Some(member.3),
        push_cards_only: member.4,
        member_ref: member.0,
        display_name: member.1,
        role: member.2,
    }))
}
