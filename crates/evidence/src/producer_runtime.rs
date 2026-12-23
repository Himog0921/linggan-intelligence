//! Linggan-owned Browser Producer Runtime admission.
//!
//! Acknowledging a package records an immutable producer statement and receipt.  It is *not* an
//! Evidence/Observation/Claim promotion. Package-level acceptance, later record handling and
//! Coverage-based use remain deliberately separate.

use crate::local_discovery::{DiscoveryLibraryCard, DiscoveryLibraryProjection};
use crate::material_processing::processor_version_for_kind;
use linggan_contracts::{
    EvidenceQuery, EvidenceTimeView, ProducerAttempt, ProducerCapturePackage,
    ProducerRuntimeContractError, ProducerSubmission, ProducerTaskSpec, PublishedWindow,
};
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ProducerRuntimeError {
    #[error("producer runtime contract is invalid: {0}")]
    Contract(#[from] ProducerRuntimeContractError),
    #[error("a scheduled task may only be created by the server's lease path")]
    ScheduledTaskNotServerIssued,
    #[error("the scheduled task was not claimed by this producer installation")]
    ScheduledTaskNotClaimed,
    #[error("the prepared lane is waiting for its live lease claim")]
    ScheduledLaneAwaitingClaim,
    #[error("the producer task or attempt does not exist")]
    RoutingNotFound,
    #[error("the producer identity does not own the attempt")]
    AttemptIdentityMismatch,
    #[error("the runtime transaction did not commit")]
    Internal(#[source] sqlx::Error),
    #[error("the referenced media observation does not exist")]
    MediaObservationNotFound,
    #[error("media bytes conflict with an existing content-addressed blob")]
    MediaBlobConflict,
    #[error("typed material identity conflicts with an existing immutable fact")]
    MaterialIdentityConflict,
    #[error("no processor version is registered for processor kind: {0}")]
    ProcessorKindNotRegistered(String),
    /// 只有登记过「成因已在当前版本修复」的终局失败才允许按原因重排；其余失败重排只会再失败一次。
    #[error(
        "terminal failure {failure} of processor kind {processor_kind} is not registered as requeueable"
    )]
    TerminalFailureNotRequeueable {
        processor_kind: String,
        failure: String,
    },
    /// 库里已有本二进制不认识、或比它的当前版本更新的处理器版本：多半是旧二进制在跑重排。
    /// 此时把非当前版本当作「被取代」会关掉真正最新的待领作业，所以整次拒绝。
    #[error(
        "processor kind {processor_kind} has version {version} that is not known to be older than this binary's {target_version}"
    )]
    ProcessorVersionNotOlder {
        processor_kind: String,
        version: String,
        target_version: String,
    },
    // `download_attempt_ref` 在 `linggan_media_upload_session` 上可空，而「已物化」这个状态
    // 隐含它必须有值——这条隐含关系今天只有写入点（同文件的原子 UPDATE）在维护，数据库里
    // 没有 CHECK 把它钉住。读到空值不是「查询失败」，是这条会话行处于它不该处于的状态；
    // 给它一个名字，让它如实走到调用方，而不是在解码时 panic 掉一个正在处理请求的进程。
    #[error("a materialized media upload session has no download attempt reference")]
    MaterializedSessionWithoutDownloadAttempt,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum RuntimeTaskOutcome {
    Created { task_id: Uuid },
    Replay { task_id: Uuid },
    Conflict { task_id: Uuid },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum RuntimeAttemptOutcome {
    Started { attempt_id: Uuid, task_id: Uuid },
    Replay { attempt_id: Uuid, task_id: Uuid },
    Conflict { attempt_id: Uuid },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "delivery")]
pub enum RuntimeSubmissionOutcome {
    Acknowledged {
        submission_id: Uuid,
        receipt_ref: Uuid,
        package_ref: Uuid,
        package_kind: String,
        execution_effect: String,
        material_admission: String,
    },
    Replay {
        submission_id: Uuid,
        receipt_ref: Uuid,
        package_ref: Uuid,
        package_kind: String,
        execution_effect: String,
        material_admission: String,
    },
    Conflict {
        submission_id: Uuid,
    },
}

#[derive(Debug, Serialize)]
pub struct MediaBlobAdmission {
    pub blob_sha256: String,
    pub local_asset_path: String,
    pub download_attempt_ref: Uuid,
    pub materialization_ref: Uuid,
    pub processing_jobs: Vec<Uuid>,
}

/// Mutable delivery state for a media upload. It is deliberately separate from raw-media
/// admission: knowing a byte offset does not create Evidence or a media blob.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaUploadSession {
    pub session_ref: Uuid,
    pub media_observation_ref: Uuid,
    pub expected_sha256: String,
    pub mime_type: String,
    pub expected_byte_size: i64,
    pub temporary_storage_key: String,
    pub next_offset: i64,
    pub state: String,
}

#[derive(Debug)]
pub enum MediaUploadFinalizeClaim {
    Ready(MediaUploadSession),
    Materialized(MediaBlobAdmission),
    Incomplete,
    Busy,
}

