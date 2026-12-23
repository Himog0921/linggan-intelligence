//! Read-only media enrichment for the work-level material projection.

use crate::research_dossier::ResearchDossier;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Postgres, Row, Transaction, postgres::PgRow};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

// A standard XHS detail Attempt may carry the work media, one author avatar and up to 30
// comment-image slots. Keep the response bounded while returning that whole normal envelope.
const DETAIL_MEDIA_SLOT_LIMIT: usize = 64;
const DETAIL_DERIVATIVE_LIMIT: usize = 256;

pub(crate) struct MediaReadProjection {
    pub slots: Vec<Value>,
    pub derivatives: Vec<Value>,
    pub preview_url: Option<String>,
    pub preview_purpose: Option<String>,
    pub bytes_state: &'static str,
    pub ocr_state: &'static str,
    pub asr_state: &'static str,
    pub restriction_state: &'static str,
    pub limitations: Vec<&'static str>,
    pub slot_receipt: Value,
    pub derivative_receipt: Value,
    pub resource: Value,
}

struct SlotReadProjection {
    slots: Vec<Value>,
    bytes_state: &'static str,
    restriction_state: &'static str,
    limitations: Vec<&'static str>,
    receipt: Value,
}

#[derive(Default)]
struct SlotAccumulator {
    slots: Vec<Value>,
    acquired: usize,
    failed: usize,
    restricted: bool,
    cleaned: bool,
    limitations: Vec<&'static str>,
}

pub(crate) async fn read_batch(
    tx: &mut Transaction<'_, Postgres>,
    refs: &[Uuid],
    as_of: &str,
) -> Result<HashMap<Uuid, MediaReadProjection>, sqlx::Error> {
    read_media_batch(tx, refs, as_of, None, false).await
}

/// Reuse already-loaded dossiers for full media list projection without a second corpus read.
pub(crate) async fn read_batch_with_dossiers(
    tx: &mut Transaction<'_, Postgres>,
    refs: &[Uuid],
    as_of: &str,
    dossiers: &BTreeMap<Uuid, ResearchDossier>,
) -> Result<HashMap<Uuid, MediaReadProjection>, sqlx::Error> {
    read_media_batch(tx, refs, as_of, Some(dossiers), false).await
}

/// Keep the canonical preview and disposition checks without materializing reader payloads.
pub(crate) async fn read_overview_batch(
    tx: &mut Transaction<'_, Postgres>,
    refs: &[Uuid],
    as_of: &str,
    dossiers: &BTreeMap<Uuid, ResearchDossier>,
) -> Result<HashMap<Uuid, MediaReadProjection>, sqlx::Error> {
    read_media_batch(tx, refs, as_of, Some(dossiers), true).await
}

async fn read_media_batch(
    tx: &mut Transaction<'_, Postgres>,
    refs: &[Uuid],
    as_of: &str,
    preloaded_dossiers: Option<&BTreeMap<Uuid, ResearchDossier>>,
    overview: bool,
) -> Result<HashMap<Uuid, MediaReadProjection>, sqlx::Error> {
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let mut slots = read_slots_batch(tx, refs, as_of).await?;
    let mut derivatives = read_derivatives_batch(tx, refs, as_of).await?;
    let owned_dossiers;
    let dossiers = match preloaded_dossiers {
        Some(dossiers) => dossiers,
        None => {
            owned_dossiers = crate::research_dossier::read_corpus_in(tx, refs, as_of).await?;
            &owned_dossiers
        }
    };
    Ok(refs
        .iter()
        .map(|content_ref| {
            let slots = slots
                .remove(content_ref)
                .expect("requested slot projection exists");
            let mut derivatives = derivatives
                .remove(content_ref)
                .unwrap_or_else(|| project_derivative_rows(Vec::new()));
            let materials = dossiers
                .get(content_ref)
                .map(|d| d.materials.as_slice())
                .unwrap_or_default();
            let ocr = canonical_ocr_projection(materials);
            let audio = canonical_reading_projection(materials, &["audio"]);
            // Historical jobs are retained, but cannot determine current transcript status.
            derivatives.2 = audio.state;
            let mut projection = project_media_for_read(slots, derivatives, ocr, overview);
            if !overview {
                projection.resource["transcript"]["resources"] = Value::Array(audio.resources);
            }
            (*content_ref, projection)
        })
        .collect())
}

fn project_media_for_read(
    slots: SlotReadProjection,
    (mut derivatives, derivative_receipt, asr_state, derivative_restricted): (
        Vec<Value>,
        Value,
        &'static str,
        bool,
    ),
    ocr: OcrReadProjection,
    overview: bool,
) -> MediaReadProjection {
    let ocr_state = ocr.state;
    let (mut resource, preview_url, preview_purpose) = if overview {
        build_media_overview(&slots.slots, &derivatives)
    } else {
        build_media_resource(&slots.slots, &derivatives, ocr_state, asr_state)
    };
    if !overview {
        resource["ocr"]["resources"] = Value::Array(ocr.resources);
    }
    // The input hash qualifies cover choice only. The public inspector's
    // derivatives also feed frozen source manifests and retain their original shape.
    for derivative in &mut derivatives {
        if let Some(location) = derivative
            .get_mut("sourceLocation")
            .and_then(Value::as_object_mut)
        {
            location.remove("inputBlobSha256");
        }
    }
    MediaReadProjection {
        slots: slots.slots,
        derivatives,
        preview_url,
        preview_purpose,
        bytes_state: slots.bytes_state,
        ocr_state,
        asr_state,
        restriction_state: if derivative_restricted {
            "WITHDRAWN_OR_RESTRICTED"
        } else {
            slots.restriction_state
        },
        limitations: slots.limitations,
        slot_receipt: slots.receipt,
        derivative_receipt,
        resource,
    }
}

fn cover_resource(cover: &CoverSelection) -> Value {
    serde_json::json!({
        "state":cover.state,"relationship":"content.cover",
        "sourceRelationship":cover.source_relationship,"selectedBy":cover.selected_by,
        "fallbackUsed":cover.selected_by != "explicit_cover" && cover.selected_by != "none",
        "localAssetUrl":cover.url,"thumbnailUrl":cover.thumbnail_url,"intrinsicDimensions":cover.dimensions
    })
}

