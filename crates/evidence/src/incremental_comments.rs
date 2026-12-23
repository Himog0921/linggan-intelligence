//! Scheduled XHS comments use ordinary selected-work runs and their lease checks.
//! A run never mints an authorization. Only an explicit, current batch grant applies.
use linggan_contracts::Capacity;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(crate) const MARKER: &str = "incremental_comments";

pub async fn capacity_block(
    tx: &mut Transaction<'_, Postgres>,
    station: Uuid,
) -> Result<Option<&'static str>, sqlx::Error> {
    let install = sqlx::query_scalar::<_, Uuid>(
        "SELECT installation_ref FROM plugin_installation
         WHERE station_ref=$1 AND superseded_at IS NULL",
    )
    .bind(station)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(install) = install else {
        return Ok(Some("station_unavailable"));
    };
    let capacity = crate::collection_control::revalidate_frozen_capacity_in(
        tx,
        "xhs",
        "deep_archive",
        &[
            "content_detail",
            "comments",
            "replies",
            "media_slots",
            "collection.single_run.v1",
            "collection.all_public.v1",
        ],
        station,
        install,
        None,
        None,
        true,
    )
    .await?;
    Ok(match capacity.capacity {
        // A manual run can make a first account observation on its task page.
        // Scheduled work waits for an authenticated passive observation.
        Capacity::Available { .. } if capacity.eligibility_ref.is_none() => {
            Some("account_observation_missing")
        }
        Capacity::Available { .. } => None,
        Capacity::Unavailable { reason_code, .. } => Some(reason_code.as_str()),
        _ => Some("capacity_unknown"),
    })
}

/// The station charges distinct works. Once the last permitted detail has
/// been accepted, its already leased comments and replies cost no extra work.
/// A different lease, grant, day or work cannot carry that credit forward.
pub(crate) async fn charged_detail(
    tx: &mut Transaction<'_, Postgres>,
    lease: Uuid,
    station: Uuid,
    installation: Uuid,
) -> Result<bool, sqlx::Error> {
    if !sqlx::query_scalar::<_, bool>(
        "SELECT to_regprocedure('collection_comment_run_allowed(uuid,uuid)') IS NOT NULL",
    )
    .fetch_one(&mut **tx)
    .await?
    {
        return Ok(false);
    }
    sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT 1 FROM collection_work_order_lease l
           JOIN collection_work_order w USING(work_order_ref)
           JOIN collection_admission_decision d USING(decision_ref)
           JOIN collection_run_order o USING(work_order_ref)
           JOIN collection_run r ON r.run_ref=o.run_ref AND r.authorization_ref=d.authorization_ref
           JOIN collection_work_order_lease_task t USING(lease_ref)
           JOIN linggan_runtime_capture_package k ON k.task_id=t.task_id
           JOIN plugin_installation i ON i.installation_ref=w.installation_ref
               AND i.install_key=k.producer_instance_id::text
           JOIN linggan_runtime_submission_receipt a USING(package_ref)
           JOIN linggan_material_content_detail c ON c.package_ref=k.package_ref
               AND c.content_public_ref=o.content_public_ref
           JOIN linggan_runtime_record_disposition e ON e.package_ref=c.package_ref
               AND e.record_ordinal=c.record_ordinal AND e.disposition='accepted_for_library_content'
           WHERE l.lease_ref=$1 AND l.station_ref=$2 AND w.installation_ref=$3
             AND l.released_at IS NULL AND l.expires_at>scope_001_now()
             AND a.material_admission='ACCEPTED' AND t.execution_state='completed'
             AND e.created_at>=date_trunc('day',scope_001_now() AT TIME ZONE 'Asia/Shanghai')
                        AT TIME ZONE 'Asia/Shanghai'
             AND o.stage='comments' AND r.discovery_reason=$4
             AND collection_comment_run_allowed(r.run_ref,$3))",
    )
    .bind(lease)
    .bind(station)
    .bind(installation)
    .bind(MARKER)
    .fetch_one(&mut **tx)
    .await
}

