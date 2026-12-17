//! Media-slot qualification layered on the existing runtime media fact chain.

use crate::{material_admission, producer_runtime::ProducerRuntimeError};
use linggan_contracts::ProducerCapturePackage;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

pub(crate) fn record_disposition(
    package: &ProducerCapturePackage,
    record_ordinal: usize,
    record: &Value,
) -> Option<(&'static str, &'static str)> {
    if package.package_kind() != "media_slots" {
        return None;
    }
    let duplicated_observation = crate::material_contract_validation::duplicate_value(
        package,
        record_ordinal,
        "/observationRef",
        record,
    );
    let duplicated_slot = crate::material_contract_validation::duplicate_value(
        package,
        record_ordinal,
        "/slotKey",
        record,
    );
    Some(
        if !duplicated_observation && !duplicated_slot && media_record(package, record).is_some() {
            ("accepted_for_media_identity", "media_origin_contract_valid")
        } else if duplicated_observation {
            ("quarantined", "media_observation_identity_duplicate")
        } else if duplicated_slot {
            ("quarantined", "media_slot_identity_duplicate")
        } else {
            ("quarantined", "media_origin_contract_invalid")
        },
    )
}

pub(crate) async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    package: &ProducerCapturePackage,
    accepted_ordinals: &HashSet<i32>,
) -> Result<(), ProducerRuntimeError> {
    let content_id = target_content_id(package);
    let author_id = target_author_id(package);
    if content_id.is_none() && author_id.is_none() {
        return Ok(());
    }
    let content_public_ref = match content_id {
        Some(content_id) => {
            Some(material_admission::ensure_content(tx, package, content_id).await?)
        }
        None => None,
    };
    if package.package_kind() == "media_bytes" {
        let Some(content_public_ref) = content_public_ref else {
            return Ok(());
        };
        return material_admission::insert_lane_observation(
            tx,
            package,
            "media_bytes",
            Some(content_public_ref),
            None,
            0,
        )
        .await;
    }
    if package.package_kind() != "media_slots" {
        return Ok(());
    }
    let mut retained = 0;
    let mut first_image_uri = None;
    for (ordinal, value) in package.records().iter().enumerate() {
        if !accepted_ordinals.contains(&i32::try_from(ordinal).expect("record count is bounded")) {
            continue;
        }
        let Some(media) = media_record(package, value) else {
            continue;
        };
        // Douyin sends image:1 followed by a cover alias for the same photo.
        // Keep both observations, but only queue the first copy. Never suppress
        // a cover with its own fallback URI or a cover that arrived first.
        let duplicate_cover = media.role == "cover"
            && media.candidates.len() == 1
            && first_image_uri == Some(media.primary_uri);
        if package.platform() == "douyin" && media.role == "image" && media.producer_ordinal == 1 {
            first_image_uri = Some(media.primary_uri);
        }
        insert_slot_and_origin(tx, package, content_public_ref, ordinal, media, duplicate_cover)
            .await?;
        retained += 1;
    }
    material_admission::insert_lane_observation(
        tx,
        package,
        "media_slots",
        content_public_ref,
        author_id,
        retained,
    )
    .await
}

pub(crate) async fn identity_conflict_reason(
    tx: &mut Transaction<'_, Postgres>,
    package: &ProducerCapturePackage,
    record: &Value,
) -> Result<Option<&'static str>, ProducerRuntimeError> {
    let Some(media) = media_record(package, record) else {
        return Ok(None);
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(media.slot_key)
        .execute(&mut **tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text,1))")
        .bind(media.observation_ref)
        .execute(&mut **tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let existing = sqlx::query(
        "SELECT platform,content_external_id,role,ordinal FROM linggan_media_slot WHERE slot_key=$1",
    )
    .bind(media.slot_key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if existing.is_some_and(|row| {
        row.get::<String, _>("platform") != package.platform()
            || row.get::<String, _>("content_external_id") != media.subject_external_id
            || row.get::<String, _>("role") != media.role
            || row.get::<i32, _>("ordinal") != media.producer_ordinal
    }) {
        return Ok(Some("media_slot_identity_conflict"));
    }
    let observation_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_media_observation WHERE observation_ref=$1)",
    )
    .bind(media.observation_ref)
    .fetch_one(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    Ok(observation_exists.then_some("media_observation_identity_conflict"))
}

