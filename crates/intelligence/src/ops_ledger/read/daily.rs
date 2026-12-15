//! 每日数据 list (OPS-HTTP-001 §3): the latest 200 operator-days. Daily reports are kept per
//! operator, not per business, so the business selection does not narrow them.

use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use super::{
    LATEST_VIEWS_CTE, OpsAsOf, OpsBusiness, OpsReadError, ensure_business, names, read_ops_as_of,
};
use crate::ops_ledger::XHS_HIT_VIEW_THRESHOLD;

pub const OPS_DAILY_LIMIT: i64 = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsDailyItem {
    pub r#ref: Uuid,
    pub source_id: String,
    pub source: &'static str,
    /// Present only for a native row; callers must send it back to replace that row.
    pub native_version: Option<i64>,
    pub business_date: String,
    pub weekday: &'static str,
    pub operator: String,
    /// Native identity or the latest confirmed historical owner. Unresolved rows stay visible.
    pub member_ref: Option<Uuid>,
    pub published: i64,
    /// Null means the operator did not report this metric; it is distinct from a reported zero.
    pub links_opened: Option<i64>,
    /// Null means the operator did not report this metric; it is distinct from a reported zero.
    pub followers_gained: Option<i64>,
    pub push_cards_count: Option<i64>,
    pub push_cards_only: bool,
    pub add_rate: Option<f64>,
    pub hits: i64,
    /// Null means there are no reported follower values for this operator-month yet.
    pub month_followers_gained: Option<i64>,
    pub month_published: i64,
    /// 执行状态 (PAGE-OPS-002 §4): `not_published`, `not_filled`, `push_cards_pending`, `praise`,
    /// `pending_views` or `done`.
    pub execution: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsDailyPage {
    pub as_of: Option<OpsAsOf>,
    pub scope: &'static str,
    pub limit: i64,
    pub operators: Vec<String>,
    pub items: Vec<OpsDailyItem>,
    pub progress: Vec<OpsDailyProgress>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsDailyProgress {
    pub date: String,
    pub weekday: &'static str,
    pub expected: i64,
    pub submitted: i64,
    pub missing: Vec<String>,
}

/// Current production reporting roster. Apply viewer scope and activation date separately.
pub(super) const REPORTING_ROSTER: &str = "reporting_roster AS ( \
    SELECT member_ref,display_name,push_cards_only, \
           (coalesce(activated_at,created_at) AT TIME ZONE 'Asia/Shanghai')::date AS since \
      FROM linggan_ops_member m \
     WHERE state='active' AND NOT ops_test_member \
       AND (push_cards_only OR EXISTS ( \
         SELECT 1 FROM linggan_ops_account a \
          LEFT JOIN linggan_ops_imported_account_status_current os USING(account_ref) \
         WHERE a.current_responsible_member_ref=m.member_ref \
           AND (a.ledger_state='in_ledger' OR a.native_record_state='active') \
           AND coalesce(os.status,a.status)='active' \
       )))";

/// Resolved owners use stable member identity. Only unresolved historical rows are matched by
/// stored display name. The native report takes precedence in cumulative metrics for a member-day.
const DAILY_SQL: &str = "publication_owners AS ( \
    SELECT coalesce(p.native_publisher_member_ref,historical.resolved_member_ref) AS member_ref, \
           p.publisher_name AS unresolved_name, \
           coalesce(p.published_business_date,p.native_published_on) AS business_date, \
           p.platform, lv.view_count \
      FROM linggan_ops_publication p \
      LEFT JOIN latest_views lv ON lv.publication_ref = p.publication_ref \
      LEFT JOIN LATERAL ( \
          SELECT resolution.resolved_member_ref FROM linggan_ops_historical_owner_resolution resolution \
           WHERE p.source_system='content_workbench' AND resolution.publication_ref=p.publication_ref \
           ORDER BY resolution.decided_at DESC,resolution.resolution_ref DESC LIMIT 1 \
      ) historical ON true \
     WHERE NOT EXISTS (SELECT 1 FROM ops_note_rank dup WHERE dup.publication_ref=p.publication_ref AND dup.registration_rank>1)
       AND p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL \
       AND (p.source_system <> 'linggan_native' OR p.native_record_state = 'active')), \
  per_day AS ( \
    SELECT member_ref, CASE WHEN member_ref IS NULL THEN unresolved_name END AS unresolved_name, \
           business_date, count(*) AS published, \
           count(*) FILTER (WHERE platform='xhs' AND view_count >= $2) AS hits, \
           count(*) FILTER (WHERE platform='xhs' AND view_count IS NULL \
                             AND (now() AT TIME ZONE 'Asia/Shanghai')::date - business_date >= 7) AS pending_overdue \
      FROM publication_owners \
     WHERE ($4::uuid[] IS NULL OR member_ref=ANY($4)) \
       AND (member_ref IS NOT NULL OR unresolved_name IS NOT NULL) \
     GROUP BY 1, 2, 3), \
  report_owners AS ( \
    SELECT d.daily_ref, d.source_record_id, d.source_system, d.native_version, d.business_date, \
           d.operator_name, d.links_opened_count, d.followers_gained,d.push_cards_count, \
           (d.push_cards_count IS NOT NULL OR coalesce(member.push_cards_only,false)) AS push_cards_only, \
           coalesce(d.native_member_ref,historical.resolved_member_ref) AS member_ref \
      FROM linggan_ops_daily_report d \
      LEFT JOIN linggan_ops_member member ON member.member_ref=d.native_member_ref \
      LEFT JOIN LATERAL ( \
          SELECT resolution.resolved_member_ref FROM linggan_ops_historical_owner_resolution resolution \
           WHERE d.source_system='content_workbench' AND resolution.daily_ref=d.daily_ref \
           ORDER BY resolution.decided_at DESC,resolution.resolution_ref DESC LIMIT 1 \
      ) historical ON true \
     WHERE d.missing_since_batch_ref IS NULL), \
  days AS ( \
    SELECT d.*, CASE WHEN d.member_ref IS NULL THEN d.operator_name END AS unresolved_name, \
           coalesce(pd.published, 0) AS published, coalesce(pd.hits, 0) AS hits, \
           coalesce(pd.pending_overdue, 0) AS pending_overdue, \
           row_number() OVER (PARTITION BY d.member_ref, CASE WHEN d.member_ref IS NULL THEN d.operator_name END, d.business_date \
                              ORDER BY (d.source_system='linggan_native') DESC, d.daily_ref) AS day_rank \
      FROM report_owners d \
      LEFT JOIN per_day pd ON pd.business_date=d.business_date \
           AND (pd.member_ref=d.member_ref OR (d.member_ref IS NULL AND pd.unresolved_name=d.operator_name)) \
     WHERE ($4::uuid[] IS NULL OR d.member_ref=ANY($4))), \
  daily_totals AS ( \
    SELECT days.*, \
           (sum(followers_gained) FILTER (WHERE day_rank=1 AND push_cards_count IS NULL) OVER month_window)::bigint AS month_followers \
      FROM days \
    WINDOW month_window AS (PARTITION BY member_ref, unresolved_name, date_trunc('month', business_date) \
                            ORDER BY business_date RANGE UNBOUNDED PRECEDING)), \
  recent AS (SELECT * FROM daily_totals WHERE ($1::text IS NULL OR operator_name=$1) \
             ORDER BY business_date DESC, operator_name, daily_ref LIMIT $3) \
  SELECT r.daily_ref,r.source_record_id,r.source_system,r.native_version,r.business_date::text AS business_date, \
         extract(isodow FROM r.business_date)::int AS isodow,r.operator_name,r.member_ref,r.links_opened_count, \
         r.followers_gained,r.push_cards_count,r.push_cards_only,r.published,r.hits,r.pending_overdue,r.month_followers, \
         coalesce(month.published,0)::bigint AS month_published \
    FROM recent r \
    LEFT JOIN LATERAL (SELECT sum(pd.published) AS published FROM per_day pd \
       WHERE (pd.member_ref=r.member_ref OR (r.member_ref IS NULL AND pd.unresolved_name=r.unresolved_name)) \
         AND pd.business_date BETWEEN date_trunc('month',r.business_date)::date AND r.business_date) month ON true \
   ORDER BY r.business_date DESC,r.operator_name,r.daily_ref";

pub async fn read_ops_daily(
    database: &Database,
    business: OpsBusiness,
    operator: Option<&str>,
    limit: Option<i64>,
) -> Result<OpsDailyPage, OpsReadError> {
    read_ops_daily_scoped(database, business, operator, limit, None).await
}

pub async fn read_ops_daily_scoped(
    database: &Database,
    business: OpsBusiness,
    operator: Option<&str>,
    limit: Option<i64>,
    member_refs: Option<&[Uuid]>,
) -> Result<OpsDailyPage, OpsReadError> {
    ensure_business(database, business).await?;
    let operator = operator.map(str::trim).filter(|text| !text.is_empty());
    let limit = limit.unwrap_or(OPS_DAILY_LIMIT);
    let identities = super::OPS_NOTE_IDENTITIES;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {LATEST_VIEWS_CTE}, {identities}, {DAILY_SQL}"
    )))
    .bind(operator)
    .bind(XHS_HIT_VIEW_THRESHOLD)
    .bind(limit)
    .bind(member_refs)
    .fetch_all(database.pool())
    .await?;
    let items = rows.iter().map(item).collect::<Result<Vec<_>, _>>()?;
    let operators = names(
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "WITH {REPORTING_ROSTER} \
             SELECT d.operator_name FROM linggan_ops_daily_report d \
               LEFT JOIN LATERAL ( \
                   SELECT resolved_member_ref FROM linggan_ops_historical_owner_resolution \
                    WHERE d.source_system='content_workbench' AND daily_ref=d.daily_ref \
                    ORDER BY decided_at DESC,resolution_ref DESC LIMIT 1 \
               ) historical ON true \
              WHERE d.missing_since_batch_ref IS NULL \
                AND EXISTS (SELECT 1 FROM linggan_ops_member active WHERE active.state='active' AND NOT active.ops_test_member \
                  AND (active.member_ref=coalesce(d.native_member_ref,historical.resolved_member_ref) \
                    OR (d.source_system='content_workbench' AND historical.resolved_member_ref IS NULL \
                      AND active.display_name=d.operator_name))) \
                AND ($1::uuid[] IS NULL OR coalesce(d.native_member_ref,historical.resolved_member_ref)=ANY($1)) \
              UNION SELECT r.display_name FROM reporting_roster r WHERE ($1::uuid[] IS NULL OR r.member_ref=ANY($1)) \
              ORDER BY 1"
        )))
        .bind(member_refs)
        .fetch_all(database.pool())
        .await?,
    )?;
    let progress = read_daily_progress(database, &items, operator, member_refs, limit).await?;
    Ok(OpsDailyPage {
        as_of: read_ops_as_of(database).await?,
        scope: "all_businesses",
        limit,
        operators,
        items,
        progress,
    })
}

