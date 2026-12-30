//! OPS-LAUNCH-001: durable, session-bound Operations sync commands.
//!
//! A publication becomes `accepted` only when the exact-publication admission bridge writes its
//! Request → Admission → Work Order references in this same transaction.  It never invents a
//! Material, discovery finding, Package, or a second queue.
use super::*;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use linggan_intelligence::ops_ledger::{
    account_profile,
    read::{OPS_FIELD_EVIDENCE, OPS_SYNC_DETAIL_JOINS, OPS_SYNC_IMAGE_JOINS, OPS_SYNC_STATE},
    xhs_author_id, xhs_note_id,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/ops/publication-syncs", post(create))
        .route("/api/local/ops/publication-syncs/{request_ref}", get(read))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateSyncBody {
    idempotency_key: Uuid,
    publication_refs: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncReceipt {
    request_ref: Uuid,
    selected_count: usize,
    replayed: bool,
    items: Vec<SyncItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncItem {
    /// Current, visible label only. Signed URLs and off-scope titles never enter receipts.
    publication: Option<serde_json::Value>,
    needs_review: Option<bool>,
    publication_ref: Uuid,
    decision: String,
    code: String,
    acquisition_request_ref: Option<Uuid>,
    work_order_ref: Option<Uuid>,
    execution: SyncExecutionStatus,
}

/// Read-only execution facts for one immutable sync item. This never substitutes a current
/// status for the item's original admission decision, and `material_projected` is deliberately
/// not named "synced": field adoption and media are separate later consumers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncExecutionStatus {
    state: String,
    task_id: Option<Uuid>,
    attempt_id: Option<Uuid>,
    package_ref: Option<Uuid>,
    receipt_ref: Option<Uuid>,
    receipt_effect: Option<String>,
    material_ref: Option<Uuid>,
    observed_author: Option<String>,
    images: Option<SyncImages>,
    note_images: Option<NoteImages>,
}

/// Counts are scoped to this work order, only after its own detail passed the author check.
/// A previous preview or a different note version cannot advance the receipt.
#[derive(Debug, Deserialize, Serialize)]
struct SyncImages {
    observed: i64,
    available: i64,
    pending: i64,
    downloading: i64,
    retrying: i64,
    failed: i64,
    unavailable: i64,
    collecting: bool,
}

/// Work in this note's capture packages. Neither the creator avatar nor tasks for
/// unrelated content count towards the note. Completion is not a preview guarantee.
#[derive(Debug, Deserialize, Serialize)]
struct NoteImages {
    total: i64,
    completed: i64,
    pending: i64,
    failed: i64,
}

enum SyncError {
    SessionChanged,
    Invalid(&'static str),
    Conflict,
    Unavailable,
}

async fn create(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(body): Json<CreateSyncBody>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    let response = match create_in_database(database, &member, body).await {
        Ok((status, receipt)) => (status, Json(receipt)).into_response(),
        Err(error) => sync_error(error),
    };
    secure(response)
}

async fn read(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(request_ref): Path<Uuid>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::ops_api::not_connected();
    };
    let actor_scope = (member.role != "admin").then_some(member.member_ref);
    let receipt = match read_receipt(database.pool(), request_ref, actor_scope, &member).await {
        Ok(Some(receipt)) => receipt,
        Ok(None) => {
            return secure(
                (
                    StatusCode::NOT_FOUND,
                    Json(json!({"code":"ops_sync_not_found"})),
                )
                    .into_response(),
            );
        }
        Err(()) => return sync_error(SyncError::Unavailable),
    };
    secure((StatusCode::OK, Json(receipt)).into_response())
}

async fn create_in_database(
    database: &linggan_storage_postgres::Database,
    member: &super::ops_auth::AuthenticatedMember,
    body: CreateSyncBody,
) -> Result<(StatusCode, SyncReceipt), SyncError> {
    let refs = normalized_refs(body.publication_refs)?;
    let payload = payload_digest(&refs);
    let mut transaction = database
        .pool()
        .begin()
        .await
        .map_err(|_| SyncError::Unavailable)?;
    if !super::ops_auth::lock_active_member(&mut transaction, member).await.map_err(|_| SyncError::Unavailable)? {
        return Err(SyncError::SessionChanged);
    }
    lock_request(&mut transaction, body.idempotency_key).await?;
    if let Some((actor, stored_payload)) = sqlx::query_as::<_, (Uuid, Vec<u8>)>(
        "SELECT actor_member_ref,payload_sha256 FROM linggan_ops_publication_sync_request WHERE request_ref=$1",
    )
    .bind(body.idempotency_key)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?
    {
        if actor != member.member_ref || stored_payload != payload {
            return Err(SyncError::Conflict);
        }
        let receipt = read_receipt_in(&mut transaction, body.idempotency_key, true, None, member).await?;
        transaction.commit().await.map_err(|_| SyncError::Unavailable)?;
        return Ok((StatusCode::OK, receipt.expect("existing request has receipt rows")));
    }

    sqlx::query(
        "INSERT INTO linggan_ops_publication_sync_request \
         (request_ref,actor_member_ref,payload_sha256,selected_count,purpose) VALUES($1,$2,$3,$4,'ops_publication_sync')",
    )
    .bind(body.idempotency_key)
    .bind(member.member_ref)
    .bind(payload.as_slice())
    .bind(i32::try_from(refs.len()).map_err(|_| SyncError::Invalid("ops_sync_selection_invalid"))?)
    .execute(&mut *transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?;

    let duplicates: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "WITH {} SELECT publication_ref FROM ops_duplicate_notes WHERE publication_ref=ANY($1)",
        linggan_intelligence::ops_ledger::read::OPS_NOTE_IDENTITIES,
    ))).bind(&refs).fetch_all(&mut *transaction).await.map_err(|_| SyncError::Unavailable)?;
    for (index, publication_ref) in refs.iter().copied().enumerate() {
        let frozen = publication_snapshot(&mut transaction, publication_ref).await?;
        let decision = decide(&mut transaction, member, frozen, duplicates.contains(&publication_ref)).await?;
        sqlx::query(
            "INSERT INTO linggan_ops_publication_sync_item \
             (sync_item_ref,request_ref,ordinal,requested_publication_ref,publication_ref,account_ref,domain_ref, \
              platform,expected_content_id,expected_author_id,publication_version,locator_sha256,decision,decision_code, \
              acquisition_request_ref,work_order_ref) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
        )
        .bind(Uuid::new_v4())
        .bind(body.idempotency_key)
        .bind(i32::try_from(index + 1).map_err(|_| SyncError::Invalid("ops_sync_selection_invalid"))?)
        .bind(publication_ref)
        .bind(decision.publication_ref)
        .bind(decision.account_ref)
        .bind(decision.domain_ref)
        .bind(decision.platform)
        .bind(decision.content_id)
        .bind(decision.author_id)
        .bind(decision.publication_version)
        .bind(decision.locator_sha256)
        .bind(decision.decision)
        .bind(decision.code)
        .bind(decision.acquisition_request_ref)
        .bind(decision.work_order_ref)
        .execute(&mut *transaction)
        .await
        .map_err(|_| SyncError::Unavailable)?;
    }
    let receipt = read_receipt_in(&mut transaction, body.idempotency_key, false, None, member)
        .await?
        .expect("new request has receipt rows");
    transaction
        .commit()
        .await
        .map_err(|_| SyncError::Unavailable)?;
    Ok((StatusCode::CREATED, receipt))
}

