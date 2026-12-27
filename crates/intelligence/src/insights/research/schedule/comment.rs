use crate::{
    comment_cleaning::{CLEANER_VERSION, CleanComment, clean},
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use super::{
    Change,
    comment_legacy::{self, Current, Legacy},
    need::{self, Need},
};
use crate::insights::research::source::{context_version, observation_version};

const QUESTION: &str = "comment_understanding";
const METHOD: &str = "comment-understanding.v1";
const TARGET_CONTRACT: &str = "insights-comment-target.v1";

pub(super) async fn process(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    profile: Uuid,
    revision: i32,
) -> sqlx::Result<()> {
    let row = sqlx::query(include_str!("comment_source.sql"))
        .bind(change.work)
        .bind(&change.target)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row else {
        return finish(
            tx,
            change,
            profile,
            revision,
            Target {
                input: "missing_observation".into(),
                state: "blocked",
                reason: "comment_source_missing",
                detail: json!({"contract":TARGET_CONTRACT}),
                ..Default::default()
            },
        )
        .await;
    };
    let (mut target, observation) = prepare(&row, change)?;
    if let Some(observation) =
        observation.filter(|_| matches!(target.state, "handed_off" | "waiting"))
    {
        target.legacy = comment_legacy::find(
            tx,
            change,
            Current {
                raw: observation.raw,
                cleaned: &observation.cleaned,
                speaker: observation.speaker,
                confirmed_parent: observation.parent,
                parent_text: observation
                    .readable_parent
                    .as_ref()
                    .map(|value| value.text.as_str()),
                is_reply: observation.is_reply,
            },
        )
        .await?;
    }
    // A legacy result with an unverified match cannot close a context gap.
    if let Some(legacy) = target
        .legacy
        .as_ref()
        .filter(|old| target.state != "waiting" || old.state != "handed_off")
    {
        target.state = legacy.state;
        target.reason = legacy.reason;
    }
    finish(tx, change, profile, revision, target).await
}

struct Observation<'a> {
    raw: &'a str,
    cleaned: CleanComment,
    speaker: Option<&'a str>,
    parent: Option<&'a str>,
    readable_parent: Option<CleanComment>,
    is_reply: bool,
}

fn prepare<'a>(
    row: &'a PgRow,
    change: &Change,
) -> sqlx::Result<(Target<'a>, Option<Observation<'a>>)> {
    let source: Uuid = row.try_get("material_ref")?;
    let raw: Option<&str> = row.try_get("raw_text")?;
    let speaker: Option<&str> = row.try_get("speaker")?;
    let parent: Option<&str> = row.try_get("parent_key")?;
    let is_reply: bool = row.try_get("is_reply")?;
    let parent_text: Option<&str> = row.try_get("parent_text")?;
    let parent_speaker: Option<&str> = row.try_get("parent_speaker")?;

    let mut detail = source_detail(
        row,
        change,
        source,
        speaker,
        is_reply,
        Parent {
            key: parent,
            speaker: parent_speaker,
            text: parent_text,
        },
    )?;
    let gate: Option<&str> = row.try_get("reason")?;
    let Some(raw) = raw.filter(|raw| !raw.contains(['█', '�'])) else {
        let reason = gate.unwrap_or("comment_text_unverifiable");
        if reason == "work_author_unknown" {
            detail["work_author_known"] = json!(false);
        }
        return Ok((
            Target {
                input: reason.into(),
                state: "blocked",
                reason,
                detail,
                ..Default::default()
            },
            None,
        ));
    };
    let cleaned = clean(raw);
    let raw_digest = content_hash(raw);
    let research_digest = content_hash(&cleaned.text);
    let speaker_key = speaker.map(|value| content_hash(&json!([change.work, value]).to_string()));
    detail["source_version"] = json!(observation_version("comment", source, &raw_digest));
    detail["raw_digest"] = json!(raw_digest);
    detail["speaker_key"] = json!(speaker_key);
    detail["work_author_known"] = json!(true);
    detail["cleaner_version"] = json!(CLEANER_VERSION);
    detail["clean_state"] = json!(cleaned.state);
    detail["clean_reasons"] = json!(cleaned.reasons);
    detail["research_text_digest"] = json!(research_digest);
    detail["offsets"] = json!(cleaned.offsets);
    let input = content_hash(
        &json!([
            TARGET_CONTRACT,
            CLEANER_VERSION,
            research_digest,
            speaker_key,
            cleaned.state
        ])
        .to_string(),
    );

    let (context, readable_parent) = context_requirement(
        row,
        &mut detail,
        Parent {
            key: parent,
            speaker: parent_speaker,
            text: parent_text,
        },
        is_reply,
        &cleaned.state,
    )?;
    let (state, reason) = match cleaned.state.as_str() {
        "direct" => ("handed_off", "awaiting_p12"),
        "context" if readable_parent.is_some() => ("handed_off", "awaiting_p12"),
        "context" if is_reply => ("waiting", "comment_context_missing"),
        "context" => ("waiting", "comment_context_undetermined"),
        _ => ("blocked", "comment_excluded_by_cleaner"),
    };
    Ok((
        Target {
            input,
            context,
            state,
            reason,
            detail,
            legacy: None,
        },
        Some(Observation {
            raw,
            cleaned,
            speaker,
            parent,
            readable_parent,
            is_reply,
        }),
    ))
}