async fn read_daily_progress(
    database: &Database,
    items: &[OpsDailyItem],
    operator: Option<&str>,
    member_refs: Option<&[Uuid]>,
    limit: i64,
) -> Result<Vec<OpsDailyProgress>, OpsReadError> {
    let dates: Vec<&str> = items.iter().filter(|item| item.source == "native")
        .map(|item| item.business_date.as_str()).collect();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {REPORTING_ROSTER}, \
              clock AS (SELECT (now() AT TIME ZONE 'Asia/Shanghai')::date AS today, \
                    (SELECT min(business_date) FROM linggan_ops_daily_report WHERE source_system='linggan_native') AS since), \
              recent AS (SELECT business_date FROM linggan_ops_daily_report \
                          WHERE source_system='linggan_native' AND missing_since_batch_ref IS NULL \
                            AND ($3::uuid[] IS NULL OR native_member_ref=ANY($3)) \
                          ORDER BY business_date DESC LIMIT $4), \
              days AS (SELECT date::date FROM unnest($1::text[]) AS date \
                       UNION SELECT business_date FROM recent \
                       UNION SELECT day FROM clock, LATERAL (VALUES (today),(today-1)) AS latest(day) WHERE day>=since), \
              reports AS (SELECT days.date,r.display_name,CASE WHEN r.push_cards_only THEN d.push_cards_count IS NOT NULL \
                    ELSE d.push_cards_count IS NULL AND (d.links_opened_count IS NOT NULL OR d.followers_gained IS NOT NULL) END AS submitted \
                 FROM days JOIN reporting_roster r ON r.since<=days.date \
                 LEFT JOIN linggan_ops_daily_report d ON d.native_member_ref=r.member_ref AND d.business_date=days.date \
                     AND d.source_system='linggan_native' AND d.missing_since_batch_ref IS NULL \
                WHERE ($2::text IS NULL OR r.display_name=$2) AND ($3::uuid[] IS NULL OR r.member_ref=ANY($3))) \
         SELECT date::text AS date,extract(isodow FROM date)::int AS isodow,count(*) AS expected, \
                count(*) FILTER (WHERE submitted) AS submitted, \
                coalesce(array_agg(display_name ORDER BY display_name) FILTER (WHERE NOT submitted),ARRAY[]::text[]) AS missing \
           FROM reports GROUP BY date ORDER BY date DESC"
    )))
    .bind(&dates)
    .bind(operator)
    .bind(member_refs)
    .bind(limit)
    .fetch_all(database.pool())
    .await?;
    rows.iter().map(|row| Ok(OpsDailyProgress {
        date: row.try_get("date")?,
        weekday: weekday(row.try_get("isodow")?),
        expected: row.try_get("expected")?,
        submitted: row.try_get("submitted")?,
        missing: row.try_get("missing")?,
    })).collect()
}