fn normalized_refs(mut refs: Vec<Uuid>) -> Result<Vec<Uuid>, SyncError> {
    if refs.is_empty() || refs.len() > 200 {
        return Err(SyncError::Invalid("ops_sync_selection_invalid"));
    }
    refs.sort_unstable();
    if refs.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(SyncError::Invalid("ops_sync_selection_duplicate"));
    }
    Ok(refs)
}

fn payload_digest(refs: &[Uuid]) -> [u8; 32] {
    let json = serde_json::to_vec(&json!({"publicationRefs": refs})).expect("UUID JSON serializes");
    Sha256::digest(json).into()
}

async fn lock_request(
    transaction: &mut Transaction<'_, Postgres>,
    request_ref: Uuid,
) -> Result<(), SyncError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(request_ref.to_string())
        .execute(&mut **transaction)
        .await
        .map_err(|_| SyncError::Unavailable)?;
    Ok(())
}

struct FrozenPublication {
    publication_ref: Uuid,
    account_ref: Option<Uuid>,
    domain_ref: Option<Uuid>,
    platform: String,
    content_id: Option<String>,
    content_id_state: String,
    author_id: Option<String>,
    publication_version: Option<i64>,
    locator_ref: Option<Uuid>,
    locator_sha256: Option<Vec<u8>>,
    is_native: bool,
    registered_url: String,
    canonical_url: String,
    profile_url: Option<String>,
    active: bool,
}

