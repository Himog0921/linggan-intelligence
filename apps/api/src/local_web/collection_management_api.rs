//! Narrow JSON read projections for the React collection management pages.
use super::*;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route(
            "/api/collection/management/domains",
            get(content_workbench_domains),
        )
        .route(
            "/api/collection/workspace/domains",
            get(domains).layer(
                tower_http::compression::CompressionLayer::new()
                    .quality(tower_http::CompressionLevel::Fastest),
            ),
        )
        .route("/api/collection/workspace/runtime", get(runtime))
}

#[derive(serde::Deserialize, Default)]
struct ManagementParams {
    domain: Option<String>,
    return_to: Option<String>,
}

/// Read-only selection data for the React content workbench.
///
/// The route name predates the collection React migration, but its sole remaining consumer is a
/// separate React page. Keep this projection intentionally small rather than coupling that page to
/// the management workspace's much larger domain read model.
async fn content_workbench_domains(State(state): State<LocalWebState>) -> Response {
    let Some(database) = state.database.database() else {
        return local_read_json_error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "domain_read_unavailable",
        );
    };
    match read_observation_domains(database).await {
        Ok(domains) => Json(content_workbench_domain_options(&domains)).into_response(),
        Err(_) => local_read_json_error(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "domain_read_unavailable",
        ),
    }
}

fn content_workbench_domain_options(domains: &[ObservationDomain]) -> serde_json::Value {
    json!({
        "items": domains
            .iter()
            .map(|domain| json!({"domainRef": domain.domain_ref, "name": domain.name}))
            .collect::<Vec<_>>()
    })
}

async fn read_domain_lane_states(
    database: &Database,
) -> Result<Vec<(uuid::Uuid, String, String, i64)>, sqlx::Error> {
    sqlx::query_as::<_, (uuid::Uuid, String, String, i64)>(
        "WITH domain_content AS ( \
             SELECT DISTINCT domain_ref,content_public_ref \
               FROM linggan_material_domain_usage \
              WHERE use_kind='domain_research' \
         ), discovery_classified AS ( \
             SELECT usage.domain_ref,usage.content_public_ref,'discovery'::text AS lane, \
                    'SEARCHABLE'::text AS state \
               FROM linggan_material_domain_usage usage \
               JOIN linggan_material_discovery_finding finding \
                 ON finding.content_public_ref=usage.content_public_ref \
                AND finding.package_ref=usage.package_ref \
               JOIN linggan_runtime_capture_package package \
                 ON package.package_ref=finding.package_ref \
              WHERE usage.use_kind='domain_research' \
              GROUP BY usage.domain_ref,usage.content_public_ref \
         ), latest_lane AS ( \
             SELECT DISTINCT ON (work_usage.domain_ref,lane.content_public_ref,lane.lane) \
                    work_usage.domain_ref,lane.content_public_ref,lane.lane,lane.retained, \
                    lane.producer_acquired,lane.failed,lane.known_unattempted, \
                    lane.unknown_count,lane.stopped_reason,package.coverage \
               FROM linggan_material_lane_observation lane \
               JOIN linggan_runtime_capture_package package USING(package_ref) \
               JOIN linggan_runtime_task task ON task.task_id=package.task_id \
               JOIN collection_work_order_lease_task lease_task \
                 ON lease_task.task_id=task.task_id \
               JOIN collection_work_order_lease lease USING(lease_ref) \
               JOIN collection_work_order_domain_usage work_usage USING(work_order_ref) \
               JOIN domain_content dc \
                 ON dc.domain_ref=work_usage.domain_ref \
                AND dc.content_public_ref=lane.content_public_ref \
              ORDER BY work_usage.domain_ref,lane.content_public_ref,lane.lane, \
                       package.accepted_at DESC,lane.created_at DESC \
         ), classified AS ( \
             SELECT domain_ref,content_public_ref,lane,CASE \
                 WHEN lane IN ('comments','replies') \
                      AND coverage #>> '{target,commentCollection,state}'='invalid_target' \
                      THEN 'FAILED' \
                 WHEN lane IN ('comments','replies') \
                      AND coverage #>> '{target,commentCollection,state}'='partial' \
                      THEN 'PARTIAL' \
                 WHEN lane IN ('comments','replies') \
                      AND coverage #>> '{target,commentCollection,state}'='complete' \
                      AND retained=0 THEN 'OBSERVED' \
                 WHEN lane IN ('comments','replies') \
                      AND coverage #>> '{target,commentCollection,state}'='complete' \
                      THEN 'SEARCHABLE' \
                 WHEN stopped_reason='risk_control' THEN 'RISK_CONTROL' \
                 WHEN retained IS NULL OR producer_acquired IS NULL THEN 'UNKNOWN' \
                 WHEN retained <> producer_acquired THEN 'PARTIAL' \
                 WHEN retained > 0 AND (COALESCE(failed,0)>0 OR \
                      COALESCE(known_unattempted,0)>0 OR COALESCE(unknown_count,0)>0) \
                      THEN 'PARTIAL' \
                 WHEN retained > 0 THEN 'SEARCHABLE' \
                 WHEN COALESCE(failed,0)>0 THEN 'FAILED' \
                 WHEN COALESCE(unknown_count,0)>0 THEN 'UNKNOWN' \
                 WHEN retained=0 THEN 'NOT_OBSERVED' \
                 ELSE 'UNKNOWN' END AS state \
               FROM latest_lane \
             UNION ALL \
             SELECT domain_ref,content_public_ref,lane,state \
               FROM discovery_classified \
         ) \
         SELECT domain_ref,lane,state,count(DISTINCT content_public_ref)::bigint \
           FROM classified GROUP BY domain_ref,lane,state",
    )
    .fetch_all(database.pool())
    .await
}

