use super::*;

pub async fn approve(
    db: &Database,
    actor: &AuthenticatedMember,
    hash: [u8; 32],
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM linggan_cli_approval WHERE expires_at<=scope_001_now()")
        .execute(db.pool())
        .await?;
    let result=sqlx::query("INSERT INTO linggan_cli_approval(challenge,session_ref,expires_at) VALUES($1,$2,scope_001_now()+interval '90 seconds') ON CONFLICT DO NOTHING")
        .bind(hash.as_slice()).bind(actor.session_ref).execute(db.pool()).await?;
    Ok(result.rows_affected() == 1)
}

pub async fn exchange(
    db: &Database,
    challenge: [u8; 32],
    session: [u8; 32],
) -> Result<bool, sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    let actor: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM linggan_cli_approval a USING linggan_ops_session s, linggan_ops_member m
        WHERE a.challenge=$1 AND a.expires_at>scope_001_now() AND a.session_ref=s.session_ref
        AND s.expires_at>scope_001_now() AND s.revoked_at IS NULL
        AND m.member_ref=s.member_ref AND m.state='active' RETURNING s.member_ref",
    )
    .bind(challenge.as_slice())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(actor) = actor else { return Ok(false) };
    issue_session_transaction(&mut tx, actor, session).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn domains(
    db: &Database,
    actor: &AuthenticatedMember,
) -> Result<Vec<Value>, sqlx::Error> {
    let domains:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('domainRef',d.domain_ref,'name',d.name,'keywordBatch',true)
        FROM observation_domain d WHERE status='active' AND ($1 OR EXISTS (SELECT 1 FROM linggan_cli_research g
        WHERE g.member_ref=$2 AND g.domain_ref=d.domain_ref AND g.revoked_at IS NULL)) ORDER BY name")
        .bind(actor.role=="admin").bind(actor.member_ref).fetch_all(db.pool()).await?;
    Ok(domains)
}

pub async fn grants(pool: &sqlx::PgPool) -> Result<(Vec<Value>, Vec<Value>), sqlx::Error> {
    let items:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('memberRef',g.member_ref,'domainRef',g.domain_ref,'displayName',m.display_name,'name',d.name)
        FROM linggan_cli_research g JOIN linggan_ops_member m USING(member_ref)
        JOIN observation_domain d USING(domain_ref) WHERE revoked_at IS NULL ORDER BY granted_at DESC")
        .fetch_all(pool).await?;
    let members:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('memberRef',member_ref,'displayName',display_name,'email',email_normalized)
        FROM linggan_ops_member WHERE state='active' AND role<>'admin' ORDER BY display_name")
        .fetch_all(pool).await?;
    Ok((items, members))
}

pub async fn set_grant(
    pool: &sqlx::PgPool,
    actor: Uuid,
    member: Uuid,
    domain: Uuid,
    enabled: bool,
) -> Result<bool, sqlx::Error> {
    let r = if enabled {
        sqlx::query("INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
            SELECT $4,$1,$2,$3 WHERE EXISTS (SELECT 1 FROM linggan_ops_member WHERE member_ref=$1 AND state='active' AND role<>'admin')
            AND EXISTS (SELECT 1 FROM observation_domain WHERE domain_ref=$2 AND status='active') ON CONFLICT DO NOTHING")
            .bind(member).bind(domain).bind(actor).bind(Uuid::new_v4()).execute(pool).await
    } else {
        sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$3 WHERE member_ref=$1 AND domain_ref=$2 AND revoked_at IS NULL")
            .bind(member).bind(domain).bind(actor).execute(pool).await
    }?;
    Ok(r.rows_affected() == 1)
}
