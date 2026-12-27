//! Live research permission is narrower than discovery visibility.
use sqlx::{PgConnection, Row};
use uuid::Uuid;

pub(super) struct SourceScope {
    pub role: String,
    pub purpose: Option<String>,
    pub read_enabled: bool,
}

pub(super) async fn source_scope(
    conn: &mut PgConnection,
    domain: Uuid,
    content: Uuid,
) -> sqlx::Result<Option<SourceScope>> {
    let row = sqlx::query(
        "SELECT s.role,p.purpose,coalesce(p.read_enabled,false) AS read_enabled
         FROM insights_external_scope s
         LEFT JOIN LATERAL (
            SELECT purpose,read_enabled FROM insights_research_policy_revision p
            WHERE p.domain_ref=s.domain_ref ORDER BY revision DESC LIMIT 1
         ) p ON true
         WHERE s.domain_ref=$1 AND s.content_public_ref=$2",
    )
    .bind(domain)
    .bind(content)
    .fetch_optional(conn)
    .await?;
    row.map(|row| {
        Ok(SourceScope {
            role: row.try_get("role")?,
            purpose: row.try_get("purpose")?,
            read_enabled: row.try_get("read_enabled")?,
        })
    })
    .transpose()
}

pub(super) async fn authorized_domains(
    conn: &mut PgConnection,
    member: Uuid,
    visible_domains: &[Uuid],
) -> sqlx::Result<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT d.domain_ref FROM observation_domain d
         JOIN linggan_ops_member m ON m.member_ref=$1 AND m.state='active'
         WHERE d.domain_ref=ANY($2) AND d.status='active' AND (
            m.role='admin' OR EXISTS(SELECT FROM linggan_cli_research g
            WHERE g.member_ref=m.member_ref AND g.domain_ref=d.domain_ref AND g.revoked_at IS NULL)
         )",
    )
    .bind(member)
    .bind(visible_domains)
    .fetch_all(conn)
    .await
}

/// Same-domain operating conclusions require a current primary use at both ends.
/// Evidence used as an expression reference may come from another authorized domain.
pub(super) fn permits_use(
    target_domain: Uuid,
    target: &SourceScope,
    source_domain: Uuid,
    source: &SourceScope,
    use_kind: &str,
    role: &str,
) -> bool {
    let expression = role == "expression" || use_kind == "expression";
    if expression {
        return matches!(source.purpose.as_deref(), Some("operating" | "expression"));
    }
    target_domain == source_domain
        && target.purpose.as_deref() == Some("operating")
        && source.purpose.as_deref() == Some("operating")
        && target.role == "primary"
        && source.role == "primary"
}
