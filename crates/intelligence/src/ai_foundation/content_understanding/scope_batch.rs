//! Private to one input transaction. A work can occur in several groups at
//! different times. Keep its complete, ordered card history per group.
use super::*;
use sqlx::postgres::PgRow;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct ScopeCards {
    pub(super) rows: Vec<PgRow>,
    pub(super) videos: BTreeSet<Uuid>,
}

pub(crate) async fn prefetch_cards(
    tx: &mut Transaction<'_, Postgres>,
    groups: &[(&str, Vec<Uuid>)],
) -> Result<Vec<ScopeCards>, sqlx::Error> {
    let mut results = Vec::with_capacity(groups.len());
    let mut scopes = Vec::new();
    let mut works = Vec::new();
    let mut times = Vec::new();
    for (index, (time, ids)) in groups.iter().enumerate() {
        results.push(ScopeCards::default());
        for work in ids {
            scopes.push(index as i32);
            works.push(*work);
            times.push(*time);
        }
    }
    if works.is_empty() {
        return Ok(results);
    }
    // Sort before extracting the card. PostgreSQL can carry the original
    // TOAST pointers through the sort instead of materialising every card.
    let cards = concat!(
            "SELECT n,work_ref,request_ref,result->'card' AS card,material_snapshot_identity,input_manifest
             FROM (SELECT s.n,core.work_ref,core.request_ref,core.created_at,core.result,
                          core.material_snapshot_identity,request.input_manifest ",
            include_str!("scope_cards.sql"),
            " OFFSET 0) ordered ORDER BY n,work_ref,created_at DESC,request_ref DESC"
        );
    let rows = sqlx::query(cards)
        .bind(&scopes)
        .bind(&works)
        .bind(&times)
        .bind(METHOD)
        .fetch_all(&mut **tx)
        .await?;
    scopes.clear();
    works.clear();
    times.clear();
    for row in rows {
        let n = row.get::<i32, _>("n");
        let work = row.get::<Uuid, _>("work_ref");
        if scopes.last() != Some(&n) || works.last() != Some(&work) {
            scopes.push(n);
            works.push(work);
            times.push(groups[n as usize].0);
        }
        results[n as usize].rows.push(row);
    }
    if !works.is_empty() {
        // Video ranks ahead of every normal detail in the single-scope
        // reader. Only existence of an admitted video at this cutoff matters.
        // Extract the raw record once before testing its different fields.
        // OFFSET 0 keeps the JSON extraction behind a projection boundary
        // without spooling all of the raw, often large payloads to disk.
        let video_query = concat!(
            "SELECT DISTINCT n,work_ref FROM (",
            include_str!("scope_video_inputs.sql"),
            " OFFSET 0) raw WHERE ",
            include_str!("captured_video.sql")
        );
        let videos = sqlx::query_as::<_, (i32, Uuid)>(video_query)
            .bind(&scopes)
            .bind(&works)
            .bind(&times)
            .fetch_all(&mut **tx)
            .await?;
        for (n, work) in videos {
            results[n as usize].videos.insert(work);
        }
    }
    Ok(results)
}
