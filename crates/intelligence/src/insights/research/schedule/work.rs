use crate::research_text::content_hash;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::{
    Change,
    need::{self, Need},
};

pub(super) fn required(purpose: &str, role: &str) -> &'static [&'static str] {
    if purpose == "operating" && role == "primary" {
        &["conclusion", "construction"]
    } else {
        &["expression"]
    }
}

pub(super) fn auto_allowed(purpose: &str, role: &str, qualified: bool) -> bool {
    qualified && (role == "primary" || purpose == "expression")
}

pub(super) struct Materials {
    pub digest: String,
    pub has_text: bool,
    has_local_expression_input: bool,
}

pub(super) async fn materials(conn: &mut PgConnection, work: Uuid) -> sqlx::Result<Materials> {
    let row = sqlx::query(include_str!("material.sql"))
        .bind(work)
        .fetch_one(conn)
        .await?;
    let title: Option<&str> = row.try_get("title")?;
    let body: Option<&str> = row.try_get("body")?;
    let images: Value = row.try_get("images")?;
    let transcripts: Option<Value> = row.try_get("transcripts")?;
    // Keep existing text/image identities stable. A selected transcript adds
    // an immutable reading reference, never a fabricated body.
    let basis = match &transcripts {
        Some(readings) => json!(["a-material.transcript.v1", title, body, images, readings]),
        None => json!(["a-material.v1", title, body, images]),
    };
    Ok(Materials {
        digest: content_hash(&basis.to_string()),
        has_local_expression_input: title
            .is_some_and(super::super::supply::has_local_expression_input),
        has_text: transcripts.is_some()
            || [title, body]
                .into_iter()
                .flatten()
                .any(|text| !text.trim().is_empty()),
    })
}

pub(super) async fn plan(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    revision: i32,
    slots: &[&str],
    auto: bool,
) -> sqlx::Result<Vec<(Uuid, String)>> {
    let requests = eligible_members(conn, change, profile, slots).await?;
    let request_ids: Vec<_> = requests.iter().map(|(id, _)| *id).collect();
    let material = materials(conn, change.work).await?;
    let expression = if slots.contains(&"conclusion")
        && (((auto || !requests.is_empty()) && material.has_local_expression_input)
            || sqlx::query_scalar::<_, bool>(include_str!("existing_expression.sql"))
                .bind(change.domain)
                .bind(change.work)
                .bind(profile)
                .fetch_one(&mut *conn)
                .await?)
    {
        Some(profile)
    } else {
        None
    };
    sqlx::query(include_str!("end_demands.sql"))
        .bind(profile)
        .bind(&request_ids)
        .bind(auto)
        .bind(slots)
        .bind(expression)
        .execute(&mut *conn)
        .await?;

    let mut selected = Vec::new();
    if auto || !requests.is_empty() || expression.is_some() {
        let target = change.work.to_string();
        let input = material.digest;
        for slot in slots
            .iter()
            .copied()
            .filter(|slot| {
                auto || requests
                    .iter()
                    .any(|(_, component)| component.as_deref().is_none_or(|key| key == *slot))
            })
            .chain(expression.iter().map(|_| "expression"))
        {
            let (id, state) = need::record(
                conn,
                change,
                profile,
                revision,
                &Need {
                    lane: "A",
                    target: &target,
                    question: slot,
                    input: &input,
                    context: "",
                    state: "pending",
                    reason: None,
                    detail: &json!({}),
                },
            )
            .await?;
            let members: Vec<_> = requests
                .iter()
                .filter(|(_, component)| {
                    slots.contains(&slot) && component.as_deref().is_none_or(|key| key == slot)
                })
                .map(|(id, _)| *id)
                .collect();
            sqlx::query(
                "INSERT INTO insights_research_demand AS d
                 (need_ref,source_kind,source_ref,request_ref,component_key,required)
                 SELECT $1,'member',r,r,$4,true FROM unnest($2::uuid[]) r
                 UNION ALL SELECT $1,'auto',$3,NULL::uuid,$4,false WHERE $5
                 UNION ALL SELECT $1,'existing',$6,NULL::uuid,$4,false WHERE $6::uuid IS NOT NULL
                 ON CONFLICT(source_kind,source_ref,need_ref,component_key)
                 DO UPDATE SET state='active',ended_at=NULL WHERE d.state<>'active'",
            )
            .bind(id)
            .bind(members)
            .bind(profile)
            .bind(slot)
            .bind(auto && slots.contains(&slot))
            .bind(expression.filter(|_| slot == "expression"))
            .execute(&mut *conn)
            .await?;
            let eligibility_only = matches!(
                change.kind.as_str(),
                "profile" | "request" | "plan" | "material" | "history_work"
            );
            if state == "pending" || !eligibility_only {
                selected.push((id, slot.into()));
            }
        }
    }
    sqlx::query(include_str!("cancel_needs.sql"))
        .bind(profile)
        .execute(conn)
        .await?;
    Ok(selected)
}

async fn eligible_members(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    slots: &[&str],
) -> sqlx::Result<Vec<(Uuid, Option<String>)>> {
    let request_rows = sqlx::query(
        "SELECT q.request_ref,q.requested_component,
          (m.state='active' AND (m.role='admin' OR EXISTS(SELECT FROM linggan_cli_research g
             WHERE g.member_ref=q.member_ref AND g.domain_ref=$2 AND g.revoked_at IS NULL))) IS TRUE AS allowed,
          ARRAY(SELECT DISTINCT d.component_key FROM insights_research_demand d
            WHERE d.request_ref=q.request_ref AND d.required ORDER BY d.component_key) AS frozen
         FROM insights_research_request q JOIN linggan_ops_member m USING(member_ref)
         JOIN insights_research_active_scope s ON s.domain_ref=$2
         WHERE q.profile_ref=$1 AND q.status='pending' AND NOT q.historical AND q.created_at>=s.enabled_at
         ORDER BY q.request_ref FOR UPDATE OF q",
    )
    .bind(profile)
    .bind(change.domain)
    .fetch_all(&mut *conn)
    .await?;
    let mut requests = Vec::new();
    for row in request_rows {
        let id: Uuid = row.try_get("request_ref")?;
        let frozen: Vec<String> = row.try_get("frozen")?;
        let component: Option<String> = row.try_get("requested_component")?;
        let required_match = match component.as_deref() {
            Some(component) => {
                slots.contains(&component) && frozen.iter().all(|key| key == component)
            }
            None => frozen.iter().all(|key| slots.contains(&key.as_str())),
        };
        if row.try_get::<bool, _>("allowed")? && required_match {
            requests.push((id, component));
        } else {
            sqlx::query(
                "UPDATE insights_research_request SET status='blocked',ended_at=scope_001_now(),reason=$2
                 WHERE request_ref=$1 AND status='pending'",
            )
            .bind(id)
            .bind(if required_match { "member_permission_lost" } else { "scope_changed" })
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(requests)
}