struct Parent<'a> {
    key: Option<&'a str>,
    speaker: Option<&'a str>,
    text: Option<&'a str>,
}

fn source_detail(
    row: &PgRow,
    change: &Change,
    source: Uuid,
    speaker: Option<&str>,
    is_reply: bool,
    parent: Parent<'_>,
) -> sqlx::Result<Value> {
    let Parent {
        key: parent,
        speaker: parent_speaker,
        text: parent_text,
    } = parent;
    let relation = match (is_reply, parent, parent_text) {
        (false, _, _) => "root",
        (true, None, _) => "thread_only",
        (true, Some(_), None) => "direct_parent_unavailable",
        (true, Some(_), Some(_)) => "direct",
    };
    Ok(json!({
        "contract":TARGET_CONTRACT,
        "source_ref":source,
        "source_domain_ref":change.domain,
        "root_key":row.try_get::<&str,_>("root_comment_external_id")?,
        "parent_key":parent,
        "reported_parent_key":row.try_get::<Option<&str>,_>("reported_parent_key")?,
        "parent_evidence":row.try_get::<Option<&str>,_>("parent_identity_source_field")?,
        "relation_state":relation,
        "relation_speaker":match speaker.zip(parent_speaker).filter(|_| relation=="direct") {
            Some((speaker,parent)) if speaker==parent => "same",
            Some(_) => "different",
            None => "unknown"
        },
        "relation_event":"unknown",
        "received_at":row.try_get::<&str,_>("received_at")?,
        "observed_at":row.try_get::<&str,_>("observed_at")?,
        "occurred_at":row.try_get::<Option<&str>,_>("occurred_at")?,
    }))
}

fn context_requirement(
    row: &PgRow,
    detail: &mut Value,
    parent: Parent<'_>,
    is_reply: bool,
    clean_state: &str,
) -> sqlx::Result<(String, Option<CleanComment>)> {
    let Parent {
        key: parent,
        speaker: parent_speaker,
        text: parent_text,
    } = parent;
    let needs_parent = clean_state == "context";
    let readable_parent = parent_text
        .filter(|text| !text.contains(['█', '�']))
        .map(clean)
        .filter(|value| matches!(value.state.as_str(), "direct" | "context"));
    let context = if needs_parent {
        detail["context_requirement"] = json!(if is_reply { "parent" } else { "undetermined" });
        if let Some((parent, raw)) = parent
            .zip(parent_text)
            .filter(|_| readable_parent.is_some())
        {
            let version = context_version(parent, raw, parent_speaker.unwrap_or_default());
            detail["context"] = json!({"type":"parent","version":version,
                "source_ref":row.try_get::<Option<Uuid>,_>("parent_source_ref")?});
            version
        } else {
            content_hash(&json!(["context_missing", parent, is_reply]).to_string())
        }
    } else {
        detail["context_requirement"] = json!("none");
        detail["context"] = json!({"type":"none"});
        String::new()
    };

    Ok((context, readable_parent))
}

#[derive(Default)]
struct Target<'a> {
    input: String,
    context: String,
    state: &'a str,
    reason: &'a str,
    detail: Value,
    legacy: Option<Legacy>,
}

async fn finish(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    profile: Uuid,
    revision: i32,
    mut target: Target<'_>,
) -> sqlx::Result<()> {
    if let Some(ref legacy) = target.legacy {
        target.detail["legacy"] = legacy.detail.clone();
    }
    let (need, _) = need::record(
        tx,
        change,
        profile,
        revision,
        &Need {
            lane: "B",
            target: &change.target,
            question: QUESTION,
            input: &target.input,
            context: &target.context,
            state: target.state,
            reason: Some(target.reason),
            detail: &target.detail,
        },
    )
    .await?;
    if let Some(legacy) = target.legacy {
        sqlx::query(
            "INSERT INTO insights_research_binding
              (need_ref,producer_kind,command_ref,supplier_request_ref,batch_ref,item_ref,method,
               input_fingerprint,disposition,reason,accepted_result_ref)
             VALUES($1,'comment_understanding',$2,$3,$4,$5,$6,$7,$8,$9,$10)
             ON CONFLICT(need_ref,producer_kind,input_fingerprint) DO UPDATE SET
              command_ref=EXCLUDED.command_ref,supplier_request_ref=EXCLUDED.supplier_request_ref,
              batch_ref=EXCLUDED.batch_ref,item_ref=EXCLUDED.item_ref,
              disposition=EXCLUDED.disposition,reason=EXCLUDED.reason,
              accepted_result_ref=EXCLUDED.accepted_result_ref",
        )
        .bind(need)
        .bind(legacy.command)
        .bind(legacy.request)
        .bind(legacy.batch)
        .bind(legacy.item)
        .bind(METHOD)
        .bind(legacy.input_fingerprint)
        .bind(if legacy.accepted.is_some() {
            "existing"
        } else {
            legacy.state
        })
        .bind(legacy.reason)
        .bind(legacy.accepted)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