async fn read_domain_media_states(
    database: &Database,
) -> Result<Vec<(uuid::Uuid, String, String, i64)>, sqlx::Error> {
    sqlx::query_as::<_, (uuid::Uuid, String, String, i64)>(
        "WITH domain_content AS MATERIALIZED ( \
             SELECT DISTINCT domain_ref,content_public_ref \
               FROM linggan_material_domain_usage \
              WHERE use_kind='domain_research' \
         ), unique_content AS MATERIALIZED ( \
             SELECT DISTINCT content_public_ref FROM domain_content \
         ), current_origins AS MATERIALIZED ( \
             SELECT DISTINCT ON (uc.content_public_ref,origin.slot_key) \
                    uc.content_public_ref,origin.observation_ref,origin.slot_key \
               FROM unique_content uc \
               LEFT JOIN linggan_material_media_origin origin \
                 ON origin.content_public_ref=uc.content_public_ref \
              ORDER BY uc.content_public_ref,origin.slot_key, \
                       origin.source_generation DESC NULLS LAST,origin.created_at DESC NULLS LAST \
         ), active_dispositions AS MATERIALIZED ( \
             SELECT slot_key,materialization_ref,blob_sha256 \
               FROM linggan_current_material_media_disposition \
         ), obs_candidates AS ( \
             SELECT DISTINCT observation_ref \
               FROM linggan_material_media_candidate \
              WHERE observation_ref IN (SELECT observation_ref FROM current_origins WHERE observation_ref IS NOT NULL) \
         ), obs_attempts AS MATERIALIZED ( \
             SELECT media_observation_ref,download_attempt_ref,ended_at,terminal_reason \
               FROM linggan_media_download_attempt \
              WHERE media_observation_ref IN (SELECT observation_ref FROM current_origins WHERE observation_ref IS NOT NULL) \
         ), obs_failed AS ( \
             SELECT DISTINCT media_observation_ref \
               FROM obs_attempts \
              WHERE ended_at IS NOT NULL AND terminal_reason IS NOT NULL AND terminal_reason <> 'acquired' \
         ), obs_localized AS ( \
             SELECT DISTINCT origin.observation_ref \
               FROM current_origins origin \
               JOIN obs_attempts attempt ON attempt.media_observation_ref=origin.observation_ref \
               JOIN linggan_media_materialization materialization USING(download_attempt_ref) \
              WHERE NOT EXISTS (SELECT 1 FROM active_dispositions d WHERE d.slot_key=origin.slot_key) \
                AND NOT EXISTS (SELECT 1 FROM active_dispositions d WHERE d.materialization_ref=materialization.materialization_ref) \
                AND NOT EXISTS (SELECT 1 FROM active_dispositions d WHERE d.blob_sha256=materialization.blob_sha256) \
         ), content_facts AS ( \
             SELECT origin.content_public_ref,count(origin.slot_key)::bigint AS slots, \
                    count(origin.slot_key) FILTER (WHERE loc.observation_ref IS NOT NULL)::bigint AS localized_slots, \
                    count(origin.slot_key) FILTER (WHERE cand.observation_ref IS NOT NULL AND loc.observation_ref IS NULL)::bigint AS remote_slots, \
                    count(origin.slot_key) FILTER (WHERE fail.media_observation_ref IS NOT NULL AND loc.observation_ref IS NULL)::bigint AS failed_slots \
               FROM current_origins origin \
               LEFT JOIN obs_candidates cand ON cand.observation_ref=origin.observation_ref \
               LEFT JOIN obs_localized loc ON loc.observation_ref=origin.observation_ref \
               LEFT JOIN obs_failed fail ON fail.media_observation_ref=origin.observation_ref \
              GROUP BY origin.content_public_ref \
         ), classified AS ( \
             SELECT dc.domain_ref,CASE \
                 WHEN cf.slots=0 THEN 'UNKNOWN' \
                 WHEN cf.localized_slots=cf.slots THEN 'LOCALIZED' \
                 WHEN cf.localized_slots>0 THEN 'PARTIAL' \
                 WHEN cf.remote_slots>0 THEN 'REMOTE_ONLY' \
                 WHEN cf.failed_slots>0 THEN 'FAILED' \
                 ELSE 'UNKNOWN' END AS state \
               FROM domain_content dc \
               JOIN content_facts cf USING(content_public_ref) \
         ) \
         SELECT domain_ref,'media_bytes'::text,state,count(*)::bigint \
           FROM classified GROUP BY domain_ref,state",
    )
    .fetch_all(database.pool())
    .await
}