pub async fn admit_media_blob(
    database: &Database,
    media_observation_ref: Uuid,
    sha256: &str,
    mime_type: &str,
    byte_size: i64,
    storage_key: &str,
) -> Result<MediaBlobAdmission, ProducerRuntimeError> {
    if !crate::material_storage_key::is_safe_storage_key(storage_key)
        || !crate::material_storage_key::is_safe_media_contract(mime_type, byte_size)
    {
        return Err(ProducerRuntimeError::MaterialIdentityConflict);
    }
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let image_work = if mime_type.starts_with("image/") {
        sqlx::query_scalar::<_, Uuid>("SELECT content_public_ref FROM linggan_material_media_origin WHERE observation_ref=$1 AND purpose IN ('body_image','live_photo','cover')")
            .bind(media_observation_ref).fetch_optional(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?
    } else {
        None
    };
    if let Some(work) = image_work {
        crate::material_reading::lock_work(&mut tx, work)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
    }
    crate::media_acquisition::require_retained_component_in(
        &mut tx,
        media_observation_ref,
        mime_type,
    )
    .await?;
    let source_uri = sqlx::query_scalar::<_, String>(
        "SELECT observed_external_uri FROM linggan_media_observation WHERE observation_ref = $1 FOR UPDATE",
    )
    .bind(media_observation_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?
    .ok_or(ProducerRuntimeError::MediaObservationNotFound)?;
    let download_attempt_ref = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_media_download_attempt (download_attempt_ref,media_observation_ref,ended_at,terminal_reason,attempted_uri) VALUES ($1,$2,scope_001_now(),'acquired',$3)")
        .bind(download_attempt_ref).bind(media_observation_ref).bind(source_uri)
        .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    let existing = sqlx::query(
        "SELECT mime_type,byte_size FROM linggan_media_blob WHERE sha256 = $1 FOR UPDATE",
    )
    .bind(sha256)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if let Some(row) = existing {
        if row.get::<String, _>("mime_type") != mime_type
            || row.get::<i64, _>("byte_size") != byte_size
        {
            return Err(ProducerRuntimeError::MediaBlobConflict);
        }
    } else {
        sqlx::query("INSERT INTO linggan_media_blob (sha256,mime_type,byte_size,storage_key) VALUES ($1,$2,$3,$4)")
            .bind(sha256).bind(mime_type).bind(byte_size).bind(storage_key)
            .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    }
    let materialization_ref = Uuid::new_v4();
    let local_asset_path = format!("/api/local/media/{materialization_ref}/{sha256}");
    sqlx::query("INSERT INTO linggan_media_materialization (materialization_ref,blob_sha256,download_attempt_ref,local_asset_path) VALUES ($1,$2,$3,$4)")
        .bind(materialization_ref).bind(sha256).bind(download_attempt_ref).bind(&local_asset_path)
        .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    let slot_key = sqlx::query_scalar::<_, String>(
        "SELECT slot_key FROM linggan_media_observation WHERE observation_ref = $1",
    )
    .bind(media_observation_ref)
    .fetch_one(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let media_purpose = sqlx::query_scalar::<_, String>(
        "SELECT purpose FROM linggan_material_media_origin WHERE observation_ref = $1",
    )
    .bind(media_observation_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let processing_policy = sqlx::query(
        "SELECT target.allow_ocr,target.allow_asr \
             FROM linggan_material_media_origin origin \
             JOIN linggan_runtime_capture_package package USING(package_ref) \
             JOIN collection_work_order_lease_task lease_task ON lease_task.task_id=package.task_id \
             JOIN collection_work_order_lease lease USING(lease_ref) \
             JOIN collection_work_order_material_target target \
               ON target.work_order_ref=lease.work_order_ref \
              AND target.content_public_ref=origin.content_public_ref \
             WHERE origin.observation_ref=$1 ORDER BY target.created_at DESC LIMIT 1",
    )
    .bind(media_observation_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let allow_asr = processing_policy
        .as_ref()
        .is_none_or(|row| row.get::<bool, _>("allow_asr"));
    let mut processing_jobs = Vec::new();
    let processors = if media_purpose.as_deref() == Some("author_avatar") {
        &[][..]
    } else {
        processors_for_mime(mime_type)
    };
    for processor_kind in processors.iter().copied().filter(|kind| match *kind {
        "asr" => allow_asr,
        _ => true,
    }) {
        // 版本号从 `processor_version_for_kind` 取，不写死：写死的话，抬了版本也只会作用于这里
        // 一处，而存量重排（`requeue_outdated_processor_jobs`）用的是同一个函数——两处必须同源。
        let processor_version = processor_version_for_kind(processor_kind).ok_or_else(|| {
            ProducerRuntimeError::ProcessorKindNotRegistered(processor_kind.to_owned())
        })?;
        let job_ref = Uuid::new_v4();
        let inserted = sqlx::query("INSERT INTO linggan_media_processing_job (job_ref,blob_sha256,slot_key,processor_kind,processor_version,input_scope) VALUES ($1,$2,$3,$4,$5,'full_blob') ON CONFLICT (blob_sha256,slot_key,processor_kind,processor_version,input_scope) DO NOTHING")
            .bind(job_ref).bind(sha256).bind(&slot_key).bind(processor_kind).bind(processor_version)
            .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
        if inserted.rows_affected() == 1 {
            sqlx::query("INSERT INTO linggan_media_processing_job_event (event_ref,job_ref,state,reason) VALUES ($1,$2,'pending','queued_for_local_processor')")
                .bind(Uuid::new_v4()).bind(job_ref).execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
            processing_jobs.push(job_ref);
        }
    }
    if let Some(work) = image_work {
        let as_of: String = sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(&mut *tx)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
        crate::material_reading::activate_deferred_images_in(&mut tx, work, &as_of)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
    }
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(MediaBlobAdmission {
        blob_sha256: sha256.to_owned(),
        local_asset_path,
        download_attempt_ref,
        materialization_ref,
        processing_jobs,
    })
}

/// A failed download is still an immutable observation about the acquisition attempt. It does
/// not alter the text package, slot identity, or a future retry's chance to acquire bytes.
pub async fn record_media_download_failure(
    database: &Database,
    media_observation_ref: Uuid,
    attempted_uri: &str,
    terminal_reason: &str,
) -> Result<Uuid, ProducerRuntimeError> {
    let reason = match terminal_reason {
        "expired_url" | "mime_mismatch" | "size_limit" | "cancelled" | "network_error" => {
            terminal_reason
        }
        _ => "unknown",
    };
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM linggan_media_observation WHERE observation_ref = $1)",
    )
    .bind(media_observation_ref)
    .fetch_one(database.pool())
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if !exists {
        return Err(ProducerRuntimeError::MediaObservationNotFound);
    }
    let attempt_ref = Uuid::new_v4();
    let candidate_column_ready: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_attribute \
         WHERE attrelid='linggan_media_download_attempt'::regclass \
           AND attname='candidate_ref' AND NOT attisdropped)",
    )
    .fetch_one(database.pool())
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if candidate_column_ready {
        sqlx::query("INSERT INTO linggan_media_download_attempt (download_attempt_ref,media_observation_ref,ended_at,terminal_reason,attempted_uri,candidate_ref) VALUES ($1,$2,scope_001_now(),$3,$4,(SELECT candidate_ref FROM linggan_material_media_candidate WHERE observation_ref=$2 AND external_uri=$4 LIMIT 1))")
            .bind(attempt_ref).bind(media_observation_ref).bind(reason).bind(attempted_uri)
            .execute(database.pool()).await.map_err(ProducerRuntimeError::Internal)?;
    } else {
        sqlx::query("INSERT INTO linggan_media_download_attempt (download_attempt_ref,media_observation_ref,ended_at,terminal_reason,attempted_uri) VALUES ($1,$2,scope_001_now(),$3,$4)")
            .bind(attempt_ref).bind(media_observation_ref).bind(reason).bind(attempted_uri)
            .execute(database.pool()).await.map_err(ProducerRuntimeError::Internal)?;
    }
    Ok(attempt_ref)
}

pub async fn begin_media_upload(
    database: &Database,
    media_observation_ref: Uuid,
    expected_sha256: &str,
    mime_type: &str,
    expected_byte_size: i64,
    temporary_storage_key: &str,
) -> Result<MediaUploadSession, ProducerRuntimeError> {
    begin_media_upload_with_owner(
        database,
        media_observation_ref,
        expected_sha256,
        mime_type,
        expected_byte_size,
        temporary_storage_key,
        None,
    )
    .await
}

#[derive(Clone, Copy)]
pub struct BrowserMediaOwner {
    pub installation_ref: Uuid,
    pub work_ref: Uuid,
    pub claim_generation: i32,
}

pub async fn begin_media_upload_with_owner(
    database: &Database,
    media_observation_ref: Uuid,
    expected_sha256: &str,
    mime_type: &str,
    expected_byte_size: i64,
    temporary_storage_key: &str,
    owner: Option<BrowserMediaOwner>,
) -> Result<MediaUploadSession, ProducerRuntimeError> {
    if !crate::material_storage_key::is_safe_storage_key(temporary_storage_key)
        || !crate::material_storage_key::is_safe_media_contract(mime_type, expected_byte_size)
    {
        return Err(ProducerRuntimeError::MaterialIdentityConflict);
    }
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    crate::media_acquisition::require_retained_component_in(
        &mut tx,
        media_observation_ref,
        mime_type,
    )
    .await?;
    let observation_exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM linggan_media_observation WHERE observation_ref = $1)",
    )
    .bind(media_observation_ref)
    .fetch_one(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if !observation_exists {
        return Err(ProducerRuntimeError::MediaObservationNotFound);
    }
    let existing = sqlx::query(
        "SELECT session_ref,media_observation_ref,expected_sha256,mime_type,expected_byte_size,temporary_storage_key,received_byte_size,state \
         FROM linggan_media_upload_session \
         WHERE media_observation_ref = $1 AND expected_sha256 = $2 AND expected_byte_size = $3 FOR UPDATE",
    )
    .bind(media_observation_ref)
    .bind(expected_sha256)
    .bind(expected_byte_size)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let session = if let Some(row) = existing {
        if row.get::<String, _>("mime_type") != mime_type {
            return Err(ProducerRuntimeError::MediaBlobConflict);
        }
        media_upload_session_from_row(&row)
    } else {
        let session_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_media_upload_session \
             (session_ref,media_observation_ref,expected_sha256,mime_type,expected_byte_size,temporary_storage_key,state) \
             VALUES ($1,$2,$3,$4,$5,$6,'receiving')",
        )
        .bind(session_ref)
        .bind(media_observation_ref)
        .bind(expected_sha256)
        .bind(mime_type)
        .bind(expected_byte_size)
        .bind(temporary_storage_key)
        .execute(&mut *tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
        MediaUploadSession {
            session_ref,
            media_observation_ref,
            expected_sha256: expected_sha256.to_owned(),
            mime_type: mime_type.to_owned(),
            expected_byte_size,
            temporary_storage_key: temporary_storage_key.to_owned(),
            next_offset: 0,
            state: "receiving".to_owned(),
        }
    };
    if let Some(owner) = owner {
        if !lock_live_browser_media_work(&mut tx, owner, media_observation_ref).await? {
            if session.state != "materialized" {
                return Err(ProducerRuntimeError::MediaBlobConflict);
            }
            require_browser_session_owner(&mut tx, session.session_ref, owner).await?;
            tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
            return Ok(session);
        }
        sqlx::query(
            "UPDATE linggan_media_upload_session
             SET browser_installation_ref=$2,browser_work_ref=$3,browser_claim_generation=$4
             WHERE session_ref=$1",
        )
        .bind(session.session_ref)
        .bind(owner.installation_ref)
        .bind(owner.work_ref)
        .bind(owner.claim_generation)
        .execute(&mut *tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    }
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(session)
}

pub async fn record_media_upload_chunk(
    database: &Database,
    session_ref: Uuid,
    offset: i64,
    byte_count: i64,
) -> Result<MediaUploadSession, ProducerRuntimeError> {
    record_media_upload_chunk_with_owner(database, session_ref, offset, byte_count, None).await
}

pub async fn record_media_upload_chunk_with_owner(
    database: &Database,
    session_ref: Uuid,
    offset: i64,
    byte_count: i64,
    owner: Option<BrowserMediaOwner>,
) -> Result<MediaUploadSession, ProducerRuntimeError> {
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let row = sqlx::query(
        "SELECT session_ref,media_observation_ref,expected_sha256,mime_type,expected_byte_size,temporary_storage_key,received_byte_size,state \
         FROM linggan_media_upload_session WHERE session_ref = $1 FOR UPDATE",
    )
    .bind(session_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?
    .ok_or(ProducerRuntimeError::MediaObservationNotFound)?;
    let mut session = media_upload_session_from_row(&row);
    if let Some(owner) = owner {
        require_browser_session_owner(&mut tx, session_ref, owner).await?;
        if session.state != "materialized"
            && !lock_live_browser_media_work(&mut tx, owner, session.media_observation_ref).await?
        {
            return Err(ProducerRuntimeError::MediaBlobConflict);
        }
    }

    crate::media_acquisition::require_retained_component_in(
        &mut tx,
        session.media_observation_ref,
        &session.mime_type,
    )
    .await?;
    if session.state == "materialized" {
        tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
        return Ok(session);
    }
    if session.state != "receiving" || session.next_offset != offset || byte_count < 1 {
        return Err(ProducerRuntimeError::MediaBlobConflict);
    }
    let next_offset = offset
        .checked_add(byte_count)
        .ok_or(ProducerRuntimeError::MediaBlobConflict)?;
    if next_offset > session.expected_byte_size {
        return Err(ProducerRuntimeError::MediaBlobConflict);
    }
    let state = if next_offset == session.expected_byte_size {
        "ready_to_finalize"
    } else {
        "receiving"
    };
    sqlx::query("UPDATE linggan_media_upload_session SET received_byte_size = $2,state = $3,updated_at = scope_001_now() WHERE session_ref = $1")
        .bind(session_ref).bind(next_offset).bind(state).execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    session.next_offset = next_offset;
    session.state = state.to_owned();
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(session)
}

pub async fn read_media_upload_session(
    database: &Database,
    session_ref: Uuid,
) -> Result<Option<MediaUploadSession>, ProducerRuntimeError> {
    let mut conn = database
        .pool()
        .acquire()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let row = sqlx::query(
        "SELECT session_ref,media_observation_ref,expected_sha256,mime_type,expected_byte_size,temporary_storage_key,received_byte_size,state \
         FROM linggan_media_upload_session WHERE session_ref = $1",
    )
    .bind(session_ref)
    .fetch_optional(&mut *conn)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let session = media_upload_session_from_row(&row);
    crate::media_acquisition::require_retained_component_in(
        &mut conn,
        session.media_observation_ref,
        &session.mime_type,
    )
    .await?;
    Ok(Some(session))
}

pub async fn claim_media_upload_finalize(
    database: &Database,
    session_ref: Uuid,
) -> Result<MediaUploadFinalizeClaim, ProducerRuntimeError> {
    claim_media_upload_finalize_with_owner(database, session_ref, None).await
}

pub async fn claim_media_upload_finalize_with_owner(
    database: &Database,
    session_ref: Uuid,
    owner: Option<BrowserMediaOwner>,
) -> Result<MediaUploadFinalizeClaim, ProducerRuntimeError> {
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let row = sqlx::query(
        "SELECT session_ref,media_observation_ref,expected_sha256,mime_type,expected_byte_size,temporary_storage_key,received_byte_size,state,download_attempt_ref \
         FROM linggan_media_upload_session WHERE session_ref = $1 FOR UPDATE",
    )
    .bind(session_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?
    .ok_or(ProducerRuntimeError::MediaObservationNotFound)?;
    let session = media_upload_session_from_row(&row);
    crate::media_acquisition::require_retained_component_in(
        &mut tx,
        session.media_observation_ref,
        &session.mime_type,
    )
    .await?;
    if let Some(owner) = owner {
        require_browser_session_owner(&mut tx, session_ref, owner).await?;
        if session.state != "materialized"
            && !lock_live_browser_media_work(&mut tx, owner, session.media_observation_ref).await?
        {
            return Err(ProducerRuntimeError::MediaBlobConflict);
        }
    }
    let claim = match session.state.as_str() {
        "materialized" => {
            let download_attempt_ref = row
                .try_get::<Uuid, _>("download_attempt_ref")
                .map_err(|_| ProducerRuntimeError::MaterializedSessionWithoutDownloadAttempt)?;
            complete_acquisition_after_upload(
                &mut tx,
                session.media_observation_ref,
                &session.mime_type,
                owner,
            )
            .await
            .map_err(ProducerRuntimeError::Internal)?;
            let materialization = sqlx::query(
                "SELECT materialization.materialization_ref,materialization.blob_sha256,materialization.local_asset_path,blob.mime_type,blob.byte_size \
                 FROM linggan_media_materialization materialization JOIN linggan_media_blob blob ON blob.sha256 = materialization.blob_sha256 \
                 WHERE materialization.download_attempt_ref = $1 ORDER BY materialization.verified_at DESC LIMIT 1",
            )
            .bind(download_attempt_ref)
            .fetch_one(&mut *tx)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
            MediaUploadFinalizeClaim::Materialized(MediaBlobAdmission {
                blob_sha256: materialization.get("blob_sha256"),
                local_asset_path: materialization.get("local_asset_path"),
                download_attempt_ref,
                materialization_ref: materialization.get("materialization_ref"),
                processing_jobs: Vec::new(),
            })
        }
        "ready_to_finalize" => {
            sqlx::query("UPDATE linggan_media_upload_session SET state = 'finalizing',updated_at = scope_001_now() WHERE session_ref = $1")
                .bind(session_ref).execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
            MediaUploadFinalizeClaim::Ready(session)
        }
        "receiving" => MediaUploadFinalizeClaim::Incomplete,
        // `finalizing` is a recoverable delivery state, not a truth state. The local process may
        // have stopped after the atomic filesystem promotion but before recording its receipt.
        // Retrying from the same immutable session is safe; the API serializes active requests.
        "finalizing" => MediaUploadFinalizeClaim::Ready(session),
        _ => MediaUploadFinalizeClaim::Busy,
    };
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(claim)
}

pub async fn complete_media_upload(
    database: &Database,
    session_ref: Uuid,
    download_attempt_ref: Uuid,
) -> Result<(), ProducerRuntimeError> {
    complete_media_upload_with_owner(database, session_ref, download_attempt_ref, None).await
}

pub async fn complete_media_upload_with_owner(
    database: &Database,
    session_ref: Uuid,
    download_attempt_ref: Uuid,
    owner: Option<BrowserMediaOwner>,
) -> Result<(), ProducerRuntimeError> {
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    if let Some(owner) = owner {
        require_browser_session_owner(&mut tx, session_ref, owner).await?;
    }
    let completed = sqlx::query("UPDATE linggan_media_upload_session SET state = 'materialized',download_attempt_ref = $2,updated_at = scope_001_now() WHERE session_ref = $1 AND state = 'finalizing' RETURNING media_observation_ref,mime_type")
        .bind(session_ref).bind(download_attempt_ref).fetch_optional(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    if let Some(row) = completed {
        complete_acquisition_after_upload(
            &mut tx,
            row.get("media_observation_ref"),
            row.get("mime_type"),
            owner,
        )
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    }
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(())
}

async fn lock_live_browser_media_work(
    tx: &mut Transaction<'_, Postgres>,
    owner: BrowserMediaOwner,
    observation_ref: Uuid,
) -> Result<bool, ProducerRuntimeError> {
    let work: Option<Uuid> = sqlx::query_scalar(
        "SELECT work_ref FROM linggan_media_acquisition_work
         WHERE work_ref=$1 AND claimed_by_installation_ref=$2 AND claim_generation=$3
           AND observation_ref=$4 AND state='leased' AND lease_expires_at>scope_001_now()
         FOR UPDATE",
    )
    .bind(owner.work_ref)
    .bind(owner.installation_ref)
    .bind(owner.claim_generation)
    .bind(observation_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    Ok(work.is_some())
}

async fn require_browser_session_owner(
    tx: &mut Transaction<'_, Postgres>,
    session_ref: Uuid,
    owner: BrowserMediaOwner,
) -> Result<(), ProducerRuntimeError> {
    let owned: Option<Uuid> = sqlx::query_scalar(
        "SELECT session_ref FROM linggan_media_upload_session
         WHERE session_ref=$1 AND browser_installation_ref=$2
           AND browser_work_ref=$3 AND browser_claim_generation=$4 FOR UPDATE",
    )
    .bind(session_ref)
    .bind(owner.installation_ref)
    .bind(owner.work_ref)
    .bind(owner.claim_generation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if owned.is_none() {
        return Err(ProducerRuntimeError::MediaBlobConflict);
    }
    Ok(())
}

async fn complete_acquisition_after_upload(
    tx: &mut Transaction<'_, Postgres>,
    observation_ref: Uuid,
    mime: &str,
    owner: Option<BrowserMediaOwner>,
) -> Result<(), sqlx::Error> {
    let Some(owner) = owner else {
        return crate::media_acquisition::complete_media_acquisition_for_observation(
            tx,
            observation_ref,
            mime,
        )
        .await;
    };
    // A verified blob can arrive late, but only the current claimed generation can
    // settle its queue row. A replay cannot finish an unrelated replacement lease.
    sqlx::query(
        "UPDATE linggan_media_acquisition_work
         SET state='completed',completed_at=scope_001_now(),claimed_by_installation_ref=NULL,
             lease_expires_at=NULL,last_error=NULL,updated_at=scope_001_now()
         WHERE work_ref=$1 AND claimed_by_installation_ref=$2 AND claim_generation=$3
           AND observation_ref=$4 AND state='leased' AND lease_expires_at>scope_001_now()
           AND component_kind=CASE WHEN $5 LIKE 'image/%' AND EXISTS(
                SELECT 1 FROM linggan_material_media_origin WHERE observation_ref=$4 AND purpose='live_photo'
           ) THEN 'still' ELSE 'single' END",
    ).bind(owner.work_ref).bind(owner.installation_ref).bind(owner.claim_generation).bind(observation_ref).bind(mime)
        .execute(&mut **tx).await?;
    Ok(())
}

pub async fn release_media_upload_finalize(
    database: &Database,
    session_ref: Uuid,
) -> Result<(), ProducerRuntimeError> {
    sqlx::query("UPDATE linggan_media_upload_session SET state = 'ready_to_finalize',updated_at = scope_001_now() WHERE session_ref = $1 AND state = 'finalizing'")
        .bind(session_ref).execute(database.pool()).await.map_err(ProducerRuntimeError::Internal)?;
    Ok(())
}

fn media_upload_session_from_row(row: &sqlx::postgres::PgRow) -> MediaUploadSession {
    MediaUploadSession {
        session_ref: row.get("session_ref"),
        media_observation_ref: row.get("media_observation_ref"),
        expected_sha256: row.get("expected_sha256"),
        mime_type: row.get("mime_type"),
        expected_byte_size: row.get("expected_byte_size"),
        temporary_storage_key: row.get("temporary_storage_key"),
        next_offset: row.get("received_byte_size"),
        state: row.get("state"),
    }
}

/// Runtime packages become a deliberately narrow read projection for the Evidence Library. It
/// reads only material the Browser Producer already delivered; it does not initiate platform
/// access, manufacture missing publication times, or turn package admission into a claim.
pub async fn read_runtime_library(
    database: &Database,
    query: &EvidenceQuery,
) -> Result<DiscoveryLibraryProjection, sqlx::Error> {
    let window_days = query.published_window().map(published_window_days);
    let text = query.text().filter(|value| !value.trim().is_empty());
    let rows = sqlx::query(runtime_library_sql())
        .bind(window_days)
        .bind(text)
        .fetch_all(database.pool())
        .await?;
    let excluded_unknown_published_at = match query.published_window() {
        Some(_) => {
            sqlx::query_scalar::<_, i64>(runtime_unknown_time_sql())
                .bind(text)
                .fetch_one(database.pool())
                .await? as u64
        }
        None => 0,
    };
    let cards = rows
        .into_iter()
        .map(|row| DiscoveryLibraryCard {
            platform: row.get("platform"),
            platform_content_id: row.get("platform_content_id"),
            title: row.get("title"),
            creator_display_name: row.get("creator_display_name"),
            published_at_source_text: row.get("published_at_source_text"),
            published_at: row.get("published_at"),
            published_at_state: if row.get::<Option<String>, _>("published_at").is_some() {
                "KNOWN"
            } else {
                "UNKNOWN"
            },
            first_discovered_at: row.get("first_discovered_at"),
            observed_at: row.get("observed_at"),
            result_position: row.get("result_position"),
            coverage_visible_cards: row.get("coverage_visible_cards"),
            coverage_maximum_quota: row.get("coverage_maximum_quota"),
            coverage_stopped_reason: row.get("coverage_stopped_reason"),
            cover_presentation_state: if row
                .get::<Option<String>, _>("cover_local_asset_url")
                .is_some()
            {
                "LOCAL_MEDIA_AVAILABLE"
            } else {
                "MEDIA_NOT_ACQUIRED"
            },
            cover_local_asset_url: row.get("cover_local_asset_url"),
        })
        .collect();
    Ok(DiscoveryLibraryProjection {
        cards,
        excluded_unknown_published_at,
        time_view: time_view_code(query.time_view()),
    })
}

fn published_window_days(window: PublishedWindow) -> i32 {
    match window {
        PublishedWindow::Last7Days => 7,
        PublishedWindow::Last30Days => 30,
    }
}

fn time_view_code(view: EvidenceTimeView) -> &'static str {
    match view {
        EvidenceTimeView::LatestAcceptedDiscovery => "latest_accepted_discovery",
        EvidenceTimeView::PublishedLast7Days => "last_7_days",
        EvidenceTimeView::PublishedLast30Days => "last_30_days",
    }
}

fn runtime_library_sql() -> &'static str {
    "WITH raw AS ( \
       SELECT package.platform, package.package_kind, package.accepted_at, package.observed_at, package.coverage, task.task_spec, record.value AS record \
       FROM linggan_runtime_capture_package package \
       JOIN linggan_runtime_task task ON task.task_id = package.task_id \
       CROSS JOIN LATERAL jsonb_array_elements(package.payload->'records') WITH ORDINALITY AS record(value, ordinal) \
       JOIN linggan_runtime_record_disposition disposition ON disposition.package_ref = package.package_ref AND disposition.record_ordinal = record.ordinal - 1 \
       WHERE disposition.disposition IN ('accepted_for_library_discovery','accepted_for_library_content') \
       AND package.package_kind IN ('discovery_search','profile_discovery','content_detail') \
     ), normalized AS ( \
       SELECT platform, accepted_at, observed_at, coverage, task_spec, record, \
              COALESCE(record #>> '{sourceObject,externalId}', coverage #>> '{target,contentExternalId}') AS platform_content_id, \
              NULLIF(record #>> '{payload,title}', '') AS title, \
              NULLIF(COALESCE(record #>> '{payload,authorName}', record #>> '{payload,user,nickname}', record #>> '{payload,author,nickname}'), '') AS creator_display_name, \
              NULLIF(COALESCE(record #>> '{payload,publishedAtText}', record #>> '{payload,releaseDate}', record #>> '{payload,time}'), '') AS published_at_source_text, \
              CASE WHEN COALESCE(record #>> '{payload,publishedAt}', '') ~ '^[0-9]+$' AND (record #>> '{payload,publishedAt}')::numeric > 0 \
                THEN to_timestamp((record #>> '{payload,publishedAt}')::numeric / CASE WHEN length(record #>> '{payload,publishedAt}') < 11 THEN 1 ELSE 1000 END) END AS published_at, \
              concat_ws(' ', record #>> '{payload,title}', record #>> '{payload,content}', record #>> '{payload,bodyText}', record #>> '{payload,desc}', record #>> '{payload,text}', record #>> '{payload,contentText}') AS evidence_text, \
              COALESCE((record->>'resultPosition')::integer, 2147483647) AS result_position \
       FROM raw \
     ), grouped AS ( \
       SELECT platform, platform_content_id, max(title) AS title, max(creator_display_name) AS creator_display_name, \
              max(published_at_source_text) FILTER (WHERE published_at IS NOT NULL) AS published_at_source_text, max(published_at) AS published_at, \
              min(accepted_at) AS first_discovered_at, max(observed_at) AS observed_at, min(result_position) AS result_position, \
              max((coverage #>> '{layers,0,observed}')::integer) AS coverage_visible_cards, \
              max(COALESCE((task_spec->>'maximumQuota')::integer, 1)) AS coverage_maximum_quota, \
              max(COALESCE(coverage #>> '{layers,0,stoppedReason}', 'unknown')) AS coverage_stopped_reason, \
              string_agg(evidence_text, ' ') AS evidence_text \
       FROM normalized \
       WHERE platform_content_id IS NOT NULL \
       GROUP BY platform, platform_content_id \
     ) \
     SELECT grouped.platform, grouped.platform_content_id, grouped.title, grouped.creator_display_name, grouped.published_at_source_text, grouped.published_at::text AS published_at, \
            grouped.first_discovered_at::text AS first_discovered_at, grouped.observed_at AS observed_at, grouped.result_position, grouped.coverage_visible_cards, grouped.coverage_maximum_quota, grouped.coverage_stopped_reason, \
            (SELECT materialization.local_asset_path FROM linggan_media_slot slot \
              JOIN linggan_media_observation observation ON observation.slot_key = slot.slot_key \
              JOIN linggan_media_download_attempt download_attempt ON download_attempt.media_observation_ref = observation.observation_ref \
              JOIN linggan_media_materialization materialization ON materialization.download_attempt_ref = download_attempt.download_attempt_ref \
              WHERE slot.platform = grouped.platform AND slot.content_external_id = grouped.platform_content_id \
              ORDER BY CASE WHEN slot.role = 'cover' THEN 0 ELSE 1 END, slot.ordinal, materialization.verified_at DESC LIMIT 1) AS cover_local_asset_url \
     FROM grouped \
     WHERE ($1::integer IS NULL OR (grouped.published_at IS NOT NULL \
       AND grouped.published_at >= scope_001_now() - make_interval(days => $1) \
       AND grouped.published_at <= scope_001_now())) \
       AND ($2::text IS NULL OR lower(COALESCE(grouped.creator_display_name, '')) LIKE '%' || lower($2) || '%' \
         OR lower(COALESCE(grouped.title, '')) LIKE '%' || lower($2) || '%' \
         OR lower(COALESCE(grouped.evidence_text, '')) LIKE '%' || lower($2) || '%') \
     ORDER BY CASE WHEN $2::text IS NULL THEN 4 \
       WHEN lower(COALESCE(grouped.creator_display_name, '')) LIKE '%' || lower($2) || '%' THEN 1 \
       WHEN lower(COALESCE(grouped.title, '')) LIKE '%' || lower($2) || '%' THEN 2 ELSE 3 END, \
       grouped.first_discovered_at DESC, grouped.result_position ASC LIMIT 51"
}

fn runtime_unknown_time_sql() -> &'static str {
    // This is intentionally the same admitted/scope/text surface as the Library query.  An
    // all-library unknown counter would make a narrow author/title query claim it excluded
    // material the user did not ask to inspect.
    "WITH normalized AS ( \
       SELECT package.platform, package.coverage, record.value AS record, \
              concat_ws(' ', record.value #>> '{payload,title}', record.value #>> '{payload,content}', record.value #>> '{payload,bodyText}', record.value #>> '{payload,desc}', record.value #>> '{payload,text}', record.value #>> '{payload,contentText}') AS evidence_text, \
              NULLIF(COALESCE(record.value #>> '{payload,authorName}', record.value #>> '{payload,user,nickname}', record.value #>> '{payload,author,nickname}'), '') AS creator_display_name, \
              NULLIF(record.value #>> '{payload,title}', '') AS title, \
              COALESCE(record.value #>> '{sourceObject,externalId}', package.coverage #>> '{target,contentExternalId}') AS platform_content_id, \
              CASE WHEN COALESCE(record.value #>> '{payload,publishedAt}', '') ~ '^[0-9]+$' AND (record.value #>> '{payload,publishedAt}')::numeric > 0 THEN 1 ELSE 0 END AS has_published_at \
       FROM linggan_runtime_capture_package package \
       CROSS JOIN LATERAL jsonb_array_elements(package.payload->'records') WITH ORDINALITY AS record(value, ordinal) \
       JOIN linggan_runtime_record_disposition disposition ON disposition.package_ref = package.package_ref AND disposition.record_ordinal = record.ordinal - 1 \
       WHERE disposition.disposition IN ('accepted_for_library_discovery','accepted_for_library_content') \
         AND package.package_kind IN ('discovery_search','profile_discovery','content_detail') \
     ), matching AS ( \
       SELECT * FROM normalized WHERE platform_content_id IS NOT NULL \
       AND ($1::text IS NULL OR lower(COALESCE(creator_display_name, '')) LIKE '%' || lower($1) || '%' \
         OR lower(COALESCE(title, '')) LIKE '%' || lower($1) || '%' \
         OR lower(COALESCE(evidence_text, '')) LIKE '%' || lower($1) || '%') \
     ) SELECT count(*) FROM ( \
       SELECT platform, platform_content_id FROM matching GROUP BY platform, platform_content_id \
       HAVING max(has_published_at) = 0 \
     ) unknown_content"
}

pub async fn producer_runtime_schema_is_ready(database: &Database) -> Result<bool, sqlx::Error> {
    // PostgreSQL still resolves a table mentioned inside EXISTS when the preceding
    // `to_regclass(...)` expression is false. Check the physical surface first so a legacy
    // LOCAL-001 database cleanly selects its discovery projection rather than reporting the
    // whole Evidence Library unavailable.
    let tables_exist = sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('linggan_local_schema_migration') IS NOT NULL \
                AND to_regclass('linggan_runtime_task') IS NOT NULL \
                AND to_regclass('linggan_runtime_attempt') IS NOT NULL \
                AND to_regclass('linggan_runtime_capture_package') IS NOT NULL \
                AND to_regclass('linggan_runtime_submission_receipt') IS NOT NULL \
                AND to_regclass('linggan_media_slot') IS NOT NULL \
                AND to_regclass('linggan_material_comment_current') IS NOT NULL",
    )
    .fetch_one(database.pool())
    .await?;
    if !tables_exist {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM linggan_local_schema_migration \
                        WHERE migration_id = '0025_comment_current_projection') \
                AND EXISTS (SELECT 1 FROM linggan_local_schema_migration \
                            WHERE migration_id = '0026_work_resource_read') \
                AND EXISTS (SELECT 1 FROM linggan_local_schema_migration \
                            WHERE migration_id = '0027_unified_media_resource') \
                AND EXISTS (SELECT 1 FROM linggan_local_schema_migration \
                            WHERE migration_id = '0030_comment_image_media') \
                AND EXISTS (SELECT 1 FROM linggan_local_schema_migration \
                            WHERE migration_id = '0032_author_profile_avatar_media') \
                AND EXISTS (SELECT 1 FROM information_schema.columns \
                            WHERE table_schema=current_schema() \
                              AND table_name='linggan_material_content_detail' \
                              AND column_name='published_at_source_kind')",
    )
    .fetch_one(database.pool())
    .await
}

pub async fn producer_runtime_has_packages(database: &Database) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM linggan_runtime_capture_package)")
        .fetch_one(database.pool())
        .await
}