pub async fn start(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    target_new_count: i32,
    auth: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let run = Uuid::new_v4();
    let target = Uuid::new_v4();
    let input = crate::collection_run::CreateRun {
        idempotency_key: run,
        domain_ref: domain,
        source: crate::collection_run::RunSource::SelectedWorks {
            work_refs: vec![work],
        },
        ranking: None,
        work_limit: 1,
        comment_mode: crate::collection_run::CommentMode::UpTo,
        comment_target: Some(target_new_count),
    };
    let fingerprint =
        crate::collection_run::hash(&input).map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    let role: String = sqlx::query_scalar(
        "SELECT e.role FROM insights_external_scope e
         JOIN collection_comment_active_grant g USING(domain_ref)
         WHERE e.content_public_ref=$1 AND e.domain_ref=$2 AND g.authorization_ref=$3",
    )
    .bind(work)
    .bind(domain)
    .bind(auth)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO collection_run(run_ref,idempotency_key,request_hash,domain_ref,source_kind,
           name,work_limit,comment_mode,comment_target,authorization_ref,discovery_reason)
         VALUES($1,$1,$2,$3,'selected_works','洞察 · 评论增量',1,'up_to',$4,$5,$6)",
    )
    .bind(run)
    .bind(fingerprint)
    .bind(domain)
    .bind(target_new_count)
    .bind(auth)
    .bind(MARKER)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,
           display_name,source,purpose_kind,purpose_run_ref)
         VALUES($1,'xhs','keyword',$2,'洞察 · 评论增量','scheduled','single_run',$3)",
    )
    .bind(target)
    .bind(format!("single-run:{run}"))
    .bind(run)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,$3)",
    )
    .bind(domain)
    .bind(target)
    .bind(role)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO collection_run_work(run_ref,content_public_ref,ordinal,checkpoint)
                 VALUES($1,$2,1,jsonb_build_object('incrementalComments',true))",
    )
    .bind(run)
    .bind(work)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE collection_run SET scope_frozen_at=scope_001_now(),phase='materials',
                 execution_target_ref=$2 WHERE run_ref=$1",
    )
    .bind(run)
    .bind(target)
    .execute(&mut **tx)
    .await?;
    Ok(run)
}

pub async fn stop(tx: &mut Transaction<'_, Postgres>, run: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE collection_run SET control_intent='stopped',revision=revision+1,
                 updated_at=scope_001_now(),ended_at=scope_001_now()
                 WHERE run_ref=$1 AND discovery_reason=$2 AND control_intent<>'stopped' AND phase<>'ended'")
        .bind(run).bind(MARKER).execute(&mut **tx).await?;
    sqlx::query("UPDATE collection_work_order SET queue_state='cancelled'
                 WHERE queue_state='queued' AND work_order_ref IN (
                   SELECT o.work_order_ref FROM collection_run_order o JOIN collection_run r USING(run_ref)
                   WHERE r.run_ref=$1 AND r.discovery_reason=$2)")
        .bind(run).bind(MARKER).execute(&mut **tx).await?;
    Ok(())
}

pub(crate) async fn allowed(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    installation: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    if crate::selected_collection_run::configured() || !crate::collection_governance_enabled() {
        return Ok(false);
    }
    sqlx::query_scalar("SELECT collection_comment_run_allowed($1,$2)")
        .bind(run)
        .bind(installation)
        .fetch_one(&mut **tx)
        .await
}

/// This index is populated on first *typed* admission, not from raw submitted records.
/// It includes restricted and body-less identities, but never their text.
pub(crate) async fn progress(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    work: Uuid,
) -> Result<(Vec<String>, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT ARRAY(SELECT comment_external_id FROM linggan_material_comment_first_admission
                      WHERE content_public_ref=$2 ORDER BY comment_external_id),
                (SELECT count(*) FROM collection_run_package p
                 JOIN linggan_material_comment_first_admission f ON f.first_package_ref=p.package_ref
                 WHERE p.run_ref=$1 AND f.content_public_ref=$2)",
    ).bind(run).bind(work).fetch_one(&mut **tx).await
}