struct DomainWorkspaceFacts<'a> {
    relations: &'a [(uuid::Uuid, uuid::Uuid, String, String, String, String)],
    relations_readable: bool,
    lane_states: &'a [(uuid::Uuid, String, String, i64)],
    lanes_readable: bool,
    media_states: &'a [(uuid::Uuid, String, String, i64)],
    media_readable: bool,
    comment_counts: &'a [(uuid::Uuid, i64)],
    comments_readable: bool,
    last_observations: &'a [(uuid::Uuid, Option<String>)],
    last_readable: bool,
}

fn build_domain_workspace_item(
    domain: &ObservationDomain,
    facts: &DomainWorkspaceFacts<'_>,
) -> serde_json::Value {
    let lanes = [
        "discovery",
        "detail",
        "comments",
        "replies",
        "media_slots",
        "media_bytes",
        "ocr",
        "asr",
    ]
    .iter()
    .map(|lane| {
        let readable = if *lane == "media_bytes" {
            facts.media_readable
        } else {
            facts.lanes_readable
        };
        let source = if *lane == "media_bytes" {
            facts.media_states
        } else {
            facts.lane_states
        };
        let observed: Vec<_> = source
            .iter()
            .filter(|row| row.0 == domain.domain_ref && row.1 == *lane)
            .map(|row| (row.2.as_str(), row.3))
            .collect();
        let summary = if !readable {
            collection_domain_lane_state_label("UNKNOWN").to_owned()
        } else if observed.is_empty() {
            collection_domain_lane_state_label(if domain.sample_count == Some(0) {
                "NOT_OBSERVED"
            } else {
                "UNKNOWN"
            })
            .to_owned()
        } else {
            observed
                .iter()
                .map(|(state, count)| {
                    if *count > 0 {
                        format!("{} {} 篇", collection_domain_lane_state_label(state), count)
                    } else {
                        collection_domain_lane_state_label(state).to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(" · ")
        };
        json!({"lane":lane,"label":collection_domain_lane_label(lane),"summary":summary,"readable":readable})
    })
    .collect::<Vec<_>>();
    json!({
        "domainRef": domain.domain_ref,
        "name": domain.name,
        "description": domain.description,
        "researchGoal": domain.research_goal,
        "status": domain.status,
        "targetCount": domain.target_count,
        "creatorTargetCount": if facts.relations_readable { Some(facts.relations.iter().filter(|r| r.0 == domain.domain_ref && r.3 == "creator").count()) } else { None },
        "keywordTargetCount": if facts.relations_readable { Some(facts.relations.iter().filter(|r| r.0 == domain.domain_ref && r.3 == "keyword").count()) } else { None },
        "primaryTargetCount": domain.primary_target_count,
        "referenceTargetCount": domain.reference_target_count,
        "sampleCount": domain.sample_count,
        "commentCount": if facts.comments_readable { Some(facts.comment_counts.iter().find(|row| row.0 == domain.domain_ref).map_or(0, |row| row.1)) } else { None },
        "lastReadable": facts.last_readable,
        "lastObservation": facts.last_observations.iter().find(|row| row.0 == domain.domain_ref).and_then(|row| row.1.as_deref()),
        "lanes": lanes,
    })
}

async fn domains(
    State(state): State<LocalWebState>,
    Query(params): Query<ManagementParams>,
) -> Response {
    let started = std::time::Instant::now();
    let context = collection_management::ManagementContext::new(
        params.return_to.as_deref(),
        params.domain.as_deref(),
    );
    let Some(database) = state.database.database() else {
        return Json(json!({"asOf": Option::<String>::None, "returnTo":context.return_to(), "readable":false}))
            .into_response();
    };
    let (as_of_res, domains_res) = tokio::join!(
        sqlx::query_scalar::<_, String>("SELECT scope_001_now()::text").fetch_one(database.pool()),
        read_observation_domains(database),
    );
    let as_of = as_of_res.ok();
    let domains = match domains_res {
        Ok(domains) => domains,
        Err(_) => {
            return Json(json!({"asOf": as_of, "returnTo":context.return_to(), "readable":false}))
                .into_response();
        }
    };
    let (targets_res, relations_res, lane_states_res, media_states_res, comment_counts_res, last_observations_res) = tokio::join!(
        sqlx::query_as::<_, (uuid::Uuid, String, String)>(
            "SELECT target.target_ref,COALESCE(NULLIF(btrim(target.display_name),''),target.identity_key),target.target_kind \
             FROM collection_observation_target target \
             WHERE COALESCE(to_jsonb(target)->>'purpose_kind','long_term')='long_term' ORDER BY target.first_stored_at DESC,target.target_ref",
        )
        .fetch_all(database.pool()),
        sqlx::query_as::<_, (uuid::Uuid, uuid::Uuid, String, String, String, String)>(
            "SELECT relation.domain_ref,relation.target_ref, \
                    COALESCE(NULLIF(btrim(target.display_name),''),target.identity_key), \
                    target.target_kind,relation.role,target.lifecycle_state \
             FROM observation_domain_target relation \
             JOIN collection_observation_target target USING(target_ref) \
             WHERE COALESCE(to_jsonb(target)->>'purpose_kind','long_term')='long_term' ORDER BY relation.domain_ref,target.first_stored_at DESC,target.target_ref",
        )
        .fetch_all(database.pool()),
        read_domain_lane_states(database),
        read_domain_media_states(database),
        sqlx::query_as::<_, (uuid::Uuid, i64)>(
            "SELECT usage.domain_ref,count(DISTINCT comment.material_ref)::bigint \
             FROM linggan_material_domain_usage usage \
             JOIN linggan_material_comment comment USING(content_public_ref) \
             WHERE usage.use_kind='domain_research' \
             GROUP BY usage.domain_ref",
        )
        .fetch_all(database.pool()),
        sqlx::query_as::<_, (uuid::Uuid, Option<String>)>(
            "SELECT usage.domain_ref,max(package.accepted_at)::text \
             FROM linggan_material_domain_usage usage \
             JOIN linggan_runtime_capture_package package USING(package_ref) \
             WHERE usage.use_kind='domain_research' \
             GROUP BY usage.domain_ref",
        )
        .fetch_all(database.pool()),
    );
    let (targets, targets_readable) = targets_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));
    let (relations, relations_readable) = relations_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));
    let (lane_states, lanes_readable) = lane_states_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));
    let (media_states, media_readable) = media_states_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));
    let (comment_counts, comments_readable) = comment_counts_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));
    let (last_observations, last_readable) = last_observations_res.map_or_else(|_| (Vec::new(), false), |v| (v, true));

    let facts = DomainWorkspaceFacts {
        relations: &relations,
        relations_readable,
        lane_states: &lane_states,
        lanes_readable,
        media_states: &media_states,
        media_readable,
        comment_counts: &comment_counts,
        comments_readable,
        last_observations: &last_observations,
        last_readable,
    };
    let items = domains
        .iter()
        .map(|domain| build_domain_workspace_item(domain, &facts))
        .collect::<Vec<_>>();
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut response = Json(json!({"asOf":as_of,"returnTo":context.return_to(),"readable":true,"domains":items,
        "targetsReadable":targets_readable,"relationsReadable":relations_readable,
        "targets":targets.iter().map(|row|json!({"targetRef":row.0,"name":row.1,"kindLabel":collection_target_kind_label(&row.2)})).collect::<Vec<_>>(),
        "relations":relations.iter().map(|row|json!({"domainRef":row.0,"targetRef":row.1,"name":row.2,"kindLabel":collection_target_kind_label(&row.3),"role":row.4,"lifecycleLabel":collection_target_lifecycle_label(&row.5)})).collect::<Vec<_>>()
    })).into_response();
    if let Ok(timing) = axum::http::HeaderValue::from_str(&format!("total;dur={total_ms:.1}")) {
        response.headers_mut().insert(
            axum::http::HeaderName::from_static("server-timing"),
            timing,
        );
    }
    response
}

