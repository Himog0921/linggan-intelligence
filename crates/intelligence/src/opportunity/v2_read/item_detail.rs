//! Unified multi-source item detail reader for own_hit, external_hit, comment_problem, and manual_seed.

use super::{
    POLICY_VERSION, ReadError, Tx, begin, evidence::read_detail_for, rules, week::decisions,
    week_meta,
};
use crate::opportunity::topic_pool::{SourceKind, TopicPoolPolicy};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

pub async fn read_item_detail_for(
    db: &Database,
    domain: Uuid,
    source_kind: SourceKind,
    source_ref: Uuid,
    requested_week: &str,
    viewer: Option<Uuid>,
) -> Result<Value, ReadError> {
    if source_kind == SourceKind::CommentProblem {
        let mut detail = read_detail_for(db, domain, source_ref, requested_week, viewer).await?;
        detail["sourceKind"] = json!("comment_problem");
        detail["sourceRef"] = detail["problemRef"].clone();
        return Ok(detail);
    }

    let (mut tx, domain_name) = begin(db, domain).await?;
    let in_pool: bool = sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM linggan_topic_pool_candidate
             WHERE domain_ref=$1 AND source_kind=$2 AND source_ref=$3
         ) OR EXISTS(
             SELECT 1 FROM linggan_opportunity_v2_decision
             WHERE domain_ref=$1 AND source_kind=$2 AND source_ref=$3
         )",
    )
    .bind(domain)
    .bind(source_kind.as_str())
    .bind(source_ref)
    .fetch_one(&mut *tx)
    .await?;
    if !in_pool {
        return Err(ReadError::Problem);
    }
    let week = week_meta(&mut tx, requested_week).await?;
    let date = week["week"].as_str().ok_or(ReadError::Week)?;
    let is_current = week["isCurrent"] == true;
    let active_policy = TopicPoolPolicy::load_in(&mut tx, domain).await?;

    let pick = find_source_pick(&mut tx, domain, date, is_current, source_kind, source_ref, viewer)
        .await?;
    let history = read_source_history(&mut tx, domain, source_kind, source_ref).await?;

    let (title, source_detail, as_of) = match source_kind {
        SourceKind::OwnHit => read_own_hit(&mut tx, domain, source_ref).await?,
        SourceKind::ExternalHit => read_external_hit(&mut tx, domain, source_ref).await?,
        SourceKind::ManualSeed => read_manual_seed(&mut tx, domain, source_ref).await?,
        SourceKind::CommentProblem => unreachable!(),
    };

    let (policy_version, quota): (String, i32) = sqlx::query_as(
        "SELECT coalesce((SELECT policy_version FROM linggan_opportunity_v2_selection_week
                          WHERE domain_ref=$1 AND week=$2::date), $3),
                coalesce((SELECT quota FROM linggan_opportunity_v2_selection_week
                          WHERE domain_ref=$1 AND week=$2::date), $4)",
    )
    .bind(domain)
    .bind(date)
    .bind(POLICY_VERSION)
    .bind(active_policy.weekly_quota)
    .fetch_one(&mut *tx)
    .await?;

    Ok(json!({
        "domain": { "domainRef": domain, "name": domain_name },
        "week": date,
        "sourceKind": source_kind.as_str(),
        "sourceRef": source_ref,
        "title": title,
        "rules": rules(&policy_version, quota, &active_policy),
        "data": { "asOf": as_of },
        "pick": pick,
        "detail": source_detail,
        "history": history,
    }))
}

async fn find_source_pick(
    tx: &mut Tx<'_>,
    domain: Uuid,
    week: &str,
    is_current: bool,
    source_kind: SourceKind,
    source_ref: Uuid,
    viewer: Option<Uuid>,
) -> Result<Option<Value>, sqlx::Error> {
    let pick_ref: Option<Uuid> = sqlx::query_scalar(
        "SELECT pick_ref
         FROM linggan_opportunity_v2_pick_state
         WHERE domain_ref=$1 AND week=$2::date AND source_kind=$3 AND source_ref=$4
           AND NOT is_returned
         ORDER BY (status='withdrawn'), pick_ref
         LIMIT 1",
    )
    .bind(domain)
    .bind(week)
    .bind(source_kind.as_str())
    .bind(source_ref)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(pick_ref) = pick_ref else {
        return Ok(None);
    };
    let model = decisions(tx, domain, week, None, is_current, Some(pick_ref), viewer).await?;
    Ok(model["picks"]
        .as_array()
        .and_then(|picks| picks.first().cloned()))
}

