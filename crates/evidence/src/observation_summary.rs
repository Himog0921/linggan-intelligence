//! Target-scoped, user-facing observation facts.
//!
//! The Collection target ledger needs one small read model for answers such as
//! “did the latest patrol find anything new?”.  It is deliberately not a new
//! observation store: every value below is calculated from accepted discovery
//! packages already tied to this target's patrol Work Orders.

use crate::ObservationTarget;
use crate::directory_boundary::patrol_scan_qualified_sql;
use linggan_storage_postgres::Database;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PatrolReadState {
    Disabled,
    Waiting,
    Running,
    Normal,
    Partial,
    Blocked,
    Unavailable,
}

#[derive(Debug, Clone, Default)]
pub struct TargetObservationSummary {
    /// How many accepted discovery records the latest successful patrol returned.
    pub latest_hits: Option<i64>,
    /// Of those hits, how many were first seen by this target in that patrol.
    pub latest_new: Option<i64>,
    pub patrol_state: PatrolReadState,
}

impl Default for PatrolReadState {
    fn default() -> Self {
        Self::Unavailable
    }
}

/// Read target-local patrol results in one query.  A target with no qualified
/// successful patrol remains `None` for the two counts: that is different from
/// a successful patrol that found zero works.
pub async fn read_target_observation_summaries(
    database: &Database,
    targets: &[ObservationTarget],
) -> Result<HashMap<Uuid, TargetObservationSummary>, sqlx::Error> {
    let refs = targets
        .iter()
        .map(|target| target.target_ref)
        .collect::<Vec<_>>();
    read_patrol_summaries_for_refs(database, &refs).await
}