async fn runtime(
    State(state): State<LocalWebState>,
    Query(params): Query<ManagementParams>,
) -> Response {
    let as_of: Option<String> = match state.database.database() {
        Some(db) => sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(db.pool())
            .await
            .ok(),
        None => None,
    };
    let context = collection_management::ManagementContext::new(
        params.return_to.as_deref(),
        params.domain.as_deref(),
    );
    let Some(database) = state.database.database() else {
        return Json(json!({"asOf":as_of,"returnTo":context.return_to(),"readable":false}))
            .into_response();
    };
    let (capacity, roster, control) = tokio::join!(
        read_runtime_capacity(database),
        read_station_overview(database),
        collection::collection_control_surface_view::read_collection_control_surface(database)
    );
    let capacity = capacity.ok();
    let roster = roster.ok();
    let mut capabilities = station_view::CapabilityMatrix::new();
    let mut dispatch_checks = None;
    if let Some((stations, _)) = &roster {
        let refs: Vec<_> = stations.iter().map(|station| station.station_ref).collect();
        let (matrix, checks) = tokio::join!(
            linggan_evidence::read_station_capabilities_batch(database, &refs),
            linggan_evidence::read_station_dispatch_checks(database, stations)
        );
        dispatch_checks = checks.ok();
        match matrix {
            Ok(matrix) => capabilities = matrix,
            Err(_) => {
                // Preserve partial reads: one unavailable station must not hide its peers.
                for station in refs {
                    if let Ok(rows) = read_station_capabilities(database, station).await {
                        capabilities.insert(station, rows);
                    }
                }
            }
        }
    }
    let control = match control {
        Ok(collection::collection_control_surface_view::CollectionControlSurfaceRead::Ready(
            value,
        )) => Some(value),
        _ => None,
    };
    let recovery_lanes = if control.is_none() && !linggan_evidence::collection_governance_enabled()
    {
        Some(collection::collection_control_surface_view::recovery_runtime_lanes())
    } else {
        None
    };
    let control = runtime_control_for_page(
        control.as_ref(),
        recovery_lanes.as_deref(),
        state.account_digest_key.is_some(),
    );
    let projection = station_view::runtime_projection(
        capacity.as_ref(),
        roster.as_ref().map(|(a, b)| (a.as_slice(), b.as_slice())),
        &capabilities,
        control.as_ref(),
        station_view::recent_installation_cutoff(),
        dispatch_checks.as_ref(),
    );
    Json(json!({"asOf":as_of,"returnTo":context.return_to(),"readable":true,"projection":projection})).into_response()
}