pub async fn create_producer_task(
    database: &Database,
    task: &ProducerTaskSpec,
) -> Result<RuntimeTaskOutcome, ProducerRuntimeError> {
    let task_hash = sha256_hex(&task.raw().to_string());
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let existing = sqlx::query(
        "SELECT task_spec_hash FROM linggan_runtime_task WHERE task_id = $1 FOR UPDATE",
    )
    .bind(task.task_id())
    .fetch_optional(&mut *tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    // 派发任务只能由服务端的租约路径**创建**。少了这一条，插件就能自签一份
    // `source: scheduled` 的任务——而 scheduled 必须配 `server_authorized_leased`，
    // 等于自己发一张「服务端已授权」，整条授权链被绕过。
    //
    // 判据是「这个 task_id 此前不存在」，而不是「本次是不是插件来的」：**重放必须放行**，
    // 插件执行服务端派下来的任务时会把同一份规格原样再送一次，那不是新造。一律拦掉会让
    // 派发好的任务永远交不回结果。
    if existing.is_none() && task.source() == "scheduled" {
        return Err(ProducerRuntimeError::ScheduledTaskNotServerIssued);
    }
    let outcome = match existing {
        Some(row) if row.get::<String, _>("task_spec_hash") == task_hash => {
            RuntimeTaskOutcome::Replay {
                task_id: task.task_id(),
            }
        }
        Some(_) => RuntimeTaskOutcome::Conflict {
            task_id: task.task_id(),
        },
        None => {
            sqlx::query("INSERT INTO linggan_runtime_task (task_id, task_spec_hash, task_spec, source, platform, page_type) VALUES ($1,$2,$3,$4,$5,$6)")
                .bind(task.task_id()).bind(task_hash).bind(task.raw()).bind(task.source()).bind(task.platform()).bind(task.page_type())
                .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
            RuntimeTaskOutcome::Created {
                task_id: task.task_id(),
            }
        }
    };
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(outcome)
}

pub async fn start_producer_attempt(
    database: &Database,
    attempt: &ProducerAttempt,
) -> Result<RuntimeAttemptOutcome, ProducerRuntimeError> {
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let task_source: Option<String> =
        sqlx::query_scalar("SELECT source FROM linggan_runtime_task WHERE task_id = $1")
            .bind(attempt.task_id())
            .fetch_optional(&mut *tx)
            .await
            .map_err(ProducerRuntimeError::Internal)?;
    let Some(task_source) = task_source else {
        return Err(ProducerRuntimeError::RoutingNotFound);
    };
    // Identity-matched replay is answered before any live-authority requirement.
    //
    // An Attempt is a historical fact that already happened. A client replaying a registration it
    // legitimately obtained — because the response was lost — must get that same registration
    // back, not be asked to re-earn execution authority. Checking the live claim first turned
    // every such recovery into `ScheduledTaskNotClaimed`, including the ordinary case where the
    // delivery itself completed the last frozen lane and so closed its own lease. The browser
    // outbox classifies that 4xx as terminal, which permanently buries a Receipt the server had
    // already issued.
    //
    // A new Attempt still requires the atomic live claim, and its check stays in the same
    // transaction as its insert.
    let existing = sqlx::query("SELECT task_id, producer_instance_id FROM linggan_runtime_attempt WHERE attempt_id = $1 FOR UPDATE")
        .bind(attempt.attempt_id()).fetch_optional(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    let outcome = match existing {
        Some(row)
            if row.get::<Uuid, _>("task_id") == attempt.task_id()
                && row.get::<Uuid, _>("producer_instance_id") == attempt.producer_instance_id() =>
        {
            RuntimeAttemptOutcome::Replay {
                attempt_id: attempt.attempt_id(),
                task_id: attempt.task_id(),
            }
        }
        Some(_) => RuntimeAttemptOutcome::Conflict {
            attempt_id: attempt.attempt_id(),
        },
        None => {
            // Two independent bases let a *new* Attempt start, and both are server-side facts:
            // a live claim, or a delivery identity the server itself minted for this attempt
            // before the page was opened. Both are checked in the same transaction as the insert.
            if task_source == "scheduled"
                && !live_scheduled_claim_exists(&mut tx, attempt).await?
                && !prepared_lane_delivery_exists(&mut tx, attempt).await?
            {
                return Err(ProducerRuntimeError::ScheduledTaskNotClaimed);
            }
            sqlx::query("INSERT INTO linggan_runtime_attempt (attempt_id, task_id, producer_instance_id) VALUES ($1,$2,$3)")
                .bind(attempt.attempt_id()).bind(attempt.task_id()).bind(attempt.producer_instance_id())
                .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
            RuntimeAttemptOutcome::Started {
                attempt_id: attempt.attempt_id(),
                task_id: attempt.task_id(),
            }
        }
    };
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(outcome)
}

/// Is this task's execution authority live *and* held by the installation asking to start?
///
/// Read-only on purpose: it takes no row locks, so a new Attempt never acquires `installation` /
/// `lease_task` while already holding the attempt row. The terminal submission boundary revalidates
/// the same claim with `lock_live_scheduled_claim`, which is the lock that actually fences it.
async fn live_scheduled_claim_exists(
    tx: &mut Transaction<'_, Postgres>,
    attempt: &ProducerAttempt,
) -> Result<bool, ProducerRuntimeError> {
    sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM collection_work_order_lease_task lease_task \
             JOIN collection_work_order_lease lease USING (lease_ref) \
             JOIN plugin_installation installation \
               ON installation.installation_ref = lease_task.claimed_by_installation_ref \
             WHERE lease_task.task_id = $1 \
               AND lease_task.execution_state = 'in_progress' \
               AND lease.released_at IS NULL \
               AND lease.expires_at > scope_001_now() \
               AND installation.install_key = $2::text \
               AND installation.superseded_at IS NULL)",
    )
    .bind(attempt.task_id())
    .bind(attempt.producer_instance_id())
    .fetch_one(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)
}

