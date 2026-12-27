use super::publish::Receipt;
use sqlx::PgConnection;
use uuid::Uuid;

pub(super) async fn bind_in(
    conn: &mut PgConnection,
    need: Uuid,
    unit: Uuid,
) -> sqlx::Result<Option<Receipt>> {
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "WITH returned AS (
           SELECT j.job_ref,j.batch_ref,j.item_ref,j.method,j.lane,r.invocation_ref
           FROM insights_research_dispatch_job j JOIN insights_research_dispatch_receipt r USING(job_ref)
           WHERE j.job_ref=$2 AND r.state='returned'
         ), added AS (
           INSERT INTO insights_research_binding(need_ref,producer_kind,command_ref,supplier_request_ref,
              batch_ref,item_ref,method,input_fingerprint,disposition,accepted_result_ref)
           SELECT $1,'research_'||lane,job_ref,job_ref,batch_ref,item_ref,method,job_ref::text,'produced',job_ref
           FROM returned
           ON CONFLICT(need_ref,producer_kind,input_fingerprint) DO NOTHING RETURNING binding_ref
         )
         SELECT binding_ref,invocation_ref FROM added CROSS JOIN returned
         UNION ALL
         SELECT b.binding_ref,r.invocation_ref FROM returned r
         JOIN insights_research_binding b ON b.need_ref=$1 AND b.producer_kind='research_'||r.lane
            AND b.input_fingerprint=r.job_ref::text
         LIMIT 1",
    )
    .bind(need)
    .bind(unit)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|(binding, invocation)| Receipt {
        binding,
        invocation,
        result: unit,
    }))
}
