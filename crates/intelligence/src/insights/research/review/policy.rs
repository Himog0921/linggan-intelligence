use super::super::write::{self, PolicyCommand, WriteOutcome};
use super::*;
use crate::research_text::content_hash;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyUpdate {
    preview: String,
    previous_policy_ref: Option<Uuid>,
    purpose: String,
    read_enabled: bool,
    reason: String,
}

async fn preview(v: &Viewer, domain: Uuid) -> Result<Value> {
    if v.members.is_some() {
        return Err(ReadError::Forbidden);
    }
    if !v.domains.contains(&domain) {
        return Err(ReadError::NotVisible);
    }
    let mut data:Value=sqlx::query_scalar("SELECT jsonb_build_object(
        'domain_ref',d.domain_ref,'policy_ref',p.policy_ref,'revision',p.revision,
        'purpose',p.purpose,'read_enabled',p.read_enabled,'dispatch_enabled',coalesce(p.dispatch_enabled,false),
        'dispatch_approval',approval.snapshot,
        'impact',jsonb_build_object(
            'profiles',(SELECT count(*)::text FROM insights_note_semantic_profile
               WHERE domain_ref=d.domain_ref AND visible AND source_kind='external_material'),
            'tasks',(SELECT count(*)::text FROM insights_research_object WHERE domain_ref=d.domain_ref AND kind='task'),
            'materials',(SELECT count(*)::text FROM insights_research_object WHERE domain_ref=d.domain_ref AND kind='material'),
            'enabled_scope',EXISTS(SELECT FROM insights_research_active_scope WHERE domain_ref=d.domain_ref)))
        FROM observation_domain d JOIN linggan_ops_member m ON m.member_ref=$1 AND m.state='active' AND m.role='admin'
        LEFT JOIN LATERAL (SELECT * FROM insights_research_policy_revision p
            WHERE p.domain_ref=d.domain_ref ORDER BY revision DESC LIMIT 1) p ON true
        LEFT JOIN LATERAL (
            SELECT jsonb_build_object(
              'state',CASE WHEN a.stopped_at IS NOT NULL THEN 'stopped'
                 WHEN a.ends_at<=clock_timestamp() THEN 'expired'
                 WHEN a.policy_revision IS DISTINCT FROM p.revision OR NOT EXISTS(
                     SELECT FROM insights_research_active_scope scope
                     WHERE scope.domain_ref=a.domain_ref AND scope.policy_revision=a.policy_revision
                 ) OR NOT EXISTS(SELECT FROM linggan_ops_member approver
                     WHERE approver.member_ref=a.approved_by AND approver.role='admin' AND approver.state='active')
                    THEN 'invalidated'
                 WHEN greatest(a.starts_at,a.approved_at)>clock_timestamp() THEN 'scheduled'
                 ELSE 'active' END,
              'starts_at',greatest(a.starts_at,a.approved_at),'ends_at',a.ends_at,
              'stopped_at',a.stopped_at,'stop_reason',a.stop_reason) AS snapshot
            FROM insights_research_dispatch_approval a WHERE a.domain_ref=d.domain_ref
            ORDER BY (a.stopped_at IS NULL) DESC,a.approved_at DESC,a.approval_ref DESC LIMIT 1
        ) approval ON true
        WHERE d.domain_ref=$2 AND d.status='active'")
        .bind(v.member).bind(domain).fetch_optional(v.db.pool()).await?.ok_or(ReadError::NotVisible)?;
    data["preview"] = json!(content_hash(&json!([v.member, data]).to_string()));
    Ok(data)
}

pub async fn policy(v: &Viewer, domain: Uuid, change: Option<PolicyUpdate>) -> Result<Value> {
    let current = preview(v, domain).await?;
    let Some(c) = change else { return Ok(current) };
    if current["preview"] != c.preview || current["policy_ref"] != json!(c.previous_policy_ref) {
        return Err(ReadError::VersionChanged);
    }
    if !valid(&c.reason)
        || current["purpose"] == c.purpose && current["read_enabled"] == c.read_enabled
    {
        return Err(ReadError::Invalid);
    }
    let cmd = PolicyCommand {
        event_key: format!("policy-review:{}", Uuid::new_v4()),
        actor_ref: v.member,
        domain_ref: domain,
        previous_policy_ref: c.previous_policy_ref,
        purpose: c.purpose,
        read_enabled: c.read_enabled,
        dispatch_enabled: false,
        reason: c.reason.trim().into(),
    };
    let saved = match write::record_policy(&v.db, &cmd).await? {
        WriteOutcome::Accepted(r) => r,
        WriteOutcome::Conflict => return Err(ReadError::VersionChanged),
        WriteOutcome::Rejected("invalid_actor_or_event") => return Err(ReadError::Forbidden),
        _ => return Err(ReadError::Invalid),
    };
    let after = preview(v, domain).await?;
    if after["policy_ref"] != json!(saved) {
        return Err(ReadError::VersionChanged);
    }
    Ok(after)
}