fn item(row: &sqlx::postgres::PgRow) -> Result<OpsDailyItem, OpsReadError> {
    let links: Option<i32> = row.try_get("links_opened_count")?;
    let followers: Option<i32> = row.try_get("followers_gained")?;
    let links = links.map(i64::from);
    let followers = followers.map(i64::from);
    let push_cards: Option<i32> = row.try_get("push_cards_count")?;
    let push_cards_only: bool = row.try_get("push_cards_only")?;
    Ok(OpsDailyItem {
        r#ref: row.try_get("daily_ref")?,
        source_id: row.try_get("source_record_id")?,
        source: match row.try_get::<String, _>("source_system")?.as_str() {
            "content_workbench" => "imported",
            "linggan_native" => "native",
            _ => return Err(OpsReadError::InvalidParameter("daily_source")),
        },
        native_version: row.try_get("native_version")?,
        business_date: row.try_get("business_date")?,
        weekday: weekday(row.try_get("isodow")?),
        operator: row.try_get("operator_name")?,
        member_ref: row.try_get("member_ref")?,
        published: row.try_get("published")?,
        links_opened: links,
        followers_gained: followers,
        push_cards_count: push_cards.map(i64::from),
        push_cards_only,
        add_rate: if push_cards.is_some() { None } else { add_rate(followers, links) },
        hits: row.try_get("hits")?,
        month_followers_gained: row.try_get("month_followers")?,
        month_published: row.try_get("month_published")?,
        execution: if push_cards_only {
            if push_cards.is_some() { "done" } else { "push_cards_pending" }
        } else {
            execution(row.try_get("published")?,row.try_get("hits")?,followers,row.try_get("pending_overdue")?)
        },
    })
}