async fn insert_slot_and_origin(
    tx: &mut Transaction<'_, Postgres>,
    package: &ProducerCapturePackage,
    content_public_ref: Option<Uuid>,
    record_ordinal: usize,
    media: MediaRecord<'_>,
    duplicate_cover: bool,
) -> Result<(), ProducerRuntimeError> {
    // `FOR UPDATE` cannot lock an absent row. Serialize the natural key before first insert;
    // generation is then calculated while the same transaction-level lock remains held.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(media.slot_key)
        .execute(&mut **tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let existing = sqlx::query("SELECT platform,content_external_id,role,ordinal FROM linggan_media_slot WHERE slot_key=$1 FOR UPDATE")
        .bind(media.slot_key).fetch_optional(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    if let Some(row) = existing {
        if row.get::<String, _>("platform") != package.platform()
            || row.get::<String, _>("content_external_id") != media.subject_external_id
            || row.get::<String, _>("role") != media.role
            || row.get::<i32, _>("ordinal") != media.producer_ordinal
        {
            return Err(ProducerRuntimeError::MaterialIdentityConflict);
        }
    } else {
        sqlx::query("INSERT INTO linggan_media_slot (slot_key,platform,content_external_id,role,ordinal,first_package_ref) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(media.slot_key).bind(package.platform()).bind(media.subject_external_id).bind(media.role).bind(media.producer_ordinal).bind(package.package_ref())
            .execute(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
        sqlx::query("SELECT slot_key FROM linggan_media_slot WHERE slot_key=$1 FOR UPDATE")
            .bind(media.slot_key)
            .fetch_one(&mut **tx)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
    }
    let generation: i32 = sqlx::query_scalar("SELECT COALESCE(max(source_generation),0)+1 FROM linggan_material_media_origin WHERE slot_key=$1")
        .bind(media.slot_key).fetch_one(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    sqlx::query("INSERT INTO linggan_media_observation (observation_ref,slot_key,package_ref,observed_external_uri,observed_at) VALUES ($1,$2,$3,$4,$5)")
        .bind(media.observation_ref).bind(media.slot_key).bind(package.package_ref()).bind(media.primary_uri).bind(package.observed_at())
        .execute(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    let live = media.purpose == "live_photo";
    let has_still = !media.still_candidates.is_empty();
    let has_motion = !media.motion_candidates.is_empty();
    sqlx::query("INSERT INTO linggan_material_media_origin (observation_ref,content_public_ref,slot_key,package_ref,record_ordinal,source_generation,purpose,producer_ordinal,display_ordinal,display_order_state,display_order_basis,candidate_set_state,composite_state,live_photo_still_state,live_photo_motion_state) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'OBSERVED_SET',$12,$13,$14)")
        .bind(media.observation_ref).bind(content_public_ref).bind(media.slot_key).bind(package.package_ref())
        .bind(i32::try_from(record_ordinal).expect("package record count is bounded")).bind(generation).bind(media.purpose).bind(media.producer_ordinal)
        .bind(media.display_ordinal).bind(if media.display_ordinal.is_some() {"KNOWN"} else {"UNKNOWN"})
        .bind(if media.display_ordinal.is_some() {"platform_explicit"} else {"unknown"})
        // A slot package has observed candidate references; it has not acquired either byte
        // component yet. Even when both still and motion candidates are present, the immutable
        // origin therefore remains PARTIAL until the separate acquisition lane materializes them.
        .bind(if live { "PARTIAL" } else { "NOT_APPLICABLE" })
        .bind(live.then_some(if has_still { "OBSERVED" } else { "UNKNOWN" }))
        .bind(live.then_some(if has_motion { "OBSERVED" } else { "UNKNOWN" }))
        .execute(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    insert_resource_relation(tx, package, content_public_ref, &media).await?;
    let component_candidates = if live && (has_still || has_motion) {
        media
            .still_candidates
            .iter()
            .map(|uri| ("still", *uri))
            .chain(media.motion_candidates.iter().map(|uri| ("motion", *uri)))
            .collect::<Vec<_>>()
    } else {
        media
            .candidates
            .iter()
            .map(|uri| ("single", *uri))
            .collect()
    };
    let mut previous_component = "";
    for (index, (component_kind, uri)) in component_candidates.iter().enumerate() {
        let producer_primary = previous_component != *component_kind;
        previous_component = component_kind;
        sqlx::query("INSERT INTO linggan_material_media_candidate (candidate_ref,observation_ref,candidate_ordinal,external_uri,producer_primary,source_field,source_field_state,expires_at,expires_at_state,component_kind) VALUES ($1,$2,$3,$4,$5,NULL,'UNKNOWN',NULL,'UNKNOWN',$6)")
                .bind(Uuid::new_v4()).bind(media.observation_ref).bind(i32::try_from(index + 1).expect("candidate list is bounded"))
                .bind(uri).bind(producer_primary).bind(component_kind).execute(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    }
    let components = component_candidates
        .iter()
        .map(|(component, _)| *component)
        .collect::<HashSet<_>>();
    if !duplicate_cover {
        enqueue_media_acquisition(tx, media.observation_ref, &components, live).await?;
    }
    Ok(())
}

async fn insert_resource_relation(
    tx: &mut Transaction<'_, Postgres>,
    package: &ProducerCapturePackage,
    content_public_ref: Option<Uuid>,
    media: &MediaRecord<'_>,
) -> Result<(), ProducerRuntimeError> {
    let relationship_kind = match media.purpose {
        "author_avatar" => "author.avatar",
        "comment_image" => "comment.image",
        "cover" => "content.cover",
        "body_image" => "content.image",
        "video" | "live_photo" => "content.video",
        _ => return Err(ProducerRuntimeError::MaterialIdentityConflict),
    };
    let subject_public_ref = if media.subject_kind == "content" {
        content_public_ref
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO linggan_media_resource_relation \
         (relation_ref,platform,subject_kind,subject_external_id,subject_public_ref,relationship_kind,relationship_ordinal,slot_key,source_package_ref) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) \
         ON CONFLICT (platform,subject_kind,subject_external_id,relationship_kind,relationship_ordinal) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(package.platform())
    .bind(media.subject_kind)
    .bind(media.subject_external_id)
    .bind(subject_public_ref)
    .bind(relationship_kind)
    .bind(media.producer_ordinal)
    .bind(media.slot_key)
    .bind(package.package_ref())
    .execute(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let stored_slot_key: String = sqlx::query_scalar(
        "SELECT slot_key FROM linggan_media_resource_relation \
         WHERE platform=$1 AND subject_kind=$2 AND subject_external_id=$3 \
           AND relationship_kind=$4 AND relationship_ordinal=$5",
    )
    .bind(package.platform())
    .bind(media.subject_kind)
    .bind(media.subject_external_id)
    .bind(relationship_kind)
    .bind(media.producer_ordinal)
    .fetch_one(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if stored_slot_key != media.slot_key {
        return Err(ProducerRuntimeError::MaterialIdentityConflict);
    }
    Ok(())
}

/// Each distinct source-media observation gets bounded byte-acquisition work. Discovery covers
/// used to be the only producer; detail slots now use the same durable work table rather than a
/// second download queue.
async fn enqueue_media_acquisition(
    tx: &mut Transaction<'_, Postgres>,
    observation_ref: Uuid,
    components: &HashSet<&str>,
    live_photo: bool,
) -> Result<(), ProducerRuntimeError> {
    // Keep observed component candidates as evidence; only still bytes are retained.
    for component in components
        .iter()
        .filter(|component| !live_photo || **component == "still")
    {
        sqlx::query(
            "INSERT INTO linggan_media_acquisition_work \
                 (work_ref,observation_ref,component_kind) VALUES ($1,$2,$3) \
                 ON CONFLICT (observation_ref,component_kind) DO NOTHING",
        )
        .bind(Uuid::new_v4())
        .bind(observation_ref)
        .bind(component)
        .execute(&mut **tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    }
    Ok(())
}

struct MediaRecord<'a> {
    slot_key: &'a str,
    observation_ref: Uuid,
    primary_uri: &'a str,
    candidates: Vec<&'a str>,
    still_candidates: Vec<&'a str>,
    motion_candidates: Vec<&'a str>,
    subject_kind: &'static str,
    subject_external_id: &'a str,
    role: &'a str,
    purpose: &'static str,
    producer_ordinal: i32,
    display_ordinal: Option<i32>,
}

fn media_record<'a>(
    package: &ProducerCapturePackage,
    record: &'a Value,
) -> Option<MediaRecord<'a>> {
    if record.get("kind")?.as_str()? != "media_slot" {
        return None;
    }
    let subject_external_id = record.pointer("/sourceObject/externalId")?.as_str()?.trim();
    let subject_type = record.pointer("/sourceObject/type")?.as_str()?.trim();
    if subject_external_id.is_empty()
        || record.pointer("/sourceObject/platform")?.as_str()? != package.platform()
    {
        return None;
    }
    let role = record.pointer("/slot/role")?.as_str()?.trim();
    let purpose = match role {
        "image" => "body_image",
        "cover" => "cover",
        "video" => "video",
        "live_photo" => "live_photo",
        "avatar" => "author_avatar",
        "comment_image" => "comment_image",
        _ => return None,
    };
    let subject_kind = match (role, subject_type) {
        ("avatar", "author")
            if record
                .get("contextContentExternalId")
                .and_then(Value::as_str)
                .map(str::trim)
                == target_content_id(package) =>
        {
            "author"
        }
        // A profile-page author avatar has no observed work context.  Its package target and
        // source object must therefore agree on the stable author identity; no synthetic
        // content resource is created merely to get bytes through the media lifecycle.
        ("avatar", "author")
            if record.get("contextContentExternalId").is_none()
                && Some(subject_external_id) == target_author_id(package) =>
        {
            "author"
        }
        ("comment_image", "comment")
            if record
                .get("contextContentExternalId")
                .and_then(Value::as_str)
                .map(str::trim)
                == target_content_id(package) =>
        {
            "comment"
        }
        ("image" | "cover" | "video" | "live_photo", "content")
            if Some(subject_external_id) == target_content_id(package) =>
        {
            "content"
        }
        _ => return None,
    };
    let producer_ordinal = record
        .pointer("/slot/ordinal")?
        .as_i64()
        .filter(|value| *value > 0)
        .and_then(|value| i32::try_from(value).ok())?;
    let slot_key = record.get("slotKey")?.as_str()?.trim();
    if slot_key
        != canonical_slot_key(
            package.platform(),
            subject_kind,
            subject_external_id,
            role,
            producer_ordinal,
        )
    {
        return None;
    }
    let observation_ref = Uuid::parse_str(record.get("observationRef")?.as_str()?).ok()?;
    let primary_uri = record.pointer("/observation/externalUri")?.as_str()?.trim();
    let candidates = record
        .pointer("/observation/candidateUris")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .map(str::trim)
        .collect::<Vec<_>>();
    let component_candidates = |component: &str| {
        record
            .pointer(&format!(
                "/observation/components/{component}/candidateUris"
            ))
            .and_then(Value::as_array)
            .and_then(|values| {
                values
                    .iter()
                    .map(Value::as_str)
                    .collect::<Option<Vec<_>>>()
                    .map(|items| items.into_iter().map(str::trim).collect::<Vec<_>>())
            })
            .unwrap_or_default()
    };
    let still_candidates = component_candidates("still");
    let motion_candidates = component_candidates("motion");
    let component_set = still_candidates
        .iter()
        .chain(motion_candidates.iter())
        .copied()
        .collect::<HashSet<_>>();
    if primary_uri.is_empty()
        || candidates.is_empty()
        || candidates[0] != primary_uri
        || candidates.iter().any(|uri| uri.is_empty())
        || candidates.iter().copied().collect::<HashSet<_>>().len() != candidates.len()
        || (!component_set.is_empty()
            && (role != "live_photo"
                || component_set.len() != still_candidates.len() + motion_candidates.len()
                || component_set != candidates.iter().copied().collect::<HashSet<_>>()))
    {
        return None;
    }
    let display_ordinal = explicit_page(package, record, role, producer_ordinal)?;
    Some(MediaRecord {
        slot_key,
        observation_ref,
        primary_uri,
        candidates,
        still_candidates,
        motion_candidates,
        subject_kind,
        subject_external_id,
        role,
        purpose,
        producer_ordinal,
        display_ordinal,
    })
}

fn explicit_page(
    package: &ProducerCapturePackage,
    record: &Value,
    role: &str,
    ordinal: i32,
) -> Option<Option<i32>> {
    let Some(page) = record.pointer("/slot/displayOrdinal") else {
        return Some(None);
    };
    let page = page
        .as_i64()
        .and_then(|p| i32::try_from(p).ok())
        .filter(|p| *p > 0)?;
    let inventory = package.coverage().pointer("/target/imageInventory")?;
    let total = inventory["expectedPages"].as_u64()?;
    if !matches!(role, "image" | "live_photo")
        || page != ordinal
        || record
            .pointer("/slot/displayOrderBasis")
            .and_then(Value::as_str)
            != Some("platform_explicit")
        || inventory["state"] != "complete"
        || inventory["source"] != "platform_image_list"
        || page as u64 > total
    {
        return None;
    }
    Some(Some(page))
}

fn target_content_id(package: &ProducerCapturePackage) -> Option<&str> {
    package
        .coverage()
        .pointer("/target/contentExternalId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn target_author_id(package: &ProducerCapturePackage) -> Option<&str> {
    package
        .coverage()
        .pointer("/target/authorExternalId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn canonical_slot_key(
    platform: &str,
    subject_kind: &str,
    subject_external_id: &str,
    role: &str,
    ordinal: i32,
) -> String {
    let encoded = encode_uri_component(subject_external_id);
    if matches!(subject_kind, "author" | "comment") {
        format!("{platform}:{subject_kind}:{encoded}:{role}:{ordinal}")
    } else {
        format!("{platform}:{encoded}:{role}:{ordinal}")
    }
}

fn encode_uri_component(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