fn build_media_overview(
    slots: &[Value],
    derivatives: &[Value],
) -> (Value, Option<String>, Option<String>) {
    let (_, covers, images, videos, _) = partition_resource_slots(slots);
    let cover = select_cover(&covers, &images, &videos, derivatives);
    let resource = serde_json::json!({
        "contractVersion":"linggan.media-overview.v1",
        "state":if slots.is_empty() && derivatives.is_empty(){"NOT_OBSERVED"}else{"OBSERVED"},
        "detailState":"NOT_LOADED","cover":cover_resource(&cover)
    });
    (resource, cover.url, cover.purpose)
}

fn build_media_resource(
    slots: &[Value],
    derivatives: &[Value],
    ocr_state: &'static str,
    asr_state: &'static str,
) -> (Value, Option<String>, Option<String>) {
    let (avatars, covers, images, videos, comment_images) = partition_resource_slots(slots);
    let avatar = select_avatar(&avatars);
    let cover = select_cover(&covers, &images, &videos, derivatives);
    let transcript_resources = transcript_resources(derivatives);
    let resource = serde_json::json!({
        "contractVersion":"linggan.media-resource.v1",
        "state":if slots.is_empty() && derivatives.is_empty(){"NOT_OBSERVED"}else{"OBSERVED"},
        "avatar":avatar,
        "cover":cover_resource(&cover),
        "coverCandidates":covers,
        "images":images,
        "video":{
            "state":if videos.is_empty(){"NOT_OBSERVED"}else{"OBSERVED"},
            "relationship":"content.video",
            "items":videos
        },
        "ocr":{"state":ocr_state,"relationship":"content.ocr","resources":[]},
        "transcript":{"state":asr_state,"relationship":"content.transcript","resources":transcript_resources},
        "commentImages":{
            "state":if comment_images.is_empty(){"NOT_OBSERVED"}else{"OBSERVED"},
            "relationship":"comment.image",
            "items":comment_images
        }
    });
    (resource, cover.url, cover.purpose)
}

struct CoverSelection {
    url: Option<String>,
    thumbnail_url: Option<String>,
    selected_by: &'static str,
    purpose: Option<String>,
    source_relationship: &'static str,
    state: &'static str,
    dimensions: Value,
}

fn resource_slot(slot: &Value) -> Value {
    let mut value = slot.clone();
    let purpose = slot
        .get("purpose")
        .and_then(Value::as_str)
        .unwrap_or("body_image");
    let relationship = slot
        .get("relationshipKind")
        .and_then(Value::as_str)
        .unwrap_or(match purpose {
            "author_avatar" => "author.avatar",
            "comment_image" => "comment.image",
            "cover" => "content.cover",
            "video" | "live_photo" => "content.video",
            _ => "content.image",
        });
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "relationship".to_owned(),
            Value::String(relationship.to_owned()),
        );
        object.insert(
            "relationshipOrdinal".to_owned(),
            slot.get("relationshipOrdinal")
                .filter(|value| !value.is_null())
                .cloned()
                .or_else(|| slot.get("producerOrdinal").cloned())
                .unwrap_or(Value::Null),
        );
        object.insert(
            "intrinsicDimensions".to_owned(),
            slot.pointer("/blob/intrinsicDimensions")
                .cloned()
                .unwrap_or_else(
                    || serde_json::json!({"state":"UNKNOWN","width":null,"height":null}),
                ),
        );
    }
    value
}

fn partition_resource_slots(
    slots: &[Value],
) -> (Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>) {
    let select = |purposes: &[&str]| {
        slots
            .iter()
            .filter(|slot| {
                slot.get("purpose")
                    .and_then(Value::as_str)
                    .is_some_and(|purpose| purposes.contains(&purpose))
            })
            .map(resource_slot)
            .collect::<Vec<_>>()
    };
    (
        select(&["author_avatar"]),
        select(&["cover"]),
        select(&["body_image"]),
        select(&["video", "live_photo"]),
        select(&["comment_image"]),
    )
}

fn select_avatar(avatars: &[Value]) -> Value {
    let selected = avatars
        .iter()
        .find(|avatar| local_handle(avatar).is_some())
        .or_else(|| avatars.first());
    let Some(selected) = selected else {
        return serde_json::json!({
            "state":"NOT_OBSERVED","relationship":"author.avatar","localAssetUrl":null
        });
    };
    let mut avatar = selected.clone();
    if let Some(object) = avatar.as_object_mut() {
        object.insert(
            "state".to_owned(),
            Value::String(
                selected
                    .get("bytesState")
                    .and_then(Value::as_str)
                    .unwrap_or("OBSERVED")
                    .to_owned(),
            ),
        );
        object.insert(
            "relationship".to_owned(),
            Value::String("author.avatar".to_owned()),
        );
    }
    avatar
}