/// 未完成, then 可表扬, then 待补阅读量, else 已完成. 「需复盘」 waits until 加微 0 and 没填 can be told
/// apart (D4b).
pub(crate) fn execution(
    published: i64,
    hits: i64,
    followers: Option<i64>,
    pending_overdue: i64,
) -> &'static str {
    if published == 0 {
        "not_published"
    } else if followers.is_none() {
        "not_filled"
    } else if hits > 0 || followers.is_some_and(|count| count > 0) {
        "praise"
    } else if pending_overdue > 0 {
        "pending_views"
    } else {
        "done"
    }
}

/// 添加率 = 加微 ÷ 打开; with no opened links the rate is undefined, not 0.
pub(crate) fn add_rate(followers: Option<i64>, links: Option<i64>) -> Option<f64> {
    match (followers, links) {
        (Some(followers), Some(links)) if links > 0 => Some(followers as f64 / links as f64),
        _ => None,
    }
}

fn weekday(isodow: i32) -> &'static str {
    match isodow {
        1 => "星期一",
        2 => "星期二",
        3 => "星期三",
        4 => "星期四",
        5 => "星期五",
        6 => "星期六",
        _ => "星期日",
    }
}

#[cfg(test)]
mod tests {
    use super::{add_rate, execution};

    #[test]
    fn execution_status_follows_the_new_rules_in_order() {
        assert_eq!(
            execution(0, 0, Some(3), 0),
            "not_published",
            "no registration that day"
        );
        assert_eq!(
            execution(2, 1, Some(0), 1),
            "praise",
            "a hit outranks a missing view"
        );
        assert_eq!(execution(2, 0, Some(4), 0), "praise");
        assert_eq!(execution(3, 0, Some(0), 1), "pending_views");
        assert_eq!(
            execution(3, 0, Some(0), 0),
            "done",
            "0 followers is not 需复盘 any more"
        );
    }

    #[test]
    fn add_rate_is_unknown_without_opened_links() {
        assert_eq!(add_rate(Some(3), Some(0)), None);
        assert_eq!(add_rate(Some(0), Some(4)), Some(0.0));
        assert_eq!(add_rate(Some(1), Some(4)), Some(0.25));
        assert_eq!(add_rate(None, Some(4)), None);
    }
}