async fn publication_snapshot(
    transaction: &mut Transaction<'_, Postgres>,
    publication_ref: Uuid,
) -> Result<Option<FrozenPublication>, SyncError> {
    let row = sqlx::query(
        "SELECT publication.publication_ref,publication.account_ref, \
                COALESCE(publication.native_business_domain_ref,account.domain_ref) AS domain_ref, \
                publication.platform,COALESCE(locator.expected_content_id,publication.platform_content_id) AS content_id, \
                CASE WHEN locator.locator_ref IS NULL THEN publication.content_id_state ELSE 'operator_execution_locator' END AS content_id_state, \
                COALESCE(locator.expected_author_id,account.platform_user_id) AS author_id,publication.native_version AS publication_version, \
                locator.locator_ref,locator.locator_sha256, \
                publication.source_system='linggan_native' AS is_native, \
                publication.publication_url AS registered_url,publication.canonical_url, \
                CASE WHEN profile.version IS NULL THEN account.profile_url ELSE profile.profile_url END AS profile_url, \
                CASE WHEN publication.source_system='linggan_native' \
                     THEN publication.native_record_state='active' \
                     ELSE publication.legacy_effective_publication END AS active \
         FROM linggan_ops_publication publication \
         LEFT JOIN linggan_ops_account account ON account.account_ref=publication.account_ref \
         LEFT JOIN linggan_ops_imported_account_profile_current profile ON profile.account_ref=account.account_ref \
         LEFT JOIN LATERAL ( \
             SELECT source.locator_ref,source.expected_content_id,source.expected_author_id,source.locator_sha256 \
               FROM linggan_ops_publication_execution_locator source \
              WHERE source.publication_ref=publication.publication_ref \
                AND source.publication_version=publication.native_version \
              ORDER BY source.provided_at DESC,source.locator_ref DESC LIMIT 1 \
         ) locator ON publication.source_system='linggan_native' \
         WHERE publication.publication_ref=$1 FOR SHARE OF publication",
    )
    .bind(publication_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?;
    row.map(|row| {
        Ok(FrozenPublication {
            publication_ref: row.try_get("publication_ref")?,
            account_ref: row.try_get("account_ref")?,
            domain_ref: row.try_get("domain_ref")?,
            platform: row.try_get("platform")?,
            content_id: row.try_get("content_id")?,
            content_id_state: row.try_get("content_id_state")?,
            author_id: row.try_get("author_id")?,
            publication_version: row.try_get("publication_version")?,
            locator_ref: row.try_get("locator_ref")?,
            locator_sha256: row.try_get("locator_sha256")?,
            is_native: row.try_get("is_native")?,
            registered_url: row.try_get("registered_url")?,
            canonical_url: row.try_get("canonical_url")?,
            profile_url: row.try_get("profile_url")?,
            active: row.try_get("active")?,
        })
    }).transpose().map_err(|_: sqlx::Error| SyncError::Unavailable)
}

// Short links are resolved by reading the redirect only. Never visit the work or
// infer its author from a search result or from the URL of the selected work.
// Imported profile cells may contain the full Douyin share message. Keep the
// stored text intact and require exactly one URL before the usual host checks.
fn douyin_profile_link(value: &str) -> Option<&str> {
    let mut links = value
        .split_whitespace()
        .filter(|word| word.starts_with("https://") || word.starts_with("http://"));
    let link = links.next()?;
    links.next().is_none().then_some(link)
}

#[test]
fn douyin_profile_share_requires_one_link() {
    let link = "https://v.douyin.com/example/";
    let text = format!("长按复制此条消息，打开抖音搜索，查看TA的更多作品。 {link}");
    assert_eq!(douyin_profile_link(&text), Some(link));
    assert_eq!(douyin_profile_link(link), Some(link));
    assert_eq!(douyin_profile_link("无链接"), None);
    assert_eq!(douyin_profile_link(&format!("{text} {link}")), None);
}

async fn douyin_destination(value: &str) -> Option<url::Url> {
    let mut url = url::Url::parse(value).ok()?;
    if !account_profile::is_standard_web_url(&url) { return None; }
    if url.host_str() == Some("v.douyin.com") {
        url.set_scheme("https").ok()?;
        let redirect = account_profile::redirect_location(&url).await?;
        url = url.join(&redirect).ok()?;
    }
    (account_profile::is_standard_web_url(&url)
        && matches!(url.host_str(), Some("douyin.com" | "www.douyin.com" | "www.iesdouyin.com" | "iesdouyin.com")))
        .then_some(url)
}

fn douyin_content(url: &url::Url) -> Option<String> {
    let path = url.path().strip_prefix("/share").unwrap_or(url.path());
    let id = path.strip_prefix("/video/").or_else(|| path.strip_prefix("/note/"))
        .and_then(|rest| rest.split('/').next()).map(str::to_owned);
    let mut ids = id.into_iter().chain(url.query_pairs()
        .filter(|(key, _)| key == "modal_id").map(|(_, value)| value.into_owned()));
    let id = ids.next()?;
    ((15..=22).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit())
        && ids.all(|other| other == id)).then_some(id)
}