/// 服务端是否在导航前为**这一条** Attempt 身份登记过交付准备？
///
/// 详情页会话允许一次导航读完冻结的全部通道，而各通道的包在本机 outbox 里慢慢投递。投递时
/// 租约可能早已结束，通道任务也可能从未被单独领取——这两个事实都不改变「材料是在授权下读到
/// 的」。这条准备是服务端在授权事务里自己铸造的（会话 + 冻结通道任务 + 所属工位 + 计划摘要），
/// 所以它可以作为启动依据；插件无法凭空造一条。
///
/// 它放宽的只是「谁可以开始」，不是「什么可以被接纳」：终局边界上的
/// `lock_live_scheduled_claim` 仍然独立复核活权，因此租约已结束的晚到包照旧记为
/// `LOST_AUTHORITY`，材料接纳结论不变。
///
/// 迁移尚未应用时按「没有这份准备」处理，而不是让整条登记报错：升级顺序不该让
/// 普通的 startAttempt 变成内部错误。
async fn prepared_lane_delivery_exists(
    tx: &mut Transaction<'_, Postgres>,
    attempt: &ProducerAttempt,
) -> Result<bool, ProducerRuntimeError> {
    let table_present: bool = sqlx::query_scalar(
        "SELECT to_regclass('collection_detail_page_session_lane_preparation') IS NOT NULL",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    if !table_present {
        return Ok(false);
    }
    let lease_live: Option<bool> = sqlx::query_scalar(
        "SELECT lease.released_at IS NULL AND lease.expires_at > scope_001_now() \
             FROM collection_detail_page_session_lane_preparation preparation \
             JOIN collection_work_order_lease lease ON lease.lease_ref=preparation.lease_ref \
             JOIN plugin_installation installation \
               ON installation.installation_ref = preparation.owner_installation_ref \
             WHERE preparation.attempt_id = $1 \
               AND preparation.task_id = $2 \
               AND installation.install_key = $3::text \
               AND installation.superseded_at IS NULL",
    )
    .bind(attempt.attempt_id())
    .bind(attempt.task_id())
    .bind(attempt.producer_instance_id())
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    match lease_live {
        Some(true) => Err(ProducerRuntimeError::ScheduledLaneAwaitingClaim),
        Some(false) => Ok(true),
        None => Ok(false),
    }
}

pub async fn submit_producer_package(
    database: &Database,
    submission: &ProducerSubmission,
) -> Result<RuntimeSubmissionOutcome, ProducerRuntimeError> {
    let package_hash = sha256_hex(&submission.capture_package().raw().to_string());
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    if let Some(outcome) = existing_submission(&mut tx, submission, &package_hash).await? {
        tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
        return Ok(outcome);
    }
    assert_attempt_owner(&mut tx, submission).await?;
    let (task_spec, task_source): (Value, String) =
        sqlx::query_as("SELECT task_spec, source FROM linggan_runtime_task WHERE task_id = $1")
            .bind(submission.task_id())
            .fetch_optional(&mut *tx)
            .await
            .map_err(ProducerRuntimeError::Internal)?
            .ok_or(ProducerRuntimeError::RoutingNotFound)?;
    let live_scheduled_claim = if task_source == "scheduled" {
        lock_live_scheduled_claim(&mut tx, submission).await?
    } else {
        false
    };
    if terminal_package_exists(&mut tx, submission.attempt_id()).await? {
        tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
        return Ok(RuntimeSubmissionOutcome::Conflict {
            submission_id: submission.submission_id(),
        });
    }
    let package = submission.capture_package();
    sqlx::query("INSERT INTO linggan_runtime_capture_package (package_ref,attempt_id,task_id,producer_instance_id,package_kind,platform,package_hash,observed_at,captured_at,coverage,checkpoint,payload) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
        .bind(package.package_ref()).bind(submission.attempt_id()).bind(submission.task_id()).bind(submission.producer_instance_id())
        .bind(package.package_kind()).bind(package.platform()).bind(&package_hash).bind(package.observed_at()).bind(package.captured_at())
        .bind(package.coverage()).bind(package.checkpoint()).bind(package.raw())
        .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    // 任务给的篇数上限必须在接纳时执行，而不只是在页面上显示。
    let maximum_quota = task_spec
        .get("maximumQuota")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok());
    let task_binding_valid =
        crate::material_contract_validation::task_package_binding_valid(&task_spec, package)
            && incremental_comment_budget_valid_in(&mut tx, &task_spec, package).await?;
    insert_record_dispositions(&mut tx, package, maximum_quota, task_binding_valid).await?;
    let receipt_ref = Uuid::new_v4();
    let execution_effect = match (task_source.as_str(), live_scheduled_claim) {
        ("scheduled", true) => "COMPLETED_LIVE_STEP",
        ("scheduled", false) => "LOST_AUTHORITY",
        _ => "NOT_APPLICABLE",
    };
    sqlx::query("INSERT INTO linggan_runtime_submission_receipt (submission_id,task_id,attempt_id,producer_instance_id,package_hash,package_ref,receipt_ref,execution_effect,material_admission) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'ACCEPTED')")
        .bind(submission.submission_id()).bind(submission.task_id()).bind(submission.attempt_id()).bind(submission.producer_instance_id())
        .bind(&package_hash).bind(package.package_ref()).bind(receipt_ref).bind(execution_effect)
        .execute(&mut *tx).await.map_err(ProducerRuntimeError::Internal)?;
    // A typed Material may only be created after its immutable Receipt has been persisted. The
    // transaction remains atomic, so a typed-projection failure rolls the Receipt back too.
    if task_binding_valid {
        crate::material_admission::insert_typed_materials(&mut tx, package).await?;
    }
    // The Receipt is persisted before an Ops projection is even considered. Both writes remain
    // atomic, so a later projection failure cannot leave behind a receipt that claims success.
    crate::material_admission::project_exact_ops_publication_after_receipt(
        &mut tx,
        package,
        receipt_ref,
    )
    .await?;
    if live_scheduled_claim {
        let completed = crate::work_order_lease::complete_lease_for_task_in_transaction(
            &mut tx,
            submission.task_id(),
        )
        .await
        .map_err(ProducerRuntimeError::Internal)?;
        debug_assert!(
            completed,
            "the locked live scheduled claim remains completable"
        );
    }
    tx.commit().await.map_err(ProducerRuntimeError::Internal)?;
    Ok(RuntimeSubmissionOutcome::Acknowledged {
        submission_id: submission.submission_id(),
        receipt_ref,
        package_ref: package.package_ref(),
        package_kind: package.package_kind().to_owned(),
        execution_effect: execution_effect.to_owned(),
        material_admission: "ACCEPTED".to_owned(),
    })
}

/// Revalidate and lock the execution authority at the terminal submission boundary.
///
/// Attempt start is only a historical fact that authority existed then. A lease can expire, be
/// revoked or move away from this installation before Package admission; admitting without this
/// second check would let a stale Attempt mint a valid Receipt.
async fn lock_live_scheduled_claim(
    tx: &mut Transaction<'_, Postgres>,
    submission: &ProducerSubmission,
) -> Result<bool, ProducerRuntimeError> {
    // Match dispatch lock order: installation first, then lease task. This prevents a submission
    // and a claim retry from taking the same two rows in opposite order.
    let installation_ref: Option<Uuid> = sqlx::query_scalar(
        "SELECT installation_ref FROM plugin_installation \
         WHERE install_key = $1::text AND superseded_at IS NULL FOR UPDATE",
    )
    .bind(submission.producer_instance_id())
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    let Some(installation_ref) = installation_ref else {
        return Ok(false);
    };
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "SELECT lease_task.lease_ref \
         FROM collection_work_order_lease_task lease_task \
         JOIN collection_work_order_lease lease USING (lease_ref) \
         WHERE lease_task.task_id = $1 \
           AND lease_task.execution_state = 'in_progress' \
           AND lease.released_at IS NULL \
           AND lease.expires_at > scope_001_now() \
           AND lease_task.claimed_by_installation_ref = $2 \
         FOR UPDATE OF lease_task, lease",
    )
    .bind(submission.task_id())
    .bind(installation_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)?;
    Ok(claimed.is_some())
}