fn command_text<'a>(fields: &'a serde_json::Value, name: &str) -> Result<&'a str, String> {
    fields
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("invalid_{name}"))
}

fn command_optional_text<'a>(
    fields: &'a serde_json::Value,
    name: &str,
) -> Result<Option<&'a str>, String> {
    match fields.get(name) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(value)) => Ok(Some(value)),
        _ => Err(format!("invalid_{name}")),
    }
}

fn command_reference(fields: &serde_json::Value, name: &str) -> Result<uuid::Uuid, String> {
    uuid::Uuid::parse_str(command_text(fields, name)?).map_err(|_| format!("invalid_{name}"))
}

/// Transport-only command adapter. Every decision and write remains with the existing owner.
pub(super) async fn command(
    state: &LocalWebState,
    action: &str,
    fields: &serde_json::Value,
) -> Result<Option<String>, String> {
    let return_to = command_optional_text(fields, "return_to")?;
    let database = state.database.database().ok_or_else(|| {
        if action.starts_with("runtime-") {
            "read_model_not_connected"
        } else {
            "database_unavailable"
        }
        .to_owned()
    })?;
    match action {
        "domain-save" | "domain-target" => {
            domain_command(database, action, fields, return_to).await
        }
        _ => {
            runtime_command(database, action, fields).await?;
            Ok(Some(collection_management::redirect_path(
                "/collection/runtime",
                None,
                return_to,
            )))
        }
    }
}