fn douyin_author(url: &url::Url) -> Option<String> {
    let path = url.path().strip_prefix("/share").unwrap_or(url.path());
    let id = path.strip_prefix("/user/")?.split('/').next()?;
    (!id.is_empty() && id != "self" && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
        .then(|| id.to_owned())
}

/// The operator's sync click selects a saved publication. A signed registration link can be
/// frozen like an explicitly entered locator; the browser still has to prove both identities.
async fn prepare_saved_locator(
    transaction: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
    account_ref: Uuid,
    frozen: &mut FrozenPublication,
) -> Result<(), SyncError> {
    if !frozen.is_native {
        return Ok(());
    }
    let douyin = frozen.platform == "douyin";
    if frozen.locator_ref.is_some() {
        // Profile modal links do not carry media type. A successful prior photo
        // projection proves the direct route without opening another page.
        if !douyin { return Ok(()); }
        let (Some(content), Some(author), Some(version)) = (
            frozen.content_id.clone(), frozen.author_id.clone(), frozen.publication_version,
        ) else { return Ok(()); };
        let video = Sha256::digest(format!("https://www.douyin.com/video/{content}"));
        if frozen.locator_sha256.as_deref() != Some(video.as_slice()) {
            return Ok(());
        }
        let photo: bool = sqlx::query_scalar(
            "SELECT EXISTS (
             SELECT 1 FROM linggan_ops_publication_material_projection pr
             JOIN collection_work_order_ops_publication_target target USING(work_order_ref, publication_ref, publication_version)
             JOIN linggan_runtime_capture_package cp ON cp.package_ref=pr.package_ref
             WHERE pr.publication_ref=$1 AND pr.publication_version=$2
               AND target.content_external_id=$3 AND target.author_external_id=$4
               AND cp.platform='douyin' AND cp.package_kind='content_detail'
               AND (cp.payload->'records'->pr.record_ordinal->'payload') @>
                   jsonb_build_object('type','normal','dataSource','douyin_note_detail_dom',
                                      'canonicalUrl','https://www.douyin.com/note/' || $3,
                                      'platformContentId',$3,'authorId',$4)
         )",
        )
        .bind(frozen.publication_ref)
        .bind(version)
        .bind(&content)
        .bind(&author)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| SyncError::Unavailable)?;
        if photo {
            let url = format!("https://www.douyin.com/note/{content}");
            save_execution_locator(transaction, member_ref, account_ref, frozen, &url, "accepted_douyin_detail").await?;
        }
        return Ok(());
    }
    let resolved = if douyin {
        let registered = douyin_destination(&frozen.registered_url).await;
        let canonical = if frozen.canonical_url == frozen.registered_url {
            registered.clone()
        } else {
            douyin_destination(&frozen.canonical_url).await
        };
        Some((registered, canonical))
    } else { None };
    let (registered_id, canonical_id) = match &resolved {
        Some((first, second)) => (first.as_ref().and_then(douyin_content), second.as_ref().and_then(douyin_content)),
        None => (xhs_note_id(&frozen.registered_url), xhs_note_id(&frozen.canonical_url)),
    };
    let Some(content) = registered_id.as_ref().or(canonical_id.as_ref()) else {
        return Ok(());
    };
    if registered_id.iter().chain(&canonical_id).chain(&frozen.content_id).any(|known| known != content) {
        frozen.content_id_state = "conflict".into();
        return Ok(());
    }
    frozen.content_id = Some(content.clone());
    frozen.content_id_state = if registered_id.is_some() {
        "parsed_publication_url"
    } else {
        "parsed_canonical_url"
    }.into();
    frozen.author_id = if douyin {
        match frozen.profile_url.as_deref().and_then(douyin_profile_link) {
            Some(link) => douyin_destination(link).await.as_ref().and_then(douyin_author),
            None => None,
        }
    } else {
        xhs_author_id(frozen.author_id.as_deref(), frozen.profile_url.as_deref())
    };
    if frozen.publication_version.is_none() || frozen.author_id.is_none() {
        return Ok(());
    }
    let (signed, validation) = if let Some((first, second)) = resolved {
        let note = first.iter().chain(&second).any(|url| url.path().starts_with("/note/") || url.path().starts_with("/share/note/"));
        let kind = if note { "note" } else { "video" };
        (format!("https://www.douyin.com/{kind}/{content}"), "accepted_douyin_detail")
    } else {
        let Some(value) = linggan_intelligence::ops_ledger::signed_xhs_note(
            &frozen.registered_url, &frozen.canonical_url, Some(content),
        ) else { return Ok(()); };
        (value.to_owned(), "accepted_xhs_signed_locator")
    };
    save_execution_locator(transaction, member_ref, account_ref, frozen, &signed, validation).await
}