async fn read_source_history(
    tx: &mut Tx<'_>,
    domain: Uuid,
    source_kind: SourceKind,
    source_ref: Uuid,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(jsonb_build_object(
            'week', to_char(p.week, 'YYYY-MM-DD'),
            'weekLabel', '第 ' || extract(week FROM p.week)::int || ' 周',
            'pickRef', p.pick_ref,
            'status', p.status,
            'reads', CASE WHEN p.status IN ('published','hit','miss') THEN p.published_reads
                          WHEN p.source_kind='own_hit' THEN (d.why_facts #>> '{source,metrics,views}')::bigint END,
            'corrections', coalesce((
                SELECT jsonb_agg(jsonb_build_object(
                    'decisionRef', c.decision_ref,
                    'kind', CASE WHEN c.withdrew THEN 'marked_wrong' ELSE 'recorded_wrong' END,
                    'reason', c.correction_reason,
                    'at', (to_jsonb(ev.decided_at AT TIME ZONE 'UTC') #>> '{}') || 'Z',
                    'undone', NOT c.active
                ) ORDER BY ev.decided_at, c.decision_ref)
                FROM linggan_opportunity_v2_correction_state c
                JOIN linggan_opportunity_v2_decision ev ON ev.decision_ref = c.decision_ref
                WHERE c.pick_ref = p.pick_ref
            ), '[]'::jsonb)
        ) ORDER BY p.week DESC, p.pick_ref), '[]'::jsonb)
        FROM linggan_opportunity_v2_pick_state p
        JOIN linggan_opportunity_v2_decision d ON d.decision_ref = p.pick_ref
        WHERE p.domain_ref = $1 AND p.source_kind = $2 AND p.source_ref = $3
          AND NOT p.is_returned",
    )
    .bind(domain)
    .bind(source_kind.as_str())
    .bind(source_ref)
    .fetch_one(&mut **tx)
    .await
}