async fn domain_command(
    database: &Database,
    action: &str,
    fields: &serde_json::Value,
    return_to: Option<&str>,
) -> Result<Option<String>, String> {
    let domain_ref = match action {
        "domain-save" => {
            let name = command_text(fields, "name")?;
            let description = command_optional_text(fields, "description")?;
            let goal = command_optional_text(fields, "research_goal")?;
            let domain_ref = match command_optional_text(fields, "domain_ref")? {
                Some(value) => Some(
                    uuid::Uuid::parse_str(value).map_err(|_| "invalid_domain_ref".to_owned())?,
                ),
                None => None,
            };
            let result = if let Some(domain_ref) = domain_ref {
                linggan_evidence::observation_domain::update_observation_domain(
                    database,
                    domain_ref,
                    name,
                    description,
                    goal,
                    command_optional_text(fields, "status")?.unwrap_or("active"),
                )
                .await
                .map(|_| domain_ref)
            } else {
                linggan_evidence::observation_domain::create_observation_domain_with_details(
                    database,
                    name,
                    description,
                    goal,
                )
                .await
                .map(|domain| domain.domain_ref)
            };
            result.map_err(domain_save_error)?
        }
        "domain-target" => {
            let domain_ref = command_reference(fields, "domain_ref")?;
            let target_ref = command_reference(fields, "target_ref")?;
            let role = command_optional_text(fields, "role")?.unwrap_or("primary");
            match command_text(fields, "action")? {
                "assign" => linggan_evidence::assign_target_domain_with_role(
                    database, target_ref, domain_ref, role,
                )
                .await
                .map(|_| ()),
                "role" => {
                    linggan_evidence::set_target_domain_role(database, target_ref, domain_ref, role)
                        .await
                }
                "remove" => {
                    linggan_evidence::remove_target_domain(database, target_ref, domain_ref).await
                }
                _ => return Err("action_invalid".to_owned()),
            }
            .map_err(target_relation_error)?;
            domain_ref
        }
        _ => return Err("unknown_action".to_owned()),
    };
    Ok(Some(collection_management::redirect_path(
        &format!("/collection/domains?domain={domain_ref}"),
        None,
        return_to,
    )))
}