async fn save_execution_locator(
    transaction: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
    account_ref: Uuid,
    frozen: &mut FrozenPublication,
    signed: &str,
    validation: &str,
) -> Result<(), SyncError> {
    let (Some(content), Some(author), Some(version)) = (
        frozen.content_id.as_deref(), frozen.author_id.as_deref(), frozen.publication_version,
    ) else { return Ok(()); };
    let digest = Sha256::digest(signed.as_bytes());
    let locator = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO linggan_ops_publication_execution_locator
         (locator_ref,publication_ref,account_ref,platform,expected_content_id,expected_author_id,
          publication_version,locator_url,locator_sha256,provided_by_member_ref,validation_state)
         VALUES($1,$2,$3,$10,$4,$5,$6,$7,$8,$9,$11)
         ON CONFLICT (publication_ref,publication_version,locator_sha256) DO NOTHING RETURNING locator_ref",
    )
    .bind(Uuid::new_v4())
    .bind(frozen.publication_ref)
    .bind(account_ref)
    .bind(content)
    .bind(author)
    .bind(version)
    .bind(signed)
    .bind(digest.as_slice())
    .bind(member_ref)
    .bind(&frozen.platform)
    .bind(validation)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?;
    if let Some(locator_ref) = locator {
        frozen.locator_ref = Some(locator_ref);
        frozen.locator_sha256 = Some(digest.to_vec());
    } else {
        // A retry must match the entire current binding, including the expected author.
        frozen.locator_ref = sqlx::query_scalar(
            "SELECT locator_ref FROM linggan_ops_publication_execution_locator
             WHERE publication_ref=$1 AND publication_version=$2 AND locator_sha256=$3
               AND account_ref=$4 AND expected_content_id=$5 AND expected_author_id=$6",
        )
        .bind(frozen.publication_ref)
        .bind(version)
        .bind(digest.as_slice())
        .bind(account_ref)
        .bind(content)
        .bind(author)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|_| SyncError::Unavailable)?;
        frozen.locator_sha256 = frozen.locator_ref.map(|_| digest.to_vec());
    }
    Ok(())
}

struct Decision {
    publication_ref: Option<Uuid>,
    account_ref: Option<Uuid>,
    domain_ref: Option<Uuid>,
    platform: Option<String>,
    content_id: Option<String>,
    author_id: Option<String>,
    publication_version: Option<i64>,
    locator_sha256: Option<Vec<u8>>,
    decision: &'static str,
    code: &'static str,
    acquisition_request_ref: Option<Uuid>,
    work_order_ref: Option<Uuid>,
}