fn local_handle(value: &Value) -> Option<String> {
    (value.pointer("/blob/deliveryState").and_then(Value::as_str) == Some("INLINE_SAFE"))
        .then(|| {
            value
                .get("localAssetUrl")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .flatten()
}

fn select_cover(
    covers: &[Value],
    images: &[Value],
    videos: &[Value],
    derivatives: &[Value],
) -> CoverSelection {
    let explicit_cover = covers
        .iter()
        .find_map(|slot| local_handle(slot).map(|url| (slot, url)));
    let first_image = images
        .iter()
        .find_map(|slot| local_handle(slot).map(|url| (slot, url)));
    let video_slot_keys = videos
        .iter()
        .filter_map(|slot| slot.get("slotKey").and_then(Value::as_str))
        .collect::<std::collections::HashSet<_>>();
    let video_poster = derivatives.iter().find_map(|derivative| {
        let slot_key = derivative.get("slotKey").and_then(Value::as_str)?;
        (derivative.get("kind").and_then(Value::as_str) == Some("thumbnail")
            && video_slot_keys.contains(slot_key))
        .then(|| {
            derivative
                .pointer("/sourceLocation/localAssetUrl")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .flatten()
    });
    let (url, slot, selected_by, purpose, source_relationship) =
        if let Some((slot, url)) = explicit_cover {
            (
                Some(url),
                Some(slot),
                "explicit_cover",
                Some("cover".to_owned()),
                "content.cover",
            )
        } else if let Some((slot, url)) = first_image {
            (
                Some(url),
                Some(slot),
                "first_body_image",
                Some("body_image".to_owned()),
                "content.image",
            )
        } else if let Some(url) = video_poster {
            (
                Some(url),
                None,
                "video_poster",
                Some("video".to_owned()),
                "content.video",
            )
        } else {
            (None, None, "none", None, "content.cover")
        };
    let dimensions = slot
        .and_then(|slot| slot.get("intrinsicDimensions"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({"state":"UNKNOWN","width":null,"height":null}));
    let thumbnail_url = slot.and_then(|slot| {
        let slot_key = slot["slotKey"].as_str()?;
        let sha256 = slot.pointer("/blob/sha256")?.as_str()?;
        derivatives.iter().find_map(|derivative| {
            if derivative["kind"] != "thumbnail"
                || derivative["state"] != "ACQUIRED"
                || derivative["slotKey"].as_str() != Some(slot_key)
                || derivative
                    .pointer("/sourceLocation/inputBlobSha256")
                    .and_then(Value::as_str)
                    != Some(sha256)
            {
                return None;
            }
            derivative
                .pointer("/sourceLocation/localAssetUrl")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
    });
    let state = if url.is_some() {
        "AVAILABLE"
    } else if covers.is_empty() && images.is_empty() && videos.is_empty() {
        "NOT_OBSERVED"
    } else {
        "OBSERVED"
    };
    CoverSelection {
        url,
        thumbnail_url,
        selected_by,
        purpose,
        source_relationship,
        state,
        dimensions,
    }
}

fn transcript_resources(derivatives: &[Value]) -> Vec<Value> {
    derivatives
        .iter()
        .filter(|item| item.get("kind").and_then(Value::as_str) == Some("asr_text"))
        .cloned()
        .collect()
}

struct OcrReadProjection {
    state: &'static str,
    resources: Vec<Value>,
}

/// OCR status follows the exact same current/source/empty/page owner as dossier reading.
/// Only references and status leave this adapter; OCR text is never copied into media resources.
fn canonical_ocr_projection(materials: &[Value]) -> OcrReadProjection {
    canonical_reading_projection(materials, &["image"])
}

fn canonical_reading_projection(materials: &[Value], kinds: &[&str]) -> OcrReadProjection {
    let resources: Vec<Value> = materials.iter().filter(|unit| unit["kind"].as_str().is_some_and(|kind| kinds.contains(&kind))).map(|unit| {
        let blocks = unit["blocks"].as_array().map(Vec::as_slice).unwrap_or_default();
        let has_gaps = blocks.iter().any(|block| block["kind"] == "gap");
        let current = unit["currentRevisionRef"].is_string();
        let state = if unit["sourceState"] == "restricted" { "WITHDRAWN_OR_RESTRICTED" }
        else if current && (unit["sourceState"] == "known_empty" || (blocks.is_empty() && unit["reading"]["generatedBy"] == "human_edit" && unit["reading"]["verification"] == "verified")) { "KNOWN_EMPTY" }
        else if current && has_gaps { "PARTIAL" }
        else if current && blocks.iter().any(crate::research_dossier::content::has_source_text) { "ACQUIRED" }
        else { match (unit["processing"]["state"].as_str(), unit["processing"]["reason"].as_str()) {
            (Some("running"), _) => "PROCESSING",
            (Some("pending"), Some("provider_not_enabled")) => "NOT_ENABLED",
            (Some("pending"), _) => "QUEUED",
            (Some("failed"), _) => "FAILED",
            (Some("completed" | "cancelled" | "invalidated"), _) => "UNKNOWN",
            _ => "NOT_OBSERVED",
        }};
        serde_json::json!({"unitRef":unit["ref"],"slotKey":unit["slotKey"],"kind":unit["kind"],"state":state,"sourceState":unit["sourceState"],"sourceVersion":unit["sourceVersion"],"readingRef":unit["currentRevisionRef"],"hasGaps":has_gaps})
    }).collect();
    let states: Vec<_> = resources
        .iter()
        .filter_map(|unit| unit["state"].as_str())
        .collect();
    let same = |state| !states.is_empty() && states.iter().all(|value| *value == state);
    let state = if states.is_empty() || same("NOT_OBSERVED") {
        "NOT_OBSERVED"
    } else if same("KNOWN_EMPTY") {
        "KNOWN_EMPTY"
    } else if states
        .iter()
        .all(|state| matches!(*state, "ACQUIRED" | "KNOWN_EMPTY"))
    {
        "ACQUIRED"
    } else if states
        .iter()
        .any(|state| matches!(*state, "ACQUIRED" | "KNOWN_EMPTY" | "PARTIAL"))
    {
        "PARTIAL"
    } else if states.contains(&"PROCESSING") {
        "PROCESSING"
    } else if states.contains(&"QUEUED") {
        "QUEUED"
    } else if states.contains(&"WITHDRAWN_OR_RESTRICTED") {
        "WITHDRAWN_OR_RESTRICTED"
    } else if states.contains(&"FAILED") {
        "FAILED"
    } else if states.contains(&"NOT_ENABLED") {
        "NOT_ENABLED"
    } else {
        "UNKNOWN"
    };
    OcrReadProjection { state, resources }
}

async fn read_slots_batch(
    tx: &mut Transaction<'_, Postgres>,
    content_refs: &[Uuid],
    as_of: &str,
) -> Result<HashMap<Uuid, SlotReadProjection>, sqlx::Error> {
    // Select download/replica heads once for the batch. Per-slot lateral scans
    // repeatedly traversed every scoped historical replica as the corpus grew.
    let rows = sqlx::query(
        "WITH current_origin AS MATERIALIZED ( \
           SELECT DISTINCT ON (origin.content_public_ref,origin.slot_key) origin.* FROM linggan_material_media_origin origin \
           JOIN linggan_runtime_capture_package origin_package USING(package_ref) \
           WHERE origin.content_public_ref=ANY($1) AND origin_package.accepted_at <= $2::timestamptz \
           ORDER BY origin.content_public_ref,origin.slot_key,origin.source_generation DESC \
         ), scoped_download AS MATERIALIZED ( \
           SELECT attempt.* FROM linggan_media_download_attempt attempt \
           WHERE attempt.media_observation_ref IN (SELECT observation_ref FROM current_origin) \
         ), historical_materialization AS MATERIALIZED ( \
           SELECT historical_origin.slot_key,materialization.*,attempt.started_at, \
                  attempt.media_observation_ref AS materialization_observation_ref,historical_package.accepted_at \
           FROM linggan_material_media_origin historical_origin \
           JOIN linggan_runtime_capture_package historical_package USING(package_ref) \
           JOIN linggan_media_download_attempt attempt ON attempt.media_observation_ref=historical_origin.observation_ref \
           JOIN linggan_media_materialization materialization USING(download_attempt_ref) \
           JOIN linggan_media_blob retained_blob ON retained_blob.sha256=materialization.blob_sha256 \
           WHERE historical_origin.slot_key IN (SELECT slot_key FROM current_origin) \
             AND (historical_origin.purpose<>'live_photo' OR retained_blob.mime_type LIKE 'image/%') \
         ), current_disposition AS MATERIALIZED ( \
           SELECT * FROM linggan_current_material_media_disposition \
         ), current_download AS ( \
           SELECT DISTINCT ON(media_observation_ref) * FROM scoped_download \
           WHERE started_at <= $2::timestamptz ORDER BY media_observation_ref,started_at DESC \
         ), available_replica AS ( \
           SELECT DISTINCT ON(materialization.slot_key) materialization.* \
           FROM historical_materialization materialization \
           JOIN linggan_media_blob candidate_blob ON candidate_blob.sha256=materialization.blob_sha256 \
           WHERE materialization.accepted_at <= $2::timestamptz \
             AND materialization.started_at <= $2::timestamptz AND materialization.verified_at <= $2::timestamptz \
             AND NOT EXISTS (SELECT 1 FROM current_disposition event \
               WHERE event.slot_key=materialization.slot_key \
                 OR event.materialization_ref=materialization.materialization_ref OR event.blob_sha256=candidate_blob.sha256) \
           ORDER BY materialization.slot_key,materialization.verified_at DESC \
         ), excluded_replica AS ( \
           SELECT materialization.slot_key,max(materialization.verified_at) AS verified_at \
           FROM historical_materialization materialization \
           WHERE materialization.verified_at <= $2::timestamptz \
             AND EXISTS (SELECT 1 FROM current_disposition event \
               WHERE event.slot_key=materialization.slot_key \
                 OR event.materialization_ref=materialization.materialization_ref OR event.blob_sha256=materialization.blob_sha256) \
           GROUP BY materialization.slot_key \
         ), slot_rows AS (SELECT origin.content_public_ref,origin.observation_ref,origin.slot_key,origin.purpose,origin.producer_ordinal,origin.display_ordinal, \
             origin.display_order_state,origin.display_order_basis,origin.source_generation,origin.candidate_set_state, \
             origin.composite_state,origin.live_photo_still_state,origin.live_photo_motion_state,observation.observed_at, \
             (SELECT count(*) FROM linggan_material_media_candidate candidate WHERE candidate.observation_ref=origin.observation_ref) AS candidate_count, \
             replica.materialization_ref,replica.verified_at,replica.materialization_observation_ref, \
             blob.sha256,blob.mime_type,blob.byte_size,blob.pixel_width,blob.pixel_height,blob.duration_ms,relation.subject_kind,relation.subject_external_id,relation.relationship_kind,relation.relationship_ordinal,current_download.download_attempt_ref,current_download.terminal_reason, \
             disposition.restricted AS disposition_restricted,disposition.cleaned AS disposition_cleaned,disposition.slot_restricted, \
             (excluded.verified_at IS NOT NULL AND (replica.verified_at IS NULL OR excluded.verified_at > replica.verified_at)) AS newer_disposed,count(*) OVER(PARTITION BY origin.content_public_ref) AS total_count, \
             row_number() OVER(PARTITION BY origin.content_public_ref ORDER BY origin.producer_ordinal,origin.slot_key) AS row_ordinal \
         FROM current_origin origin JOIN linggan_media_observation observation USING (observation_ref) \
         LEFT JOIN current_download ON current_download.media_observation_ref=origin.observation_ref \
         LEFT JOIN available_replica replica ON replica.slot_key=origin.slot_key \
         LEFT JOIN linggan_media_blob blob ON blob.sha256=replica.blob_sha256 \
         LEFT JOIN linggan_media_resource_relation relation ON relation.slot_key=origin.slot_key \
         LEFT JOIN LATERAL (SELECT bool_or(event.state='WITHDRAWN_OR_RESTRICTED') AS restricted, \
                 bool_or(event.slot_key=origin.slot_key AND event.state='WITHDRAWN_OR_RESTRICTED') AS slot_restricted, \
                 bool_or(event.state='BYTES_CLEANED') AS cleaned \
             FROM current_disposition event \
             WHERE (event.slot_key=origin.slot_key \
               OR event.materialization_ref IN (SELECT scoped_materialization.materialization_ref FROM historical_materialization scoped_materialization WHERE scoped_materialization.slot_key=origin.slot_key) \
               OR event.blob_sha256 IN (SELECT scoped_materialization.blob_sha256 FROM historical_materialization scoped_materialization WHERE scoped_materialization.slot_key=origin.slot_key)) \
         ) disposition ON true \
         LEFT JOIN excluded_replica excluded ON excluded.slot_key=origin.slot_key \
          ) SELECT * FROM slot_rows WHERE row_ordinal <= $3 ORDER BY content_public_ref,row_ordinal",
    )
    .bind(content_refs)
    .bind(as_of)
    .bind(i64::try_from(DETAIL_MEDIA_SLOT_LIMIT + 1).expect("detail slot limit is bounded"))
    .fetch_all(&mut **tx)
    .await?;
    let mut acquired_components = std::collections::HashSet::new();
    for row in sqlx::query(
        "SELECT work.observation_ref,work.component_kind \
             FROM linggan_media_acquisition_work work \
             JOIN linggan_material_media_origin origin USING(observation_ref) \
             WHERE origin.content_public_ref=ANY($1) AND work.state='completed'",
    )
    .bind(content_refs)
    .fetch_all(&mut **tx)
    .await?
    {
        acquired_components.insert((
            row.get::<Uuid, _>("observation_ref"),
            row.get::<String, _>("component_kind"),
        ));
    }
    let mut grouped: HashMap<Uuid, Vec<PgRow>> = HashMap::new();
    for row in rows {
        grouped
            .entry(row.get("content_public_ref"))
            .or_default()
            .push(row);
    }
    Ok(content_refs
        .iter()
        .map(|content_ref| {
            (
                *content_ref,
                project_slots(
                    grouped.remove(content_ref).unwrap_or_default(),
                    &acquired_components,
                ),
            )
        })
        .collect())
}

fn project_slots(
    mut rows: Vec<PgRow>,
    acquired_components: &std::collections::HashSet<(Uuid, String)>,
) -> SlotReadProjection {
    let total = rows.first().map_or(0_i64, |row| row.get("total_count"));
    let truncated = rows.len() > DETAIL_MEDIA_SLOT_LIMIT;
    if truncated {
        rows.truncate(DETAIL_MEDIA_SLOT_LIMIT);
    }
    let next_cursor = truncated
        .then(|| {
            rows.last()
                .map(|row| format!("slot:{}", row.get::<String, _>("slot_key")))
        })
        .flatten();
    let mut projection = SlotAccumulator {
        slots: Vec::with_capacity(rows.len()),
        ..SlotAccumulator::default()
    };
    for row in &rows {
        projection.push(row, &acquired_components);
    }
    let mut projection = projection.finish(rows.len());
    projection.receipt = serde_json::json!({
        "total":total,"returned":rows.len(),"truncated":truncated,"nextCursor":next_cursor,
        "limit":DETAIL_MEDIA_SLOT_LIMIT
    });
    projection
}

impl SlotAccumulator {
    fn push(
        &mut self,
        row: &sqlx::postgres::PgRow,
        acquired_components: &std::collections::HashSet<(Uuid, String)>,
    ) {
        let disposition_restricted = row
            .get::<Option<bool>, _>("disposition_restricted")
            .unwrap_or(false);
        let disposition_cleaned = row
            .get::<Option<bool>, _>("disposition_cleaned")
            .unwrap_or(false);
        let newer_disposed = row
            .get::<Option<bool>, _>("newer_disposed")
            .unwrap_or(false);
        let slot_restricted = row
            .get::<Option<bool>, _>("slot_restricted")
            .unwrap_or(false);
        let materialization_ref = row.get::<Option<Uuid>, _>("materialization_ref");
        let blob_sha256 = row.get::<Option<String>, _>("sha256");
        let mut local_asset_url =
            materialization_ref
                .zip(blob_sha256.as_deref())
                .map(|(materialization_ref, sha256)| {
                    format!("/api/local/media/{materialization_ref}/{sha256}")
                });
        let bytes_state = match (
            materialization_ref.is_some(),
            disposition_restricted,
            disposition_cleaned,
        ) {
            (true, _, _) => {
                self.acquired += 1;
                "ACQUIRED"
            }
            (false, true, _) => {
                self.restricted = true;
                local_asset_url = None;
                "WITHDRAWN_OR_RESTRICTED"
            }
            (false, false, true) => {
                self.cleaned = true;
                local_asset_url = None;
                "BYTES_CLEANED"
            }
            _ if row.get::<Option<String>, _>("terminal_reason").is_some() => {
                self.failed += 1;
                "FAILED"
            }
            _ => "NOT_OBSERVED",
        };
        if slot_restricted && !self.limitations.contains(&"SLOT_WITHDRAWN_OR_RESTRICTED") {
            self.limitations.push("SLOT_WITHDRAWN_OR_RESTRICTED");
        } else if newer_disposed && !self.limitations.contains(&"NEWER_MATERIALIZATION_DISPOSED") {
            self.limitations.push("NEWER_MATERIALIZATION_DISPOSED");
        }
        let candidate_count: i64 = row.get("candidate_count");
        if candidate_count > 1
            && !self
                .limitations
                .contains(&"ACTUAL_CANDIDATE_NOT_REPORTED_BY_PRODUCER")
        {
            self.limitations
                .push("ACTUAL_CANDIDATE_NOT_REPORTED_BY_PRODUCER");
        }
        let purpose: String = row.get("purpose");
        let components = if purpose == "live_photo" {
            let observation_ref = row.get::<Uuid, _>("observation_ref");
            let still_state = if materialization_ref.is_some()
                || acquired_components.contains(&(observation_ref, "still".to_owned()))
            {
                "ACQUIRED".to_owned()
            } else {
                row.get::<Option<String>, _>("live_photo_still_state")
                    .unwrap_or_else(|| "UNKNOWN".to_owned())
            };
            let motion_state = "NOT_APPLICABLE";
            let bundle_state = if still_state == "ACQUIRED" {
                "COMPLETE"
            } else {
                "PARTIAL"
            };
            serde_json::json!({"bundleState":bundle_state,"stillState":still_state,"motionState":motion_state})
        } else {
            Value::Null
        };
        self.slots.push(serde_json::json!({
            "slotKey":row.get::<String,_>("slot_key"),"purpose":purpose,
            "producerOrdinal":row.get::<i32,_>("producer_ordinal"),"displayOrdinal":row.get::<Option<i32>,_>("display_ordinal"),
            "subjectKind":row.get::<Option<String>,_>("subject_kind"),"subjectExternalId":row.get::<Option<String>,_>("subject_external_id"),
            "relationshipKind":row.get::<Option<String>,_>("relationship_kind"),"relationshipOrdinal":row.get::<Option<i32>,_>("relationship_ordinal"),
            "displayOrderState":row.get::<String,_>("display_order_state"),"displayOrderBasis":row.get::<String,_>("display_order_basis"),
            "origin":{"observationRef":row.get::<Uuid,_>("observation_ref"),"sourceGeneration":row.get::<i32,_>("source_generation"),"observedAt":row.get::<String,_>("observed_at"),"candidateUriCount":candidate_count,"candidateSetState":row.get::<String,_>("candidate_set_state"),"actualDownloadCandidateState":"UNKNOWN"},
            "components":components,"bytesState":bytes_state,"replicaState":if local_asset_url.is_some(){"VERIFIED_AT_MATERIALIZATION"}else{"UNKNOWN"},
            "dispositionState":if materialization_ref.is_some(){"UNKNOWN"}else if disposition_restricted{"WITHDRAWN_OR_RESTRICTED"}else if disposition_cleaned{"BYTES_CLEANED"}else{"UNKNOWN"},"localAssetUrl":local_asset_url,
            "currentDownloadAttemptRef":row.get::<Option<Uuid>,_>("download_attempt_ref"),
            "replica":{"materializationRef":row.get::<Option<Uuid>,_>("materialization_ref"),"originObservationRef":row.get::<Option<Uuid>,_>("materialization_observation_ref"),"isCurrentOrigin":row.get::<Option<Uuid>,_>("materialization_observation_ref")==Some(row.get::<Uuid,_>("observation_ref"))},
            "replicaSelection":{"limitations":if slot_restricted{vec!["SLOT_WITHDRAWN_OR_RESTRICTED"]}else if newer_disposed{vec!["NEWER_MATERIALIZATION_DISPOSED"]}else{Vec::<&str>::new()},"excludedDispositionStates":{"restricted":disposition_restricted,"cleaned":disposition_cleaned}},
            "blob":media_blob_contract(
                row.get::<Option<String>,_>("sha256"),
                row.get::<Option<String>,_>("mime_type"),
                row.get::<Option<i64>,_>("byte_size"),
                row.get::<Option<i32>,_>("pixel_width"),
                row.get::<Option<i32>,_>("pixel_height"),
                row.get::<Option<i64>,_>("duration_ms")
            )
        }));
    }

    fn finish(self, slot_count: usize) -> SlotReadProjection {
        SlotReadProjection {
            bytes_state: aggregate_bytes_state(
                self.restricted,
                self.cleaned,
                self.acquired,
                self.failed,
                slot_count,
            ),
            restriction_state: if self.restricted {
                "WITHDRAWN_OR_RESTRICTED"
            } else if self.cleaned {
                "BYTES_CLEANED"
            } else {
                "UNKNOWN"
            },
            slots: self.slots,
            limitations: self.limitations,
            receipt: Value::Null,
        }
    }
}

fn media_blob_contract(
    sha256: Option<String>,
    declared_mime_type: Option<String>,
    byte_size: Option<i64>,
    pixel_width: Option<i32>,
    pixel_height: Option<i32>,
    duration_ms: Option<i64>,
) -> Value {
    let inline_safe = declared_mime_type
        .as_deref()
        .and_then(crate::material_storage_key::safe_inline_mime)
        .is_some();
    serde_json::json!({
        "sha256":sha256,"declaredMimeType":declared_mime_type,"detectedMimeType":Value::Null,
        "deliveryMimeType":if inline_safe { declared_mime_type } else { Some("application/octet-stream".to_owned()) },
        "deliveryState":if inline_safe { "INLINE_SAFE" } else { "UNSUPPORTED_MEDIA_TYPE" },
        "byteSize":byte_size,
        "intrinsicDimensions":{
            "state":if pixel_width.is_some() && pixel_height.is_some(){"KNOWN"}else{"UNKNOWN"},
            "width":pixel_width,
            "height":pixel_height
        },
        "durationMs":duration_ms
    })
}

/// One owner for detail and multi-work consumers. Each work keeps the detail reader's
/// 256 + 1 row boundary and disposition/retirement checks for the retained derivatives.
pub(crate) async fn read_derivatives_batch(
    tx: &mut Transaction<'_, Postgres>,
    content_refs: &[Uuid],
    as_of: &str,
) -> Result<HashMap<Uuid, (Vec<Value>, Value, &'static str, bool)>, sqlx::Error> {
    let rows = read_derivative_rows(
        tx,
        content_refs,
        as_of,
        0,
        (DETAIL_DERIVATIVE_LIMIT + 1) as i64,
    )
    .await?;
    let mut grouped: HashMap<Uuid, Vec<PgRow>> = HashMap::new();
    for row in rows {
        grouped
            .entry(row.get("content_public_ref"))
            .or_default()
            .push(row);
    }
    let mut result = HashMap::new();
    for (work, rows) in grouped {
        let projected = project_derivative_rows(rows);
        result.insert(work, projected);
    }
    Ok(result)
}

async fn read_derivative_rows(
    tx: &mut Transaction<'_, Postgres>,
    content_refs: &[Uuid],
    as_of: &str,
    after_ordinal: i64,
    page_size: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    if content_refs.is_empty() {
        return Ok(Vec::new());
    }
    let retirement_join =
        "LEFT JOIN linggan_media_ocr_retirement retired ON retired.retired_job_ref=job.job_ref";
    let derivative_rows = sqlx::query(AssertSqlSafe(format!(
        "WITH restricted_disposition AS MATERIALIZED ( \
             SELECT slot_key,blob_sha256,derivative_ref \
             FROM linggan_current_material_media_disposition \
             WHERE state='WITHDRAWN_OR_RESTRICTED' \
         ), restricted_slots AS (SELECT DISTINCT slot_key FROM restricted_disposition WHERE slot_key IS NOT NULL), \
         restricted_blobs AS (SELECT DISTINCT blob_sha256 FROM restricted_disposition WHERE blob_sha256 IS NOT NULL), \
         restricted_derivatives AS (SELECT DISTINCT derivative_ref FROM restricted_disposition WHERE derivative_ref IS NOT NULL), \
         requested_slots AS ( \
             SELECT origin.content_public_ref,origin.slot_key,bool_or(origin.purpose IN ('author_avatar','comment_image')) AS context_only \
             FROM linggan_material_media_origin origin \
             WHERE origin.content_public_ref=ANY($1::uuid[]) AND origin.created_at<=$2::timestamptz \
             AND EXISTS(SELECT 1 FROM linggan_runtime_capture_package package WHERE package.package_ref=origin.package_ref AND package.accepted_at<=$2::timestamptz) \
             GROUP BY origin.content_public_ref,origin.slot_key \
         ), derivative_rows AS ( \
         SELECT requested_slots.content_public_ref,requested_slots.context_only,job.job_ref,job.slot_key,job.processor_kind,job.processor_version,job.input_scope,job.blob_sha256 AS input_blob_sha256,slot.ordinal AS slot_ordinal,job.created_at::text AS job_created_at, \
             event.state,event.reason,derivative.derivative_ref,derivative.derivative_kind,derivative.storage_key,derivative.byte_size AS derivative_byte_size, \
             derived.display_text,derived.text_content AS research_text,derived.source_location AS derived_source_location,derived.language_state,derived.language_tag, \
             (restricted_slot.slot_key IS NOT NULL OR restricted_blob.blob_sha256 IS NOT NULL OR restricted_derivative.derivative_ref IS NOT NULL) AS disposition_restricted, \
             (retired.retired_job_ref IS NOT NULL) AS retired, \
             count(*) OVER(PARTITION BY requested_slots.content_public_ref) AS total_count, \
             row_number() OVER(PARTITION BY requested_slots.content_public_ref ORDER BY job.created_at,job.job_ref,derivative.derivative_ref) AS row_ordinal \
         FROM requested_slots JOIN linggan_media_processing_job job USING(slot_key) JOIN linggan_media_slot slot USING (slot_key) \
         LEFT JOIN LATERAL (SELECT state,reason FROM linggan_media_processing_job_event event WHERE event.job_ref=job.job_ref AND occurred_at <= $2::timestamptz ORDER BY occurred_at DESC LIMIT 1) event ON true \
         LEFT JOIN linggan_media_derivative derivative ON derivative.job_ref=job.job_ref AND derivative.created_at <= $2::timestamptz \
         LEFT JOIN linggan_material_derived_text derived ON derived.derivative_ref=derivative.derivative_ref AND job.processor_kind='asr' AND derived.created_at <= $2::timestamptz \
         LEFT JOIN restricted_slots restricted_slot ON restricted_slot.slot_key=job.slot_key \
         LEFT JOIN restricted_blobs restricted_blob ON restricted_blob.blob_sha256=job.blob_sha256 \
         LEFT JOIN restricted_derivatives restricted_derivative ON restricted_derivative.derivative_ref=derivative.derivative_ref \
         {retirement_join} \
         WHERE job.processor_kind IN ('image_ocr','thumbnail','audio_extract','asr') AND job.created_at <= $2::timestamptz \
         ) SELECT * FROM derivative_rows WHERE row_ordinal > $3 AND row_ordinal <= $3 + $4 \
         ORDER BY content_public_ref,row_ordinal"
    )))
    .bind(content_refs)
    .bind(as_of)
    .bind(after_ordinal)
    .bind(page_size)
    .fetch_all(&mut **tx)
    .await?;
    Ok(derivative_rows)
}

fn project_derivative_rows(
    mut derivative_rows: Vec<PgRow>,
) -> (Vec<Value>, Value, &'static str, bool) {
    let total = derivative_rows
        .first()
        .map_or(0_i64, |row| row.get("total_count"));
    let truncated = derivative_rows.len() > DETAIL_DERIVATIVE_LIMIT;
    if truncated {
        derivative_rows.truncate(DETAIL_DERIVATIVE_LIMIT);
    }
    let next_cursor = truncated
        .then(|| {
            derivative_rows
                .last()
                .map(|row| format!("job:{}", row.get::<Uuid, _>("job_ref")))
        })
        .flatten();
    let mut derivatives = Vec::with_capacity(derivative_rows.len());
    let mut asr_state = "UNKNOWN";
    let mut any_restricted = false;
    for row in &derivative_rows {
        let event_state: Option<String> = row.get("state");
        let reason: Option<String> = row.get("reason");
        let has_derivative = row.get::<Option<Uuid>, _>("derivative_ref").is_some();
        let restricted = row
            .get::<Option<bool>, _>("disposition_restricted")
            .unwrap_or(false);
        let retired: bool = row.get("retired");
        any_restricted |= restricted;
        let state = match (
            retired,
            restricted,
            event_state.as_deref(),
            reason.as_deref(),
            has_derivative,
        ) {
            (true, _, _, _, _) => "RETIRED",
            (false, true, _, _, _) => "WITHDRAWN_OR_RESTRICTED",
            (false, false, Some("pending"), Some("provider_not_enabled"), _) => "NOT_ENABLED",
            (false, false, Some("pending"), Some("queued_for_local_processor"), _) => "QUEUED",
            (false, false, Some("pending"), _, _) => "QUEUED",
            (false, false, Some("running"), _, _) => "PROCESSING",
            (false, false, Some("failed"), _, _) => "FAILED",
            (false, false, Some("succeeded"), _, true) => "ACQUIRED",
            (
                false,
                false,
                Some("succeeded"),
                Some("no_text_observed" | "no_speech_observed"),
                false,
            ) => "KNOWN_EMPTY",
            (false, false, Some("succeeded"), _, false) => "UNKNOWN",
            _ => "UNKNOWN",
        };
        let kind: String = row.get("processor_kind");
        if kind == "asr" {
            asr_state = state;
        }
        let derivative_ref = row.get::<Option<Uuid>, _>("derivative_ref");
        let storage_key = row.get::<Option<String>, _>("storage_key");
        let mut source_location = if restricted || retired {
            Value::Null
        } else if derivative_ref.is_some()
            && storage_key
                .as_deref()
                .is_some_and(|value| !value.is_empty())
        {
            serde_json::json!({
                "localAssetUrl":format!("/api/local/derivative/{}",derivative_ref.expect("checked"))
            })
        } else {
            Value::Null
        };
        if kind == "thumbnail"
            && row
                .get::<Option<i64>, _>("derivative_byte_size")
                .is_some_and(|bytes| {
                    (1..=crate::material_storage_key::maximum_local_asset_bytes()).contains(&bytes)
                })
            && let Some(location) = source_location.as_object_mut()
        {
            location.insert(
                "inputBlobSha256".to_owned(),
                serde_json::json!(row.get::<String, _>("input_blob_sha256")),
            );
        }
        derivatives.push(serde_json::json!({"jobRef":row.get::<Uuid,_>("job_ref"),"slotKey":row.get::<Option<String>,_>("slot_key"),"slotOrdinal":row.get::<Option<i32>,_>("slot_ordinal"),"jobCreatedAt":row.get::<String,_>("job_created_at"),"processorKind":row.get::<String,_>("processor_kind"),"contextOnly":row.get::<bool,_>("context_only"),"kind":row.get::<Option<String>,_>("derivative_kind"),"state":state,"displayText":if restricted || retired {None}else{row.get::<Option<String>,_>("display_text")},"languageState":row.get::<Option<String>,_>("language_state"),"languageTag":if restricted || retired {None}else{row.get::<Option<String>,_>("language_tag")},"dispositionState":if retired{"OCR_RETIRED"}else if restricted{"WITHDRAWN_OR_RESTRICTED"}else{"UNKNOWN"},"processorVersion":row.get::<String,_>("processor_version"),"sourceScope":row.get::<String,_>("input_scope"),"sourceLocation":source_location,"reason":reason,"ocrLayering":Value::Null}));
    }
    (
        derivatives,
        serde_json::json!({
            "total":total,"returned":derivative_rows.len(),"truncated":truncated,
            "nextCursor":next_cursor,"limit":DETAIL_DERIVATIVE_LIMIT
        }),
        asr_state,
        any_restricted,
    )
}

fn aggregate_bytes_state(
    restricted: bool,
    cleaned: bool,
    acquired: usize,
    failed: usize,
    slot_count: usize,
) -> &'static str {
    if restricted {
        "WITHDRAWN_OR_RESTRICTED"
    } else if cleaned && acquired == 0 {
        "BYTES_CLEANED"
    } else if acquired > 0 && (failed > 0 || acquired < slot_count) {
        "PARTIAL"
    } else if acquired > 0 {
        "ACQUIRED"
    } else if failed > 0 {
        "FAILED"
    } else if slot_count == 0 {
        "UNKNOWN"
    } else {
        "NOT_OBSERVED"
    }
}

#[cfg(test)]
mod overview_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn canonical_ocr_metadata_never_turns_a_job_or_gap_into_full_text() {
        let unit = |state: &str, blocks: Vec<Value>, processing: Value| json!({"ref":"unit","kind":"image","slotKey":"slot","sourceState":state,"sourceVersion":"source","currentRevisionRef":"reading","reading":{"generatedBy":"cloud_vision","verification":"unchecked"},"blocks":blocks,"processing":processing});
        let acquired = unit(
            "present",
            vec![json!({"kind":"paragraph","text":"source words"})],
            Value::Null,
        );
        let gap = unit(
            "present",
            vec![json!({"kind":"gap","text":"unreadable"})],
            Value::Null,
        );
        let empty = unit("known_empty", vec![], Value::Null);
        let no_reading = unit("present", vec![], json!({"state":"completed"}));
        assert_eq!(
            canonical_ocr_projection(std::slice::from_ref(&acquired)).state,
            "ACQUIRED"
        );
        assert_eq!(
            canonical_ocr_projection(std::slice::from_ref(&gap)).state,
            "PARTIAL"
        );
        assert_eq!(
            canonical_ocr_projection(std::slice::from_ref(&empty)).state,
            "KNOWN_EMPTY"
        );
        assert_eq!(
            canonical_ocr_projection(std::slice::from_ref(&no_reading)).state,
            "UNKNOWN"
        );
        assert_eq!(
            canonical_ocr_projection(&[acquired, empty, gap]).state,
            "PARTIAL"
        );
        let result = canonical_ocr_projection(&[no_reading]);
        assert!(
            !serde_json::to_string(&result.resources)
                .unwrap()
                .contains("source words")
        );
        assert!(result.resources[0].get("blocks").is_none());
    }

    #[test]
    fn overview_preserves_canonical_cover_selection_and_never_claims_empty_details() {
        let image = json!({"purpose":"body_image","slotKey":"image", "localAssetUrl":"/media/synthetic-image", "blob":{"deliveryState":"INLINE_SAFE"}});
        let cover = json!({"purpose":"cover","slotKey":"cover", "localAssetUrl":"/media/synthetic-cover", "blob":{"deliveryState":"INLINE_SAFE","intrinsicDimensions":{"state":"KNOWN","width":640,"height":480}}});
        let video = json!({"purpose":"video","slotKey":"video"});
        let poster = json!({"kind":"thumbnail","slotKey":"video","sourceLocation":{"localAssetUrl":"/media/synthetic-poster"}});
        let mut restricted = cover.clone();
        restricted["blob"]["deliveryState"] = json!("WITHDRAWN_OR_RESTRICTED");
        for (slots, derivatives) in [
            (vec![cover.clone(), image.clone()], vec![]),
            (vec![restricted.clone(), image.clone()], vec![]),
            (vec![restricted], vec![]),
            (vec![video], vec![poster]),
            (vec![], vec![]),
        ] {
            let (full, url, purpose) =
                build_media_resource(&slots, &derivatives, "UNKNOWN", "UNKNOWN");
            let (overview, overview_url, overview_purpose) =
                build_media_overview(&slots, &derivatives);
            assert_eq!(overview["cover"], full["cover"]);
            assert_eq!(overview["state"], full["state"]);
            assert_eq!(overview_url, url);
            assert_eq!(overview_purpose, purpose);
            assert_eq!(overview["detailState"], "NOT_LOADED");
            assert!(overview.get("images").is_none());
            assert!(overview.get("ocr").is_none());
        }
    }

    #[test]
    fn list_thumbnail_belongs_to_the_selected_cover_and_its_current_bytes() {
        let cover = json!({
            "purpose": "cover", "slotKey": "cover", "localAssetUrl": "/api/local/media/current",
            "blob": {"deliveryState": "INLINE_SAFE", "sha256": "current"}
        });
        let thumbnail = |slot, sha, state, url| {
            json!({
                "kind": "thumbnail", "slotKey": slot, "state": state,
                "sourceLocation": {"inputBlobSha256": sha, "localAssetUrl": url}
            })
        };
        let ineligible = [
            thumbnail("cover", "old", "ACQUIRED", "/api/local/derivative/old"),
            thumbnail(
                "image",
                "current",
                "ACQUIRED",
                "/api/local/derivative/wrong-slot",
            ),
            thumbnail(
                "cover",
                "current",
                "WITHDRAWN_OR_RESTRICTED",
                "/api/local/derivative/restricted",
            ),
        ];
        let (original, _, _) = build_media_overview(std::slice::from_ref(&cover), &ineligible);
        assert!(original["cover"]["thumbnailUrl"].is_null());
        let eligible = [
            ineligible.as_slice(),
            &[thumbnail(
                "cover",
                "current",
                "ACQUIRED",
                "/api/local/derivative/current",
            )],
        ]
        .concat();
        let mut expected_derivatives = eligible.clone();
        for derivative in &mut expected_derivatives {
            derivative["sourceLocation"]
                .as_object_mut()
                .unwrap()
                .remove("inputBlobSha256");
        }
        let projection = project_media_for_read(
            SlotReadProjection {
                slots: vec![cover],
                bytes_state: "AVAILABLE",
                restriction_state: "UNKNOWN",
                limitations: vec![],
                receipt: Value::Null,
            },
            (eligible, Value::Null, "UNKNOWN", false),
            canonical_ocr_projection(&[]),
            true,
        );
        assert_eq!(projection.derivatives, expected_derivatives);
        let with_thumbnail = projection.resource;
        assert_eq!(
            with_thumbnail["cover"]["thumbnailUrl"],
            "/api/local/derivative/current"
        );
        assert_eq!(
            with_thumbnail["cover"]["localAssetUrl"],
            "/api/local/media/current"
        );
    }
}
