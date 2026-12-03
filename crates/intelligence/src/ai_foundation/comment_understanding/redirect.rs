//! Merge and revoke append to the redirect history. Neither command rewrites support.
use super::{
    catalog::CatalogProblem,
    consolidation::{Basis, CONSOLIDATION_CONTRACT, Verdict},
    consolidation_queue::ConsolidationMode,
    publish,
};
use crate::ai_foundation::store::{Command, FoundationError};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(crate) async fn lock_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<(), FoundationError> {
    publish::lock_domain_in(tx, domain).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('linggan_comment_problem_redirect:'||$1::uuid::text,0))")
        .bind(domain)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApproveConsolidation {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub invocation_ref: Uuid,
    pub pair_key: String,
}

/// Applies one human-approved, current and structurally supported suggestion.
pub async fn approve_consolidation(
    db: &Database,
    request: &ApproveConsolidation,
) -> Result<Value, FoundationError> {
    let mut command = Command::begin(
        db,
        request.command_ref,
        "comment_consolidation_approve",
        request,
    )
    .await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    if ConsolidationMode::configured() != ConsolidationMode::Normal {
        return Err(FoundationError::AdmissionDenied(vec![
            "comment_consolidation_pilot_scope".into(),
        ]));
    }
    lock_in(&mut command.tx, request.domain_ref).await?;
    let proposal: Option<(sqlx::types::Json<[Uuid; 2]>, Value)> = sqlx::query_as(
        r#"SELECT dispatch.pairs->$3, pair.value->'basis'
         FROM linggan_comment_problem_consolidation_dispatch dispatch
         JOIN linggan_model_invocation invocation USING(invocation_ref)
         JOIN linggan_ai_batch_item item ON item.item_ref=dispatch.item_ref
         JOIN linggan_ai_batch_item_control control ON control.item_ref=item.item_ref AND control.invocation_ref=invocation.invocation_ref
         JOIN linggan_comment_problem_consolidation_batch scope ON scope.batch_ref=item.batch_ref
         CROSS JOIN LATERAL jsonb_array_elements(COALESCE(invocation.result->'pairReceipts','[]')) pair(value)
         WHERE dispatch.invocation_ref=$1 AND scope.domain_ref=$2 AND pair.value->>'pairKey'=$3
           AND dispatch.pairs ? $3 AND dispatch.pairs->$3=pair.value->'problemRefs'
           AND invocation.state='succeeded' AND control.state='succeeded'
           AND invocation.result->>'methodVersion'=$4
           AND pair.value @> '{"status":"decided","verdict":"same","modelVerdict":"same"}'
           AND NOT (item.input_ref ? 'pilotBatchRef')
           AND NOT (item.input_ref @> '{"judgmentOnly":true}')"#,
    )
    .bind(request.invocation_ref)
    .bind(request.domain_ref)
    .bind(&request.pair_key)
    .bind(CONSOLIDATION_CONTRACT)
    .fetch_optional(&mut *command.tx)
    .await?;
    let Some((pair, basis)) = proposal else {
        return Err(FoundationError::NotFound);
    };
    let mut basis: Basis = serde_json::from_value(basis).map_err(|_| FoundationError::Invalid)?;
    let ranked: Vec<CatalogProblem> = sqlx::query(
        "SELECT definition.problem_ref,definition.label,definition.actor,definition.goal,
                definition.barrier,definition.context
         FROM linggan_comment_problem_current current
         JOIN linggan_comment_problem_definition definition USING(problem_ref)
         WHERE current.domain_ref=$1 AND current.problem_ref=ANY($2)
           AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=current.problem_ref)
         ORDER BY current.author_count DESC,definition.created_at,current.problem_ref",
    )
    .bind(request.domain_ref)
    .bind(pair.0.as_slice())
    .fetch_all(&mut *command.tx)
    .await?
    .into_iter()
    .map(CatalogProblem::from_row)
    .collect::<Result<_, _>>()?;
    let [winner, loser] = ranked.as_slice() else {
        return Err(FoundationError::Conflict);
    };
    let (left, right) = if winner.problem_ref == pair.0[0] {
        (winner, loser)
    } else {
        (loser, winner)
    };
    if basis.reconcile(left, right) || basis.verdict() != Verdict::Same {
        return Err(FoundationError::Invalid);
    }
    let (winner, loser) = (winner.problem_ref, loser.problem_ref);
    let redirect: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO linggan_comment_problem_redirect(redirect_ref,from_problem_ref,to_problem_ref,decision_invocation_ref)
         SELECT gen_random_uuid(),$2,$3,$1
         WHERE NOT EXISTS (SELECT 1 FROM linggan_comment_problem_redirect
           WHERE decision_invocation_ref=$1 AND ((from_problem_ref=$2 AND to_problem_ref=$3) OR (from_problem_ref=$3 AND to_problem_ref=$2)))
         RETURNING redirect_ref",
    )
    .bind(request.invocation_ref)
    .bind(loser)
    .bind(winner)
    .fetch_optional(&mut *command.tx)
    .await?;
    let Some(redirect) = redirect else {
        return Err(FoundationError::Conflict);
    };
    sqlx::query("INSERT INTO linggan_opportunity_card_source_event(event_kind,event_key) VALUES('domain',$1)")
        .bind(request.domain_ref.to_string())
        .execute(&mut *command.tx)
        .await?;
    command
        .finish(json!({"redirectRef":redirect,"fromProblemRef":loser,"toProblemRef":winner}))
        .await
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RevokeRedirect {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub redirect_ref: Uuid,
}

pub async fn revoke_redirect(
    db: &Database,
    request: &RevokeRedirect,
) -> Result<Value, FoundationError> {
    let mut command = Command::begin(
        db,
        request.command_ref,
        "comment_problem_redirect_revoke",
        request,
    )
    .await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    lock_in(&mut command.tx, request.domain_ref).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_redirect redirect
         JOIN linggan_comment_problem_definition definition ON definition.problem_ref=redirect.from_problem_ref
         WHERE redirect.redirect_ref=$1 AND definition.domain_ref=$2)",
    )
    .bind(request.redirect_ref)
    .bind(request.domain_ref)
    .fetch_one(&mut *command.tx)
    .await?;
    if !exists {
        return Err(FoundationError::NotFound);
    }
    let inserted = sqlx::query(
        "INSERT INTO linggan_comment_problem_redirect_revocation(redirect_ref,command_ref)
         VALUES($1,$2) ON CONFLICT (redirect_ref) DO NOTHING",
    )
    .bind(request.redirect_ref)
    .bind(request.command_ref)
    .execute(&mut *command.tx)
    .await?;
    command.finish(json!({"redirectRef":request.redirect_ref,"revoked":true,"changed":inserted.rows_affected()==1})).await
}