async fn decide(
    transaction: &mut Transaction<'_, Postgres>,
    member: &super::ops_auth::AuthenticatedMember,
    frozen: Option<FrozenPublication>,
    duplicate: bool,
) -> Result<Decision, SyncError> {
    let Some(mut frozen) = frozen else {
        return Ok(Decision::invalid("ops_sync_publication_not_found"));
    };
    let mut base = Decision {
        publication_ref: Some(frozen.publication_ref),
        account_ref: frozen.account_ref,
        domain_ref: frozen.domain_ref,
        platform: Some(frozen.platform.clone()),
        content_id: frozen.content_id.clone(),
        author_id: frozen.author_id.clone(),
        publication_version: frozen.publication_version,
        locator_sha256: frozen.locator_sha256.clone(),
        decision: "blocked",
        code: "ops_sync_execution_bridge_not_ready",
        acquisition_request_ref: None,
        work_order_ref: None,
    };
    let Some(account_ref) = frozen.account_ref else {
        return Ok(Decision { decision: "invalid", code: "ops_sync_account_unassigned", ..base });
    };
    if !frozen.active {
        return Ok(Decision { decision: "invalid", code: "ops_sync_publication_inactive", ..base });
    }
    if !can_write_account(transaction, member, account_ref).await? {
        return Ok(Decision { decision: "forbidden", code: "ops_sync_forbidden", ..base });
    }
    if frozen.domain_ref.is_none() {
        return Ok(Decision { code: "ops_sync_domain_unassigned", ..base });
    }
    if duplicate {
        return Ok(Decision { decision: "conflict", code: "ops_sync_duplicate_note", ..base });
    }
    prepare_saved_locator(transaction, member.member_ref, account_ref, &mut frozen).await?;
    base.content_id = frozen.content_id.clone();
    base.author_id = frozen.author_id.clone();
    base.locator_sha256 = frozen.locator_sha256.clone();
    if frozen.content_id_state == "conflict" {
        return Ok(Decision { decision: "conflict", code: "ops_sync_content_identity_conflict", ..base });
    }
    if frozen.content_id_state != "parsed_publication_url"
        && frozen.content_id_state != "parsed_canonical_url"
        && frozen.content_id_state != "operator_execution_locator"
    {
        return Ok(Decision { code: "ops_sync_content_identity_unresolved", ..base });
    }
    if frozen.author_id.is_none() {
        return Ok(Decision { code: "ops_sync_author_identity_unresolved", ..base });
    }
    if frozen.locator_ref.is_none() {
        return Ok(Decision { code: "ops_sync_execution_locator_unavailable", ..base });
    }
    if frozen.publication_version.is_none() {
        return Ok(Decision { code: "ops_sync_publication_version_unavailable", ..base });
    }
    admit_publication(transaction, frozen, base).await
}

async fn admit_publication(
    transaction: &mut Transaction<'_, Postgres>,
    frozen: FrozenPublication,
    base: Decision,
) -> Result<Decision, SyncError> {
    let (
        Some(domain_ref),
        Some(content_external_id),
        Some(author_external_id),
        Some(publication_version),
        Some(locator_ref),
    ) = (
        frozen.domain_ref,
        frozen.content_id.as_deref(),
        frozen.author_id.as_deref(),
        frozen.publication_version,
        frozen.locator_ref,
    )
    else {
        return Ok(base);
    };
    // Use the same evidence predicate as dispatch. Only the rejected URL is blocked,
    // so a fresh share of this exact note can immediately qualify.
    let rejected = linggan_evidence::rejected_locator_predicate("encode($1::bytea,'hex')");
    if sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!("SELECT {rejected}")))
        .bind(&frozen.locator_sha256)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| SyncError::Unavailable)?
    {
        return Ok(Decision { code: "ops_sync_link_rejected", ..base });
    }
    let outcome = linggan_evidence::request_and_admit_exact_ops_publication_in_transaction(
        transaction,
        domain_ref,
        "ops_publication_sync",
        &linggan_evidence::OpsPublicationExactTarget {
            publication_ref: frozen.publication_ref,
            publication_version,
            locator_ref,
            content_external_id: content_external_id.to_owned(),
            author_external_id: author_external_id.to_owned(),
        },
    )
    .await
    .map_err(|_| SyncError::Unavailable)?;
    let accepted = matches!(outcome.outcome, linggan_contracts::AdmissionOutcome::Admitted { .. });
    let existing = matches!(outcome.outcome, linggan_contracts::AdmissionOutcome::Merge { .. });
    Ok(Decision {
        decision: if accepted {
            "accepted"
        } else if existing {
            "existing"
        } else {
            "blocked"
        },
        code: outcome.reason_code,
        acquisition_request_ref: (accepted || existing).then_some(outcome.request_ref),
        work_order_ref: outcome.work_order_ref,
        ..base
    })
}

impl Decision {
    fn invalid(code: &'static str) -> Self {
        Self {
            publication_ref: None,
            account_ref: None,
            domain_ref: None,
            platform: None,
            content_id: None,
            author_id: None,
            publication_version: None,
            locator_sha256: None,
            decision: "invalid",
            code,
            acquisition_request_ref: None,
            work_order_ref: None,
        }
    }
}