/// 逐条决定记录的处置。
///
/// `maximum_quota` 是任务给的篇数上限。**超出上限的记录照常入库**，只是把「本条超出了
/// 任务上限」记进 reason。
///
/// 这一点 2026-08-27 修正过一次：最初把超额记录判为隔离，Mog 指出那站不住——
/// **配额是「平台访问」的闸门，不是「数据入库」的闸门**。材料既然已经取回，那次访问的
/// 风险早已付掉；把它挡在语料库外并不能让访问没发生，只会让风险白付、情报白丢。真正
/// 该拦的地方在访问之前：任务的止损条件、租约到期、领任务时的当日额度过滤。
///
/// 但**超额本身必须留痕**。它是「执行端没有守住给它的边界」的证据，而 Coverage 也不能
/// 因此声称自己守住了那条边界。留痕的方式是 reason，不是把材料藏起来。
/// Validate the joint root/reply new-identity ceiling through the existing WorkOrder lineage.
/// The advisory lock serializes packages from both lanes before any material projection occurs.
async fn incremental_comment_budget_valid_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task: &Value,
    package: &linggan_contracts::ProducerCapturePackage,
) -> Result<bool, ProducerRuntimeError> {
    let Some(budget) = task.get("incrementalCommentBudget") else {
        return Ok(true);
    };
    let Some(limit) = budget["newUniqueLimit"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= 30)
    else {
        return Ok(false);
    };
    let known: std::collections::HashSet<String> = budget["knownCommentIds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let order:Option<Uuid>=sqlx::query_scalar("SELECT l.work_order_ref FROM collection_work_order_lease_task t JOIN collection_work_order_lease l USING(lease_ref)WHERE t.task_id=$1").bind(task["taskId"].as_str().and_then(|s|s.parse::<Uuid>().ok())).fetch_optional(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    let Some(order) = order else { return Ok(false) };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,44))")
        .bind(order.to_string())
        .execute(&mut **tx)
        .await
        .map_err(ProducerRuntimeError::Internal)?;
    let prior:Vec<String>=sqlx::query_scalar("SELECT DISTINCT record.value->'payload'->>'commentId' FROM collection_work_order_lease l JOIN collection_work_order_lease_task t USING(lease_ref)JOIN linggan_runtime_capture_package p ON p.task_id=t.task_id CROSS JOIN LATERAL jsonb_array_elements(p.payload->'records')WITH ORDINALITY record(value,n) JOIN linggan_runtime_record_disposition d ON d.package_ref=p.package_ref AND d.record_ordinal=record.n-1 WHERE l.work_order_ref=$1 AND p.package_kind IN('comments','replies')AND d.disposition='accepted_for_library_content'AND p.coverage->'target'->>'contentExternalId'=$2").bind(order).bind(task.pointer("/target/contentExternalId").and_then(Value::as_str)).fetch_all(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    let mut ids: std::collections::HashSet<String> =
        prior.into_iter().filter(|id| !known.contains(id)).collect();
    // Only the incremental run contract permits a repeated page. Known IDs and
    // body revisions consume no new-identity slots; regular budgets stay strict.
    let repeat_page = if known.is_empty() || task.get("collectionRunRef").is_none() { false } else {
        sqlx::query_scalar::<_,bool>("SELECT EXISTS (SELECT FROM collection_run_order o
            JOIN collection_run r USING(run_ref) WHERE o.work_order_ref=$1 AND r.discovery_reason=$2)")
          .bind(order).bind(crate::incremental_comments::MARKER)
          .fetch_one(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?
    };
    for record in package.records() {
        let Some(id) = record
            .pointer("/payload/commentId")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return Ok(false);
        };
        if known.contains(id) {
            if repeat_page { continue; }
            return Ok(false);
        }
        ids.insert(id.into());
    }
    Ok(ids.len() <= limit as usize)
}

async fn insert_record_dispositions(
    tx: &mut Transaction<'_, Postgres>,
    package: &ProducerCapturePackage,
    maximum_quota: Option<i32>,
    task_binding_valid: bool,
) -> Result<(), ProducerRuntimeError> {
    for (ordinal, record) in package.records().iter().enumerate() {
        let beyond_quota = maximum_quota
            .is_some_and(|quota| i64::try_from(ordinal).unwrap_or(i64::MAX) >= i64::from(quota));
        let media_identity_conflict =
            if task_binding_valid && package.package_kind() == "media_slots" {
                crate::material_media::identity_conflict_reason(tx, package, record).await?
            } else {
                None
            };
        let (disposition, reason) = if !task_binding_valid {
            ("quarantined", "task_package_contract_mismatch")
        } else if let Some(reason) = media_identity_conflict {
            ("quarantined", reason)
        } else if let Some(disposition) =
            crate::material_contract_validation::record_disposition(package, ordinal, record)
        {
            disposition
        } else if library_card_record(record) {
            if matches!(
                package.package_kind(),
                "discovery_search" | "profile_discovery"
            ) {
                (
                    "accepted_for_library_discovery",
                    "typed_discovery_card_identity_valid",
                )
            } else {
                (
                    "accepted_for_library_content",
                    "typed_content_card_identity_valid",
                )
            }
        } else {
            // This generic runtime does not promote opaque collector records into Evidence.
            // A later type-specific admission can use this immutable record reference.
            ("retained_uninterpreted", "typed_evidence_admission_not_run")
        };
        // 超额不改变处置，只改变理由：材料照常可用，而「它超出了任务上限」这件事留在
        // 记录上，日后可查、可显示，不需要靠翻任务规格反推。
        let reason = if beyond_quota {
            format!("{reason}__beyond_task_maximum_quota")
        } else {
            reason.to_owned()
        };
        sqlx::query("INSERT INTO linggan_runtime_record_disposition (package_ref,record_ordinal,disposition,reason) VALUES ($1,$2,$3,$4)")
            .bind(package.package_ref()).bind(i32::try_from(ordinal).expect("package record count is bounded"))
            .bind(disposition).bind(&reason).execute(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    }
    Ok(())
}

fn library_card_record(record: &Value) -> bool {
    record
        .pointer("/sourceObject/externalId")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty())
        && record.get("payload").is_some_and(Value::is_object)
}

async fn existing_submission(
    tx: &mut Transaction<'_, Postgres>,
    submission: &ProducerSubmission,
    package_hash: &str,
) -> Result<Option<RuntimeSubmissionOutcome>, ProducerRuntimeError> {
    let row = sqlx::query("SELECT task_id,attempt_id,producer_instance_id,package_hash,receipt_ref,package_ref,execution_effect,material_admission FROM linggan_runtime_submission_receipt WHERE submission_id = $1")
        .bind(submission.submission_id()).fetch_optional(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    Ok(row.map(|row| {
        let matches = row.get::<Uuid, _>("task_id") == submission.task_id()
            && row.get::<Uuid, _>("attempt_id") == submission.attempt_id()
            && row.get::<Uuid, _>("producer_instance_id") == submission.producer_instance_id()
            && row.get::<String, _>("package_hash") == package_hash;
        if !matches {
            return RuntimeSubmissionOutcome::Conflict {
                submission_id: submission.submission_id(),
            };
        }
        RuntimeSubmissionOutcome::Replay {
            submission_id: submission.submission_id(),
            receipt_ref: row.get("receipt_ref"),
            package_ref: row.get("package_ref"),
            package_kind: submission.capture_package().package_kind().to_owned(),
            execution_effect: row.get("execution_effect"),
            material_admission: row.get("material_admission"),
        }
    }))
}

async fn assert_attempt_owner(
    tx: &mut Transaction<'_, Postgres>,
    submission: &ProducerSubmission,
) -> Result<(), ProducerRuntimeError> {
    let row = sqlx::query("SELECT task_id,producer_instance_id FROM linggan_runtime_attempt WHERE attempt_id = $1 FOR UPDATE")
        .bind(submission.attempt_id()).fetch_optional(&mut **tx).await.map_err(ProducerRuntimeError::Internal)?;
    let Some(row) = row else {
        return Err(ProducerRuntimeError::RoutingNotFound);
    };
    if row.get::<Uuid, _>("task_id") != submission.task_id()
        || row.get::<Uuid, _>("producer_instance_id") != submission.producer_instance_id()
    {
        return Err(ProducerRuntimeError::AttemptIdentityMismatch);
    }
    Ok(())
}

async fn terminal_package_exists(
    tx: &mut Transaction<'_, Postgres>,
    attempt_id: Uuid,
) -> Result<bool, ProducerRuntimeError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM linggan_runtime_capture_package WHERE attempt_id = $1)",
    )
    .bind(attempt_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ProducerRuntimeError::Internal)
}

fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn processors_for_mime(mime_type: &str) -> &'static [&'static str] {
    if mime_type.starts_with("image/") {
        &["thumbnail"]
    } else if mime_type.starts_with("video/") {
        &["thumbnail", "audio_extract", "asr"]
    } else {
        &[]
    }
}