/// 只需要目标编号时用这个入口：创作者抽屉按作者键找到目标后，不为了读巡查结果再拼一个
/// 完整的目标对象。统计口径与上面的列表读取完全相同。
pub async fn read_patrol_summaries_for_refs(
    database: &Database,
    refs: &[Uuid],
) -> Result<HashMap<Uuid, TargetObservationSummary>, sqlx::Error> {
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, Option<i64>, Option<i64>, bool, bool, bool, bool)> = sqlx::query_as(concat!(
        "WITH selected AS ( \
             SELECT target_ref,target_kind,monitoring_enabled,lifecycle_state \
             FROM collection_observation_target WHERE target_ref=ANY($1) \
         ), scans AS ( \
             SELECT selected.target_ref,package.package_ref,package.accepted_at, \
                    (receipt.execution_effect='COMPLETED_LIVE_STEP' AND ", patrol_scan_qualified_sql!(), ") AS scan_complete \
             FROM selected \
             JOIN collection_work_order work_order USING(target_ref) \
             JOIN collection_work_order_lease lease USING(work_order_ref) \
             JOIN collection_work_order_lease_task lease_task USING(lease_ref) \
             JOIN linggan_runtime_task task ON task.task_id=lease_task.task_id \
             JOIN linggan_runtime_capture_package package ON package.task_id=task.task_id \
             JOIN linggan_runtime_submission_receipt receipt USING(package_ref) \
             CROSS JOIN LATERAL jsonb_array_elements( \
                 CASE WHEN jsonb_typeof(package.coverage->'layers')='array' \
                      THEN package.coverage->'layers' ELSE '[]'::jsonb END) layer \
             WHERE work_order.lane='patrol' \
               AND package.package_kind=CASE WHEN selected.target_kind='creator' \
                                              THEN 'profile_discovery' ELSE 'discovery_search' END \
               AND package.platform=task.platform \
               AND task.task_spec->'capabilitiesRequested' ? package.package_kind \
               AND layer->>'capability'=package.package_kind \
               AND receipt.material_admission='ACCEPTED' \
         ), successful AS ( \
             SELECT scans.target_ref,scans.package_ref,scans.accepted_at, \
                    row_number() OVER (PARTITION BY scans.target_ref \
                                       ORDER BY scans.accepted_at DESC,scans.package_ref DESC) AS package_rank \
             FROM scans WHERE scans.scan_complete \
         ), latest_scan AS ( \
             SELECT target_ref,scan_complete,row_number() OVER (PARTITION BY target_ref \
                 ORDER BY accepted_at DESC,package_ref DESC) AS scan_rank FROM scans \
         ), latest AS MATERIALIZED ( \
             SELECT target_ref,package_ref,accepted_at FROM successful WHERE package_rank=1 \
         ), earlier_seen AS ( \
             SELECT earlier_order.target_ref,earlier.discovery_kind,earlier.content_public_ref \
             FROM latest \
             JOIN collection_work_order earlier_order ON earlier_order.target_ref=latest.target_ref \
             JOIN collection_work_order_lease earlier_lease USING(work_order_ref) \
             JOIN collection_work_order_lease_task earlier_lease_task USING(lease_ref) \
             JOIN linggan_runtime_task earlier_task ON earlier_task.task_id=earlier_lease_task.task_id \
             JOIN linggan_runtime_capture_package earlier_package ON earlier_package.task_id=earlier_task.task_id \
             JOIN linggan_runtime_submission_receipt earlier_receipt ON earlier_receipt.package_ref=earlier_package.package_ref \
             JOIN linggan_material_discovery_finding earlier ON earlier.package_ref=earlier_package.package_ref \
             WHERE earlier_receipt.material_admission='ACCEPTED' \
               AND earlier_package.accepted_at < latest.accepted_at \
             GROUP BY earlier_order.target_ref,earlier.discovery_kind,earlier.content_public_ref \
         ), latest_counts AS ( \
             SELECT latest.target_ref, \
                    count(finding.content_public_ref) FILTER (WHERE disposition.disposition='accepted_for_library_discovery') AS hits, \
                    count(finding.content_public_ref) FILTER (WHERE disposition.disposition='accepted_for_library_discovery' \
                      AND earlier_seen.content_public_ref IS NULL) AS newly_discovered \
             FROM latest \
             LEFT JOIN linggan_material_discovery_finding finding USING(package_ref) \
             LEFT JOIN linggan_runtime_record_disposition disposition \
               ON disposition.package_ref=finding.package_ref AND disposition.record_ordinal=finding.record_ordinal \
             LEFT JOIN earlier_seen \
               ON earlier_seen.target_ref=latest.target_ref \
              AND earlier_seen.discovery_kind=finding.discovery_kind \
              AND earlier_seen.content_public_ref=finding.content_public_ref \
             GROUP BY latest.target_ref \
         ), active_patrol AS ( \
             SELECT DISTINCT selected.target_ref \
             FROM selected JOIN collection_work_order work_order USING(target_ref) \
             LEFT JOIN collection_work_order_lease lease USING(work_order_ref) \
             WHERE work_order.lane='patrol' \
               AND (work_order.queue_state='queued' OR (lease.released_at IS NULL AND lease.expires_at>scope_001_now())) \
         ), blocked_patrol AS ( \
             -- 「受阻」说的是**现在有事卡着、需要人看一眼**，不是「历史上重试过」。
             -- 派发失败会自动重排队（failure_disposition='requeued'），失败计数是那次
             -- 重试的留痕，会永久留在工单上；只看它 >0 就把重试后成功的工单也判成受阻，
             -- 而且**永不恢复**——这个标记因此从来没有正确工作过：库里有失败计数的
             -- 工单全部已经 completed 或 cancelled，一张卡住的都没有，界面却一直红着。
             -- 一个永远亮的警告等于没有警告，真正卡住时反而看不出来。
             -- 只有仍在队列里或已租出未完成的工单，才谈得上受阻。其中 'queued' 这一支
             -- 实际总被 Running 抢先（active_patrol 也认这个状态、判定顺序又在前），
             -- 留着它是为了把「未结束」这个判据说完整，不是它在起作用。
             SELECT DISTINCT selected.target_ref \
             FROM selected JOIN collection_work_order work_order USING(target_ref) \
             WHERE work_order.lane='patrol' AND work_order.dispatch_failure_count>0 \
               AND work_order.queue_state IN ('queued','leased') \
         ) \
         SELECT selected.target_ref,latest_counts.hits,latest_counts.newly_discovered, \
                selected.monitoring_enabled,active_patrol.target_ref IS NOT NULL, \
                blocked_patrol.target_ref IS NOT NULL, \
                EXISTS (SELECT 1 FROM latest_scan scan WHERE scan.target_ref=selected.target_ref \
                        AND scan.scan_rank=1 AND NOT scan.scan_complete) \
         FROM selected \
         LEFT JOIN latest_counts USING(target_ref) \
         LEFT JOIN active_patrol USING(target_ref) \
         LEFT JOIN blocked_patrol USING(target_ref)"))
    .bind(&refs)
    .fetch_all(database.pool())
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(
                target_ref,
                hits,
                newly_discovered,
                monitoring_enabled,
                running,
                blocked,
                interrupted,
            )| {
                let patrol_state = if !monitoring_enabled {
                    PatrolReadState::Disabled
                } else if running {
                    PatrolReadState::Running
                } else if blocked {
                    PatrolReadState::Blocked
                } else if interrupted {
                    PatrolReadState::Partial
                } else if hits.is_some() {
                    PatrolReadState::Normal
                } else {
                    PatrolReadState::Waiting
                };
                (
                    target_ref,
                    TargetObservationSummary {
                        latest_hits: hits,
                        latest_new: newly_discovered,
                        patrol_state,
                    },
                )
            },
        )
        .collect())
}