async fn can_write_account(
    transaction: &mut Transaction<'_, Postgres>,
    member: &super::ops_auth::AuthenticatedMember,
    account_ref: Uuid,
) -> Result<bool, SyncError> {
    if member.role == "admin" {
        return Ok(true);
    }
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT current_responsible_member_ref FROM linggan_ops_account WHERE account_ref=$1 FOR SHARE",
    )
    .bind(account_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?
    .flatten();
    let Some(owner) = owner else { return Ok(false) };
    if owner == member.member_ref {
        return Ok(true);
    }
    if member.role != "lead" {
        return Ok(false);
    }
    sqlx::query_scalar(
        "WITH latest AS (SELECT DISTINCT ON (member_ref) member_ref,group_ref,action \
                         FROM linggan_ops_group_membership_event WHERE member_ref IN ($1,$2) \
                         ORDER BY member_ref,occurred_at DESC,event_ref DESC) \
         SELECT EXISTS (SELECT 1 FROM latest actor JOIN latest owner ON actor.group_ref=owner.group_ref \
                        JOIN linggan_ops_group group_row ON group_row.group_ref=actor.group_ref \
                        JOIN linggan_ops_member current_owner ON current_owner.member_ref=owner.member_ref AND current_owner.state='active' \
                        WHERE actor.member_ref=$1 AND owner.member_ref=$2 AND actor.action='joined' \
                          AND owner.action='joined' AND group_row.state='active')",
    )
    .bind(member.member_ref)
    .bind(owner)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)
}

async fn read_receipt(
    pool: &sqlx::PgPool,
    request_ref: Uuid,
    actor_scope: Option<Uuid>,
    viewer: &super::ops_auth::AuthenticatedMember,
) -> Result<Option<SyncReceipt>, ()> {
    let mut transaction = pool.begin().await.map_err(|_| ())?;
    let receipt = read_receipt_in(&mut transaction, request_ref, false, actor_scope, viewer)
        .await
        .map_err(|_| ())?;
    transaction.commit().await.map_err(|_| ())?;
    Ok(receipt)
}

async fn read_receipt_in(
    transaction: &mut Transaction<'_, Postgres>,
    request_ref: Uuid,
    replayed: bool,
    actor_scope: Option<Uuid>,
    viewer: &super::ops_auth::AuthenticatedMember,
) -> Result<Option<SyncReceipt>, SyncError> {
    let selected_count: Option<i32> = sqlx::query_scalar(
        "SELECT selected_count FROM linggan_ops_publication_sync_request \
         WHERE request_ref=$1 AND ($2::uuid IS NULL OR actor_member_ref=$2)",
    )
    .bind(request_ref)
    .bind(actor_scope)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?;
    let Some(selected_count) = selected_count else {
        return Ok(None);
    };
    let members = super::ops_api::member_scope(&mut **transaction, viewer)
        .await.map_err(|_| SyncError::Unavailable)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT label.publication,label.needs_review,
                item.requested_publication_ref,item.decision,item.decision_code, \
                item.acquisition_request_ref,item.work_order_ref,{OPS_SYNC_STATE} AS sync_state,
                task.task_id,attempt.attempt_id,package.package_ref,receipt.receipt_ref,receipt.execution_effect,
                projection.content_public_ref,author_conflict.observed_name,images.counts AS images,note_images.summary AS note_images
           FROM linggan_ops_publication_sync_item item
           {OPS_SYNC_DETAIL_JOINS}
           {OPS_SYNC_IMAGE_JOINS}
           LEFT JOIN LATERAL (
             SELECT jsonb_build_object(
               'total',count(*),'completed',count(*) FILTER (WHERE job.state='completed'),
               'pending',count(*) FILTER (WHERE job.state IN ('pending','leased','retry_wait')),
               'failed',count(*) FILTER (WHERE job.state='terminal')
             ) AS summary
             FROM (SELECT DISTINCT mp.package_ref FROM linggan_ops_publication_media_projection mp
                   WHERE mp.work_order_ref=item.work_order_ref AND mp.publication_ref=item.publication_ref
                     AND mp.publication_version=item.publication_version) media_packages
             JOIN linggan_media_observation obs USING(package_ref)
             JOIN linggan_media_slot slot USING(slot_key)
             JOIN linggan_media_acquisition_work job USING(observation_ref)
             WHERE slot.platform=item.platform AND slot.content_external_id=item.expected_content_id
               AND slot.role IN ('image','cover')
             HAVING count(*) > 0
           ) note_images ON images.counts IS NOT NULL
           LEFT JOIN LATERAL (
             SELECT jsonb_build_object(
                      'ref',p.publication_ref,'platform',p.platform,'accountRef',a.account_ref,'accountName',a.account_name,
                      'businessDate',coalesce(p.published_business_date,p.native_published_on)::text,
                      'title',CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                                   ELSE title.value END) AS publication,
                    CASE WHEN evidence.platform_at IS NOT NULL OR evidence.publication_time_text IS NOT NULL OR evidence.platform_likes IS NOT NULL
                            OR evidence.platform_collects IS NOT NULL OR evidence.platform_comments IS NOT NULL THEN
                    ((evidence.platform_at AT TIME ZONE 'Asia/Shanghai')::date <> coalesce(p.published_business_date,p.native_published_on)
                    OR left(evidence.publication_time_text,10) <> coalesce(p.published_business_date,p.native_published_on)::text
                    OR (evidence.platform_likes IS NOT NULL AND edit.field_overrides ? 'likes'
                        AND (edit.field_overrides->>'likes')::bigint IS DISTINCT FROM evidence.platform_likes)
                    OR (evidence.platform_collects IS NOT NULL AND edit.field_overrides ? 'collects'
                        AND (edit.field_overrides->>'collects')::bigint IS DISTINCT FROM evidence.platform_collects)
                    OR (evidence.platform_comments IS NOT NULL AND edit.field_overrides ? 'comments'
                        AND (edit.field_overrides->>'comments')::bigint IS DISTINCT FROM evidence.platform_comments)
                    ) IS TRUE END AS needs_review
             FROM linggan_ops_publication p
             JOIN linggan_ops_account a ON a.account_ref=p.account_ref
             LEFT JOIN linggan_ops_publication_operator_current edit ON edit.publication_ref=p.publication_ref
             LEFT JOIN LATERAL (SELECT projection.projection_ref) observation ON true
             {OPS_FIELD_EVIDENCE}
             LEFT JOIN LATERAL (
                SELECT CASE WHEN f.disposition='adopted' THEN f.value_text END AS value
                  FROM linggan_ops_publication_field_adoption f
                 WHERE f.publication_ref=p.publication_ref AND f.field_name='title'
                   AND (f.publication_version IS NOT DISTINCT FROM p.native_version OR f.source_kind='native_registration')
                 ORDER BY (f.publication_version IS NOT DISTINCT FROM p.native_version) DESC,
                          f.observed_at::timestamptz DESC,f.created_at DESC,f.adoption_ref DESC LIMIT 1
             ) title ON true
             WHERE item.decision<>'forbidden' AND p.publication_ref=item.publication_ref
               AND p.native_version IS NOT DISTINCT FROM item.publication_version
               AND linggan_ops_publication_visible(p,a,$2::uuid[],$3::uuid)
           ) label ON true
          WHERE item.request_ref=$1 ORDER BY item.ordinal",
    )))
    .bind(request_ref)
    .bind(members)
    .bind(viewer.member_ref)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| SyncError::Unavailable)?;
    Ok(Some(SyncReceipt {
        request_ref,
        selected_count: usize::try_from(selected_count).map_err(|_| SyncError::Unavailable)?,
        replayed,
        items: rows.iter().map(receipt_item).collect::<Result<_, _>>()
            .map_err(|_| SyncError::Unavailable)?,
    }))
}