async fn runtime_command(
    database: &Database,
    action: &str,
    fields: &serde_json::Value,
) -> Result<(), String> {
    match action {
        "runtime-register" => {
            register_station(database, command_text(fields, "display_name")?.trim(), 200)
                .await
                .map_err(|error| station_command_error(error, "station_rejected"))?;
        }
        "runtime-rename" => {
            rename_station(
                database,
                command_reference(fields, "station_ref")?,
                command_text(fields, "display_name")?,
            )
            .await
            .map_err(|error| station_command_error(error, "station_name_rejected"))?;
        }
        "runtime-claim-window" => {
            let hours = match fields.get("valid_for_hours") {
                Some(serde_json::Value::Number(value)) => {
                    value.as_i64().and_then(|value| i32::try_from(value).ok())
                }
                Some(serde_json::Value::String(value)) => value.parse::<i32>().ok(),
                _ => None,
            }
            .ok_or_else(|| "invalid_valid_for_hours".to_owned())?;
            open_claim_window(database, command_reference(fields, "station_ref")?, hours)
                .await
                .map_err(|error| station_command_error(error, "claim_window_rejected"))?;
        }
        "runtime-close-window" => {
            close_claim_window(database, command_reference(fields, "station_ref")?)
                .await
                .map_err(|error| station_command_error(error, "close_window_rejected"))?;
        }
        "runtime-retire" => {
            retire_station(
                database,
                command_reference(fields, "station_ref")?,
                "在执行工位页停用",
            )
            .await
            .map_err(|error| station_command_error(error, "retire_rejected"))?;
        }
        "runtime-claims" => {
            claim_installation(
                database,
                command_reference(fields, "installation_ref")?,
                command_reference(fields, "station_ref")?,
            )
            .await
            .map_err(|error| station_command_error(error, "claim_rejected"))?;
        }
        "runtime-accepting" => {
            let accepting = match fields.get("accepting") {
                Some(serde_json::Value::Bool(value)) => Some(*value),
                Some(serde_json::Value::String(value)) => value.parse::<bool>().ok(),
                _ => None,
            }
            .ok_or_else(|| "invalid_accepting".to_owned())?;
            set_station_accepting(
                database,
                command_reference(fields, "station_ref")?,
                accepting,
                "person",
            )
            .await
            .map_err(|error| control_command_error(error, "station_acceptance_rejected"))?;
        }
        "runtime-account-bindings" => {
            bind_observation_account(
                database,
                command_reference(fields, "account_ref")?,
                command_reference(fields, "installation_ref")?,
                "person",
            )
            .await
            .map_err(|error| control_command_error(error, "account_binding_rejected"))?;
        }
        _ => return Err("unknown_action".to_owned()),
    }
    Ok(())
}

fn domain_save_error(
    error: linggan_evidence::observation_domain::ObservationDomainError,
) -> String {
    use linggan_evidence::observation_domain::ObservationDomainError;
    match error {
        ObservationDomainError::DuplicateName => "name_taken",
        ObservationDomainError::EmptyName => "name_required",
        ObservationDomainError::Database(_) | ObservationDomainError::SchemaUnavailable => {
            "domain_storage_unavailable"
        }
        ObservationDomainError::UnknownDomain | ObservationDomainError::InvalidStatus => {
            "save_rejected"
        }
    }
    .to_owned()
}

fn target_relation_error(error: linggan_evidence::CollectionTargetError) -> String {
    use linggan_evidence::CollectionTargetError;
    match error {
        CollectionTargetError::Database(_) | CollectionTargetError::SchemaUnavailable => {
            "relation_storage_unavailable"
        }
        CollectionTargetError::Contract(_)
        | CollectionTargetError::IllegalTransition { .. }
        | CollectionTargetError::UnknownTarget
        | CollectionTargetError::UnknownDomain
        | CollectionTargetError::DomainAlreadyAssigned => "relation_rejected",
    }
    .to_owned()
}

// PostgreSQL integrity errors are explicit constraint rejections. In particular, the
// station owner reports a duplicate display name as SQLSTATE 23505, not a typed variant.
// Transport/pool errors provide no such acknowledgement and must retain the request identity.
fn known_constraint_rejection(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(error) if error.code().is_some_and(|code|code.starts_with("23")))
}