const OWN_HIT_DETAIL_SQL: &str = "WITH effective_lens AS (
            SELECT l.title_key,
                   max(l.value) FILTER (WHERE l.dimension = 'situation') AS situation,
                   max(l.value) FILTER (WHERE l.dimension = 'moment') AS moment,
                   max(l.value) FILTER (WHERE l.dimension = 'offer') AS offer,
                   max(l.value) FILTER (WHERE l.dimension = 'audience') AS audience
            FROM linggan_ops_lens_effective_label l
            JOIN linggan_ops_lens_definition_current cur
              ON cur.kind = 'taxonomy' AND cur.definition_ref = l.taxonomy_ref
            GROUP BY l.title_key
         )
         SELECT nullif(btrim(CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                                  ELSE adopted.title END), '') AS title,
                adopted.body AS body,
                CASE WHEN lv.report_kind = 'value' THEN lv.view_count END AS views,
                CASE WHEN ctr.report_sequence IS NOT NULL THEN round((ctr.rate_bps::numeric / 100.0), 2)::double precision
                     ELSE p.cover_click_rate END AS cover_click_rate,
                CASE WHEN edit.field_overrides ? 'likes' THEN (edit.field_overrides->>'likes')::bigint
                     ELSE adopted.like_count END AS likes,
                CASE WHEN edit.field_overrides ? 'collects' THEN (edit.field_overrides->>'collects')::bigint
                     ELSE adopted.collect_count END AS collects,
                CASE WHEN edit.field_overrides ? 'comments' THEN (edit.field_overrides->>'comments')::bigint
                     ELSE adopted.comment_count END AS comments,
                CASE WHEN coalesce(p.published_at, (p.native_published_on::timestamp AT TIME ZONE 'Asia/Shanghai')) IS NOT NULL
                     THEN (to_jsonb(coalesce(p.published_at, (p.native_published_on::timestamp AT TIME ZONE 'Asia/Shanghai')) AT TIME ZONE 'UTC') #>> '{}') || 'Z' END AS published_at,
                a.account_name,
                p.publication_url,
                p.platform,
                (SELECT (to_jsonb(g.computed_at AT TIME ZONE 'UTC') #>> '{}') || 'Z'
                 FROM linggan_topic_pool_candidate_generation g WHERE g.domain_ref = $1) AS as_of,
                lens.situation, lens.moment, lens.offer, lens.audience
         FROM linggan_ops_publication p
         LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
         LEFT JOIN linggan_ops_publication_operator_current edit ON edit.publication_ref = p.publication_ref
         LEFT JOIN LATERAL (
             SELECT r.report_kind, r.view_count FROM linggan_ops_view_report r
             WHERE r.publication_ref = p.publication_ref ORDER BY r.report_sequence DESC LIMIT 1
         ) lv ON true
         LEFT JOIN LATERAL (
             SELECT c.report_sequence, c.rate_bps FROM linggan_ops_cover_click_rate_report c
             WHERE c.publication_ref = p.publication_ref ORDER BY c.report_sequence DESC LIMIT 1
         ) ctr ON true
         LEFT JOIN LATERAL (
             SELECT
                 (SELECT CASE WHEN f.disposition='adopted' THEN f.value_text END
                    FROM linggan_ops_publication_field_adoption f
                   WHERE f.publication_ref=p.publication_ref AND f.field_name='title'
                     AND (f.publication_version IS NOT DISTINCT FROM p.native_version OR f.source_kind='native_registration')
                   ORDER BY (f.publication_version IS NOT DISTINCT FROM p.native_version) DESC,
                            f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC LIMIT 1) AS title,
                 (SELECT CASE WHEN f.disposition='adopted' THEN f.value_text END
                    FROM linggan_ops_publication_field_adoption f
                   WHERE f.publication_ref=p.publication_ref AND f.field_name='body'
                     AND (f.publication_version IS NOT DISTINCT FROM p.native_version OR f.source_kind='native_registration')
                   ORDER BY (f.publication_version IS NOT DISTINCT FROM p.native_version) DESC,
                            f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC LIMIT 1) AS body,
                 (SELECT CASE WHEN f.disposition='adopted' THEN f.value_count END
                    FROM linggan_ops_publication_field_adoption f
                   WHERE f.publication_ref=p.publication_ref AND f.field_name='like_count'
                     AND f.publication_version IS NOT DISTINCT FROM p.native_version
                   ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC LIMIT 1) AS like_count,
                 (SELECT CASE WHEN f.disposition='adopted' THEN f.value_count END
                    FROM linggan_ops_publication_field_adoption f
                   WHERE f.publication_ref=p.publication_ref AND f.field_name='collect_count'
                     AND f.publication_version IS NOT DISTINCT FROM p.native_version
                   ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC LIMIT 1) AS collect_count,
                 (SELECT CASE WHEN f.disposition='adopted' THEN f.value_count END
                    FROM linggan_ops_publication_field_adoption f
                   WHERE f.publication_ref=p.publication_ref AND f.field_name='comment_count'
                     AND f.publication_version IS NOT DISTINCT FROM p.native_version
                   ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC LIMIT 1) AS comment_count
         ) adopted ON true
         LEFT JOIN effective_lens lens
           ON nullif(btrim(CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                                ELSE adopted.title END), '') IS NOT NULL
          AND lens.title_key = linggan_ops_lens_title_key(
              CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                   ELSE adopted.title END
          )
         WHERE p.publication_ref = $2
           AND coalesce(p.native_business_domain_ref, a.domain_ref) = $1
           AND p.merged_into_ref IS NULL
           AND p.missing_since_batch_ref IS NULL
           AND (p.source_system <> 'linggan_native' OR p.native_record_state = 'active')
           AND (a.account_ref IS NULL OR a.ledger_state IN ('in_ledger', 'native_active'))";

const EXTERNAL_HIT_DETAIL_SQL: &str = "SELECT mc.platform,
                nullif(btrim(dt.title), '') AS title,
                CASE WHEN dt.body_state = 'KNOWN' THEN dt.body_text END AS body,
                CASE WHEN dt.creator_display_name_state = 'KNOWN' THEN dt.creator_display_name END AS creator_name,
                CASE WHEN dt.published_at IS NOT NULL
                     THEN (to_jsonb(dt.published_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' END AS published_at,
                CASE WHEN eng.like_count_state = 'KNOWN' THEN eng.like_count END AS likes,
                CASE WHEN eng.comment_count_state = 'KNOWN' THEN eng.comment_count END AS comments,
                CASE WHEN eng.collect_count_state = 'KNOWN' THEN eng.collect_count END AS collects,
                CASE WHEN eng.share_count_state = 'KNOWN' THEN eng.share_count END AS shares,
                cu.result IS NOT NULL AS has_understanding,
                coalesce(cu.result #>> '{card,core,summary,text}', cu.result #>> '{core,summary,text}') AS understanding_summary,
                coalesce(cu.result #>> '{card,core,contentType}', cu.result #>> '{core,contentType}') AS content_type,
                coalesce(cu.result #> '{card,core,knowledgeUnits}', cu.result #> '{core,knowledgeUnits}', '[]'::jsonb) AS knowledge_units,
                (SELECT (to_jsonb(g.computed_at AT TIME ZONE 'UTC') #>> '{}') || 'Z'
                 FROM linggan_topic_pool_candidate_generation g WHERE g.domain_ref = $1) AS as_of
         FROM linggan_material_content mc
         JOIN LATERAL (
             SELECT d.material_ref, d.title, d.title_state, d.body_text, d.body_state,
                    d.creator_display_name, d.creator_display_name_state, d.published_at, d.created_at
             FROM linggan_material_content_detail d
             WHERE d.content_public_ref = mc.public_ref
             ORDER BY d.created_at DESC, d.material_ref DESC
             LIMIT 1
         ) dt ON true
         LEFT JOIN LATERAL (
             SELECT e.like_count, e.like_count_state, e.comment_count, e.comment_count_state,
                    e.collect_count, e.collect_count_state, e.share_count, e.share_count_state
             FROM linggan_material_engagement_observation e
             WHERE e.content_public_ref = mc.public_ref
             ORDER BY e.created_at DESC, e.package_ref DESC, e.source_lane, e.like_count DESC NULLS LAST
             LIMIT 1
         ) eng ON true
         LEFT JOIN LATERAL (
             SELECT r.result FROM linggan_content_understanding_result r
             WHERE r.work_ref = mc.public_ref AND r.result IS NOT NULL
             ORDER BY r.created_at DESC, r.request_ref DESC
             LIMIT 1
         ) cu ON true
         WHERE mc.public_ref = $2
           AND EXISTS (
               SELECT 1 FROM linggan_material_domain_usage u
               WHERE u.domain_ref = $1 AND u.content_public_ref = mc.public_ref
                 AND u.role = 'primary' AND u.use_kind = 'domain_research'
           )
           AND NOT EXISTS (
               SELECT 1 FROM collection_material_retirement ret
               WHERE ret.content_public_ref = mc.public_ref
                 AND ret.decided_at >= dt.created_at
           )";

async fn read_own_hit(
    tx: &mut Tx<'_>,
    domain: Uuid,
    publication_ref: Uuid,
) -> Result<(String, Value, Option<String>), ReadError> {
    let row = sqlx::query(OWN_HIT_DETAIL_SQL)
        .bind(domain)
        .bind(publication_ref)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ReadError::Problem)?;

    let title: String = row
        .try_get::<Option<String>, _>("title")?
        .unwrap_or_else(|| "我方爆款作品".into());
    let as_of: Option<String> = row.try_get("as_of")?;
    let published_at: Option<String> = row.try_get("published_at")?;

    let situation: Option<String> = row.try_get("situation")?;
    let moment: Option<String> = row.try_get("moment")?;
    let offer: Option<String> = row.try_get("offer")?;
    let audience: Option<String> = row.try_get("audience")?;
    let lens = if situation.is_some() || moment.is_some() || offer.is_some() || audience.is_some() {
        json!({
            "situation": situation,
            "moment": moment,
            "offer": offer,
            "audience": audience,
        })
    } else {
        Value::Null
    };

    let detail = json!({
        "publicationRef": publication_ref,
        "accountName": row.try_get::<Option<String>, _>("account_name")?,
        "platform": row.try_get::<String, _>("platform")?,
        "publicationUrl": row.try_get::<String, _>("publication_url")?,
        "publishedAt": published_at,
        "body": row.try_get::<Option<String>, _>("body")?,
        "views": row.try_get::<Option<i64>, _>("views")?,
        "coverClickRate": row.try_get::<Option<f64>, _>("cover_click_rate")?,
        "likes": row.try_get::<Option<i64>, _>("likes")?,
        "collects": row.try_get::<Option<i64>, _>("collects")?,
        "comments": row.try_get::<Option<i64>, _>("comments")?,
        "lens": lens,
    });
    Ok((title, detail, as_of))
}

async fn read_external_hit(
    tx: &mut Tx<'_>,
    domain: Uuid,
    content_ref: Uuid,
) -> Result<(String, Value, Option<String>), ReadError> {
    let row = sqlx::query(EXTERNAL_HIT_DETAIL_SQL)
        .bind(domain)
        .bind(content_ref)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ReadError::Problem)?;

    let raw_title: Option<String> = row.try_get("title")?;
    let body: Option<String> = row.try_get("body")?;
    let title = raw_title
        .or_else(|| {
            body.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(80).collect())
        })
        .unwrap_or_else(|| "外部爆款作品".into());
    let likes: Option<i64> = row.try_get("likes")?;
    let comments: Option<i64> = row.try_get("comments")?;
    let ratio = match (likes, comments) {
        (Some(l), Some(c)) if l > 0 => Some((c as f64 / l as f64 * 10_000.0).round() / 10_000.0),
        _ => None,
    };
    let as_of: Option<String> = row.try_get("as_of")?;
    let raw_units: Value = row.try_get("knowledge_units")?;
    let key_points: Vec<String> = raw_units
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("statement").and_then(Value::as_str))
                .take(8)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    let detail = json!({
        "workRef": content_ref,
        "platform": row.try_get::<String, _>("platform")?,
        "creatorName": row.try_get::<Option<String>, _>("creator_name")?,
        "publishedAt": row.try_get::<Option<String>, _>("published_at")?,
        "body": body,
        "likes": likes,
        "comments": comments,
        "collects": row.try_get::<Option<i64>, _>("collects")?,
        "shares": row.try_get::<Option<i64>, _>("shares")?,
        "commentToLikeRatio": ratio,
        "hasUnderstanding": row.try_get::<bool, _>("has_understanding")?,
        "understandingSummary": row.try_get::<Option<String>, _>("understanding_summary")?,
        "contentType": row.try_get::<Option<String>, _>("content_type")?,
        "keyPoints": key_points,
    });
    Ok((title, detail, as_of))
}

async fn read_manual_seed(
    tx: &mut Tx<'_>,
    domain: Uuid,
    seed_ref: Uuid,
) -> Result<(String, Value, Option<String>), ReadError> {
    let row = sqlx::query(
        "SELECT ms.title, ms.angle, ms.reference_url, ms.note,
                to_char(ms.priority_week, 'YYYY-MM-DD') AS priority_week,
                m.display_name AS created_by_name,
                (to_jsonb(ms.created_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' AS created_at
         FROM linggan_topic_pool_manual_seed ms
         JOIN linggan_ops_member m ON m.member_ref = ms.created_by_member_ref
         WHERE ms.domain_ref = $1 AND ms.seed_ref = $2
           AND NOT EXISTS (
               SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal w
               WHERE w.seed_ref = ms.seed_ref
           )",
    )
    .bind(domain)
    .bind(seed_ref)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ReadError::Problem)?;

    let title: String = row.try_get("title")?;
    let created_at: String = row.try_get("created_at")?;
    let detail = json!({
        "seedRef": seed_ref,
        "angle": row.try_get::<Option<String>, _>("angle")?,
        "referenceUrl": row.try_get::<Option<String>, _>("reference_url")?,
        "note": row.try_get::<Option<String>, _>("note")?,
        "priorityWeek": row.try_get::<Option<String>, _>("priority_week")?,
        "createdByName": row.try_get::<String, _>("created_by_name")?,
        "createdAt": created_at,
    });
    Ok((title, detail, Some(created_at)))
}
