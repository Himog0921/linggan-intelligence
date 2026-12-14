//! Dispatch one catalog with several sources and settle each window inside the saved attempt.
use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use crate::{
    ai_foundation::{
        admission,
        batch_store::InputRef,
        store::FoundationError,
        topic_comment_source, topic_research,
        topic_research_packet::{self as packet, assignment_unit},
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    model_settings::ModelError,
    pi_adapter::{PiAdapter, PiRequest, PiResponse, safe_result},
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Publication {
    invocation: Uuid,
    unit_ref: Uuid,
    prompt_version_ref: Uuid,
    context: Value,
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<(PiRequest, Publication), ExecutorError> {
    let InputRef::TopicAssignmentUnit {
        unit_ref,
        collection_run_ref,
    } = item.input
    else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_for_topic_preparation_in(&mut tx).await? {
        return Err(FoundationError::AdmissionDenied(vec!["batch_cancelled".into()]).into());
    }
    admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
        .await?;
    admission::check_queue_input_scope(&mut tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    let compatible: bool = sqlx::query_scalar("SELECT EXISTS(
        SELECT 1 FROM linggan_ai_task_config cfg JOIN linggan_ai_selectable_prompt_version p ON p.version_ref=cfg.prompt_version_ref
        WHERE cfg.task_config_ref=$1 AND p.task_key='topic_research')")
        .bind(item.task_config_ref).fetch_one(&mut *tx).await?;
    if !compatible {
        return Err(FoundationError::AdmissionDenied(vec!["task_retired".into()]).into());
    }
    let (domain, source_kind, versions): (Uuid, String, Value) = sqlx::query_as(
        "SELECT domain_ref,source_kind,catalog_versions FROM linggan_topic_assignment_unit WHERE unit_ref=$1 AND item_ref=$2",
    ).bind(unit_ref).bind(item.item_ref).fetch_one(&mut *tx).await?;
    let catalog = crate::topic_map_core::catalog_in(&mut tx, domain)
        .await
        .map_err(|error| match error {
            ModelError::Database(error) => ExecutorError::from(error),
            _ => ExecutorError::Invalid,
        })?;
    if topic_comment_source::catalog_versions(&catalog) != versions {
        return Err(FoundationError::AdmissionDenied(vec!["topic_catalog_changed".into()]).into());
    }
    let (sources, unavailable) = load_sources(
        &mut tx,
        item,
        unit_ref,
        domain,
        &source_kind,
        collection_run_ref,
        &catalog,
    )
    .await?;
    let mut packet = assignment_unit::assemble(&sources)?;
    packet.context["unavailableWindows"] = json!(unavailable);
    let fingerprint = linggan_evidence::creator_discovery::hash(&packet.payload.to_string());
    let super::research_call::Call {
        invocation,
        request,
        prompt_version_ref,
    } = super::research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        super::research_call::Input {
            contract: assignment_unit::CONTRACT,
            reference: unit_ref,
            fingerprint: &fingerprint,
            payload: json!({"packet":packet.payload}),
            response_schema: crate::ai_foundation::transport::ResponseSchema {
                name: "topic_assignment_unit".into(),
                schema: packet.schema,
            },
            material_class: if source_kind == "comment" {
                "comment_material"
            } else {
                "note_material"
            },
        },
    )
    .await?;
    sqlx::query("INSERT INTO linggan_topic_research_dispatch(item_ref,invocation_ref,context) VALUES($1,$2,$3)")
        .bind(item.item_ref).bind(invocation).bind(&packet.context).execute(&mut *tx).await?;
    item.refresh_dispatch_lease_in(&mut tx).await?;
    tx.commit().await?;
    Ok((
        request,
        Publication {
            invocation,
            unit_ref,
            prompt_version_ref,
            context: packet.context,
        },
    ))
}

async fn load_sources(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    unit_ref: Uuid,
    domain: Uuid,
    source_kind: &str,
    collection_run_ref: Option<Uuid>,
    catalog: &Value,
) -> Result<(Vec<(Uuid, packet::Packet)>, Vec<Uuid>), ExecutorError> {
    let windows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT w.window_ref FROM linggan_topic_assignment_unit_window w
         JOIN linggan_topic_research_stage s USING(window_ref)
         WHERE w.unit_ref=$1 AND s.item_ref=$2 AND s.stage_number=0 ORDER BY w.position",
    )
    .bind(unit_ref)
    .bind(item.item_ref)
    .fetch_all(&mut **tx)
    .await?;
    if windows.is_empty() || windows.len() > assignment_unit::MAX_SOURCES {
        return Err(ExecutorError::Invalid);
    }
    let mut sources = Vec::new();
    let mut unavailable = Vec::new();
    for window in windows {
        let input = match topic_research::frozen_in(tx, window).await {
            Ok(value) => value,
            Err(FoundationError::AdmissionDenied(_)) => {
                unavailable.push(window);
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if input.domain["domainRef"] != json!(domain)
            || topic_comment_source::is_comment(&input) != (source_kind == "comment")
        {
            return Err(ExecutorError::Invalid);
        }
        if collection_run_ref.is_some() {
            let core = serde_json::from_value(input.coverage["coreRef"].clone())
                .map_err(|_| ExecutorError::Invalid)?;
            let now = linggan_evidence::research_dossier::cutoff_in(tx, None)
                .await
                .map_err(FoundationError::from)?;
            match crate::ai_foundation::content_understanding::check_selected_video_core_in(
                tx, domain, input.work.work_ref, core, &now,
            ).await {
                Ok(()) => {}
                Err(FoundationError::AdmissionDenied(_)) => {
                    unavailable.push(window);
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
        }
        match assignment_unit::source_packet(tx, window, &input, &catalog).await {
            Ok(packet) => sources.push((window, packet)),
            Err(FoundationError::AdmissionDenied(_)) => unavailable.push(window),
            Err(error) => return Err(error.into()),
        }
    }
    if sources.is_empty() {
        return Err(FoundationError::AdmissionDenied(vec!["ai_source_unavailable".into()]).into());
    }
    Ok((sources, unavailable))
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let (request, prepared) = match super::super::preparation::topic(prepare(db, item, secrets)).await {
        Ok(prepared) => prepared,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            let reason = reasons
                .first()
                .map(String::as_str)
                .unwrap_or("admission_denied");
            return match reason {
                "task_retired" => item.skip_unattempted(db, "task_retired").await,
                "topic_catalog_changed" => item.skip_unattempted(db, "topic_catalog_changed").await,
                "ai_source_unavailable" => item.skip_unattempted(db, "ai_source_unavailable").await,
                _ => item.defer(db, reason).await,
            };
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &request).await;
    if let Some(reply) = &response {
        super::returned::capture(db, item, prepared.invocation, &prepared, reply).await?;
        return super::returned::publication_result(
            settle(db, item, &prepared, Some(reply), false).await,
        );
    }
    receipt::finalize(db, item, prepared.invocation, response.as_ref(), || {
        settle(db, item, &prepared, response.as_ref(), false)
    })
    .await
}

pub(super) async fn settle(
    db: &Database,
    item: &ClaimedItem,
    prepared: &Publication,
    response: Option<&PiResponse>,
    terminal_unknown: bool,
) -> Result<(), ExecutorError> {
    let (mut tx, cancelled) = super::returned::lock_publication(
        db,
        item,
        prepared.invocation,
        response,
        terminal_unknown,
    )
    .await?;
    let allowed = !cancelled
        && recheck(
            admission::check_queue_configuration(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                true,
            )
            .await,
        )?
        && recheck(
            admission::check_queue_input_scope(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                &item.input,
            )
            .await,
        )?;
    let (accepted, rejected, failure) =
        if let Some(reply) = response.filter(|reply| reply.ok && allowed) {
            apply_reply(&mut tx, item, prepared, reply).await?
        } else {
            (0, 0, None)
        };
    let success = allowed && accepted > 0;
    let failure = failure.or_else(|| {
        super::research_call::failure(response, allowed, success, "topic_publication_withheld")
    });
    let output = json!({"requestRef":prepared.unit_ref,"methodVersion":assignment_unit::CONTRACT,
        "sourceCount":accepted+rejected,"acceptedWindows":accepted,"failedWindows":rejected});
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    result["requestRef"] = json!(prepared.unit_ref);
    result["promptVersion"] = json!(prepared.prompt_version_ref);
    result["sourceCount"] = json!(
        prepared.context["sources"].as_array().map_or(0, Vec::len)
            + prepared.context["unavailableWindows"]
                .as_array()
                .map_or(0, Vec::len)
    );
    sqlx::query("INSERT INTO linggan_topic_research_stage_result(item_ref,invocation_ref,output,failure_code) VALUES($1,$2,$3,$4)")
        .bind(item.item_ref).bind(prepared.invocation).bind(success.then_some(&output)).bind(failure)
        .execute(&mut *tx).await?;
    if terminal_unknown {
        super::returned::reconcile_in(
            &mut tx,
            prepared.invocation,
            response.ok_or(ExecutorError::Invalid)?,
            success,
            cancelled,
            failure,
        )
        .await?;
    } else {
        receipt::observe_in(&mut tx, prepared.invocation, response).await?;
        finish_invocation_in(
            &mut tx,
            prepared.invocation,
            response,
            success,
            failure,
            &result,
        )
        .await?;
        receipt::write_item_in(
            &mut tx,
            item,
            ItemResult {
                success,
                cancelled,
                output: success.then_some(&output),
                failure,
                counts_as_failure: !success
                    && allowed
                    && failure != Some("topic_catalog_changed")
                    && !receipt::not_dispatched(response),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn apply_reply(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    prepared: &Publication,
    reply: &PiResponse,
) -> Result<(usize, usize, Option<&'static str>), ExecutorError> {
    let Ok(decisions) = assignment_unit::reply_sources(
        reply.text.as_deref().unwrap_or_default(),
        &prepared.context,
    ) else {
        return Ok((0, 0, Some("topic_assignment_unit_invalid")));
    };
    sqlx::query("SAVEPOINT assignment_unit_catalog")
        .execute(&mut **tx)
        .await?;
    let mut accepted = 0;
    let mut rejected = 0;
    let sources = prepared.context["sources"]
        .as_array()
        .ok_or(ExecutorError::Invalid)?;
    for source in sources {
        let window = serde_json::from_value(source["windowRef"].clone())
            .map_err(|_| ExecutorError::Invalid)?;
        let key = source["sourceKey"].as_str().ok_or(ExecutorError::Invalid)?;
        let result = match decisions.get(key) {
            None => Err("topic_assignment_source_missing"),
            Some(None) => Err("topic_assignment_source_invalid"),
            Some(Some(decisions)) => {
                publish_source(tx, prepared, window, source, decisions).await?
            }
        };
        match result {
            Ok(()) => accepted += 1,
            Err("topic_catalog_changed") => {
                sqlx::query("ROLLBACK TO SAVEPOINT assignment_unit_catalog")
                    .execute(&mut **tx)
                    .await?;
                return Ok((0, 0, Some("topic_catalog_changed")));
            }
            Err(code) => {
                write_source_failure(tx, item, prepared.invocation, window, code).await?;
                rejected += 1;
            }
        }
    }
    let unavailable: Vec<Uuid> =
        serde_json::from_value(prepared.context["unavailableWindows"].clone())
            .map_err(|_| ExecutorError::Invalid)?;
    for window in unavailable {
        write_source_failure(
            tx,
            item,
            prepared.invocation,
            window,
            "topic_publication_withheld",
        )
        .await?;
        rejected += 1;
    }
    Ok((
        accepted,
        rejected,
        (accepted == 0).then_some("topic_assignment_source_invalid"),
    ))
}

fn recheck(result: Result<(), FoundationError>) -> Result<bool, ExecutorError> {
    match result {
        Ok(()) => Ok(true),
        Err(FoundationError::AdmissionDenied(_)) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

async fn publish_source(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    prepared: &Publication,
    window: Uuid,
    source: &Value,
    decisions: &Value,
) -> Result<Result<(), &'static str>, ExecutorError> {
    let input = match topic_research::frozen_in(tx, window).await {
        Ok(input) => input,
        Err(FoundationError::AdmissionDenied(_)) => return Ok(Err("topic_publication_withheld")),
        Err(error) => return Err(error.into()),
    };
    let context = assignment_unit::source_context(&prepared.context, source);
    let parsed = match assignment_unit::validate_source(decisions, &input, &context) {
        Ok(parsed) => parsed,
        Err(code) => return Ok(Err(code)),
    };
    sqlx::query("SAVEPOINT assignment_source")
        .execute(&mut **tx)
        .await?;
    let result =
        packet::publish_in(tx, window, prepared.invocation, &input, &context, &parsed).await;
    if result.is_err() {
        sqlx::query("ROLLBACK TO SAVEPOINT assignment_source")
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("RELEASE SAVEPOINT assignment_source")
        .execute(&mut **tx)
        .await?;
    match result {
        Ok(()) => Ok(Ok(())),
        Err(ModelError::Database(error)) => Err(error.into()),
        Err(ModelError::Conflict) => Ok(Err("topic_catalog_changed")),
        Err(_) => Ok(Err("topic_assignment_source_invalid")),
    }
}

async fn write_source_failure(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    invocation: Uuid,
    window: Uuid,
    code: &str,
) -> Result<(), ExecutorError> {
    sqlx::query("INSERT INTO linggan_topic_assignment_window_failure(window_ref,item_ref,invocation_ref,failure_code) VALUES($1,$2,$3,$4)")
        .bind(window).bind(item.item_ref).bind(invocation).bind(code).execute(&mut **tx).await?;
    Ok(())
}