fn station_command_error(error: linggan_evidence::StationError, rejection: &str) -> String {
    use linggan_evidence::StationError;
    match error {
        StationError::Database(error) if known_constraint_rejection(&error) => rejection.to_owned(),
        StationError::Database(_) | StationError::SchemaUnavailable => {
            "station_storage_unavailable".to_owned()
        }
        StationError::Control(error) => control_command_error(error, rejection),
        _ => rejection.to_owned(),
    }
}

fn control_command_error(
    error: linggan_evidence::CollectionControlError,
    rejection: &str,
) -> String {
    use linggan_evidence::CollectionControlError;
    match error {
        CollectionControlError::Database(error) if known_constraint_rejection(&error) => {
            rejection.to_owned()
        }
        CollectionControlError::Database(_) | CollectionControlError::SchemaUnavailable => {
            "control_storage_unavailable".to_owned()
        }
        _ => rejection.to_owned(),
    }
}

#[cfg(test)]
#[path = "collection_management_api_tests.rs"]
mod tests;

#[cfg(test)]
mod command_error_tests {
    use super::*;
    #[test]
    fn domain_and_relation_storage_failures_do_not_claim_a_known_rejection() {
        use linggan_evidence::observation_domain::ObservationDomainError;
        assert_eq!(
            domain_save_error(ObservationDomainError::Database(sqlx::Error::PoolClosed)),
            "domain_storage_unavailable"
        );
        assert_eq!(
            domain_save_error(ObservationDomainError::SchemaUnavailable),
            "domain_storage_unavailable"
        );
        assert_eq!(
            domain_save_error(ObservationDomainError::DuplicateName),
            "name_taken"
        );
        assert_eq!(
            domain_save_error(ObservationDomainError::InvalidStatus),
            "save_rejected"
        );
        assert_eq!(
            target_relation_error(linggan_evidence::CollectionTargetError::Database(
                sqlx::Error::PoolClosed
            )),
            "relation_storage_unavailable"
        );
        assert_eq!(
            target_relation_error(linggan_evidence::CollectionTargetError::SchemaUnavailable),
            "relation_storage_unavailable"
        );
        assert_eq!(
            target_relation_error(linggan_evidence::CollectionTargetError::UnknownTarget),
            "relation_rejected"
        );
    }
    #[test]
    fn typed_owner_rejections_allow_correcting_the_draft_without_an_unknown_lock() {
        use linggan_evidence::CollectionTargetError;
        use linggan_evidence::observation_domain::ObservationDomainError;
        for error in [
            ObservationDomainError::UnknownDomain,
            ObservationDomainError::InvalidStatus,
        ] {
            assert_eq!(domain_save_error(error), "save_rejected");
        }
        for error in [
            CollectionTargetError::UnknownTarget,
            CollectionTargetError::UnknownDomain,
            CollectionTargetError::DomainAlreadyAssigned,
            CollectionTargetError::IllegalTransition {
                from: "dismissed".to_owned(),
                to: "monitoring".to_owned(),
            },
        ] {
            assert_eq!(target_relation_error(error), "relation_rejected");
        }
    }
    #[test]
    fn station_and_nested_control_transport_failures_keep_an_unconfirmed_identity() {
        use linggan_evidence::{CollectionControlError, StationError};
        assert_eq!(
            station_command_error(
                StationError::Database(sqlx::Error::PoolClosed),
                "station_rejected"
            ),
            "station_storage_unavailable"
        );
        assert_eq!(
            station_command_error(StationError::SchemaUnavailable, "claim_window_rejected"),
            "station_storage_unavailable"
        );
        assert_eq!(
            station_command_error(
                StationError::Control(CollectionControlError::Database(sqlx::Error::PoolClosed)),
                "claim_rejected"
            ),
            "control_storage_unavailable"
        );
        assert_eq!(
            control_command_error(
                CollectionControlError::SchemaUnavailable,
                "account_binding_rejected"
            ),
            "control_storage_unavailable"
        );
        assert_eq!(
            station_command_error(StationError::InvalidDisplayName, "station_name_rejected"),
            "station_name_rejected"
        );
        assert_eq!(
            control_command_error(
                CollectionControlError::UnknownAccount,
                "account_binding_rejected"
            ),
            "account_binding_rejected"
        );
    }
}