fn receipt_item(row: &sqlx::postgres::PgRow) -> Result<SyncItem, sqlx::Error> {
    Ok(SyncItem {
        publication: row.try_get("publication")?,
        needs_review: row.try_get("needs_review")?,
        publication_ref: row.try_get("requested_publication_ref")?,
        decision: row.try_get("decision")?,
        code: row.try_get("decision_code")?,
        acquisition_request_ref: row.try_get("acquisition_request_ref")?,
        work_order_ref: row.try_get("work_order_ref")?,
        execution: SyncExecutionStatus {
            state: row.try_get("sync_state")?,
            task_id: row.try_get("task_id")?,
            attempt_id: row.try_get("attempt_id")?,
            package_ref: row.try_get("package_ref")?,
            receipt_ref: row.try_get("receipt_ref")?,
            receipt_effect: row.try_get("execution_effect")?,
            material_ref: row.try_get("content_public_ref")?,
            observed_author: row.try_get("observed_name")?,
            note_images: row.try_get::<Option<sqlx::types::Json<NoteImages>>, _>("note_images")?.map(|json| json.0),
            images: row.try_get::<Option<sqlx::types::Json<SyncImages>>, _>("images")?.map(|json| json.0),
        },
    })
}

fn secure(mut response: Response) -> Response {
    super::ops_auth::secure_headers(&mut response);
    response
}

fn sync_error(error: SyncError) -> Response {
    let (status, code) = match error {
        SyncError::SessionChanged => (StatusCode::UNAUTHORIZED, "ops_auth_session_required"),
        SyncError::Invalid(code) => (StatusCode::UNPROCESSABLE_ENTITY, code),
        SyncError::Conflict => (StatusCode::CONFLICT, "ops_sync_request_conflict"),
        SyncError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "ops_sync_unavailable"),
    };
    secure((status, Json(json!({"code": code}))).into_response())
}
