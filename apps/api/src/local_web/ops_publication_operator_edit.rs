use super::*;
use serde_json::Map;
use sqlx::Row;

const INVALID: &str = "ops_native_publication_edit_invalid";
const OVERRIDES: [&str; 4] = ["title", "likes", "collects", "comments"];

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ChangeRequest {
    request_id: Uuid,
    expected_version: i64,
    action: String,
    #[serde(default)]
    changes: Map<String, Value>,
}

struct Registration {
    account_ref: Option<Uuid>,
    source_system: String,
    native_record_state: Option<String>,
    native_business_domain_ref: Option<Uuid>,
    platform: String,
    url: String,
    canonical_url: String,
    previous_registration: Value,
    active_visible: bool,
}

struct Edit {
    account: Option<Uuid>,
    date: Option<String>,
    url: Option<String>,
    fields: Map<String, Value>,
    views: Option<PreparedViewReport>,
    rate: Option<Option<i32>>,
}

impl Edit {
    fn parse(changes: &Map<String, Value>) -> Result<Self, WriteError> {
        let mut edit = Self {
            account: None,
            date: None,
            url: None,
            fields: Map::new(),
            views: None,
            rate: None,
        };
        if changes.is_empty() {
            return Err(WriteError::Invalid(INVALID));
        }
        for (key, value) in changes {
            match key.as_str() {
                "accountRef" => {
                    edit.account = value.as_str().and_then(|value| Uuid::parse_str(value).ok());
                    if edit.account.is_none() {
                        return Err(WriteError::Invalid(INVALID));
                    }
                }
                "publicationUrl" => {
                    edit.url = Some(required_url(
                        value.as_str().ok_or(WriteError::Invalid(INVALID))?,
                    )?);
                }
                "publishedOn" => {
                    let date = value.as_str().ok_or(WriteError::Invalid(INVALID))?;
                    edit.date = publication_date(None, Some(date.to_owned()))?.2;
                }
                "title" => {
                    let title = if value.is_null() {
                        None
                    } else {
                        optional(
                            Some(
                                value
                                    .as_str()
                                    .ok_or(WriteError::Invalid(INVALID))?
                                    .to_owned(),
                            ),
                            1_000,
                        )?
                    };
                    edit.fields.insert(key.clone(), json!(title));
                }
                "likes" | "collects" | "comments" => {
                    edit.fields.insert(key.clone(), json!(count(value)?));
                }
                "views" => {
                    let view = value.as_object().ok_or(WriteError::Invalid(INVALID))?;
                    let amount = count(view.get("value").ok_or(WriteError::Invalid(INVALID))?)?;
                    let as_of = view
                        .get("asOf")
                        .and_then(Value::as_str)
                        .ok_or(WriteError::Invalid(INVALID))?;
                    if view.len() != 2 || !has_offset_timestamp(as_of) {
                        return Err(WriteError::Invalid(INVALID));
                    }
                    edit.views = Some(PreparedViewReport {
                        report_kind: if amount.is_some() { "value" } else { "cleared" }.to_owned(),
                        view_count: amount,
                        as_of: as_of.trim().to_owned(),
                    });
                }
                "rateBps" => {
                    let rate = count(value)?;
                    if rate.is_some_and(|rate| rate > 10_000) {
                        return Err(WriteError::Invalid(INVALID));
                    }
                    edit.rate = Some(rate.map(|rate| rate as i32));
                }
                _ => return Err(WriteError::Invalid(INVALID)),
            }
        }
        Ok(edit)
    }

    fn changes_registration_or_adopted_metrics(&self) -> bool {
        self.account.is_some()
            || self.date.is_some()
            || self.url.is_some()
            || !self.fields.is_empty()
    }
}

fn count(value: &Value) -> Result<Option<i64>, WriteError> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_i64()
        .filter(|value| (0..=9_007_199_254_740_991).contains(value))
        .map(Some)
        .ok_or(WriteError::Invalid(INVALID))
}

pub(super) async fn change_publication(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(publication_ref): Path<Uuid>,
    Json(body): Json<ChangeRequest>,
) -> Response {
    let member = match super::super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::super::ops_api::not_connected();
    };
    match write(database, member, publication_ref, body).await {
        Ok((status, receipt)) => receipt_response(status, receipt),
        Err(error) => write_error(error),
    }
}

async fn write(
    database: &linggan_storage_postgres::Database,
    member: super::super::ops_auth::AuthenticatedMember,
    publication_ref: Uuid,
    body: ChangeRequest,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let kind = match body.action.as_str() {
        "edit" => "publication_update",
        "delete" => "publication_revoke",
        "restore" => "publication_restore",
        _ => return Err(WriteError::Invalid(INVALID)),
    };
    let request = body.request_id;
    let digest = digest(json!({"publicationRef": publication_ref, "body": &body}));
    let edit = match (body.action.as_str(), body.changes.is_empty(), body.expected_version > 0) {
        ("edit", false, true) => Edit::parse(&body.changes).map(Some),
        ("delete" | "restore", true, true) => Ok(None),
        _ => Err(WriteError::Invalid(INVALID)),
    };
    let edit = match edit {
        Ok(edit) => edit,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request, kind, &digest, code).await;
        }
        Err(error) => return Err(error),
    };

    let command = WriteCommand::new(request, kind, &member, &digest);
    let mut tx = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((status_for(&receipt), receipt)),
    };

    let requested_account = edit.as_ref().and_then(|edit| edit.account);
    let (account_before_lock, row) = lock_registration(&mut tx, &member, publication_ref, requested_account).await?;
    let Some(row) = row else {
        return command
            .rejected(tx, Some(publication_ref), None, "ops_native_publication_not_found", StatusCode::NOT_FOUND)
            .await;
    };
    if row.account_ref != account_before_lock {
        return command
            .rejected(tx, Some(publication_ref), None, "ops_native_publication_account_changed", StatusCode::CONFLICT)
            .await;
    }
    let Some(account_ref) = row.account_ref else {
        return command
            .rejected(
                tx,
                Some(publication_ref),
                None,
                "ops_native_account_unassigned",
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
    };
    // Hold the source account and, on a transfer, the destination until the receipt commits.
    let source_account = account_for_publication(&mut tx, account_ref).await?;
    let authorized = can_write_account(&mut tx, &member, account_ref).await?;
    let restoring = body.action == "restore";
    let visible = if restoring { row.native_record_state.as_deref() == Some("revoked") } else { row.active_visible };
    if source_account.is_none() || !authorized || !visible {
        return command.rejected(tx, Some(publication_ref), None, "ops_native_forbidden", StatusCode::FORBIDDEN).await;
    }
    if row.source_system != "linggan_native" && edit.as_ref().is_none_or(Edit::changes_registration_or_adopted_metrics)
    {
        return command
            .rejected(tx, Some(publication_ref), None, "ops_native_publication_import_readonly", StatusCode::CONFLICT)
            .await;
    }
    let previous: Option<(i64, Value)> = sqlx::query_as(
        "SELECT version,field_overrides FROM linggan_ops_publication_operator_change
         WHERE publication_ref=$1 ORDER BY version DESC LIMIT 1",
    )
    .bind(publication_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let (current, overrides) = previous.unwrap_or((1, json!({})));
    if current != body.expected_version {
        return command.stale_for(tx, publication_ref, current, "ops_native_version_stale").await;
    }
    let account = requested_account.filter(|account| *account != account_ref);
    let change =
        PublicationChange { publication_ref, row, account_ref, account, current, overrides, restoring, edit, body };
    apply_edit(tx, &command, change).await
}

struct PublicationChange {
    publication_ref: Uuid,
    row: Registration,
    account_ref: Uuid,
    account: Option<Uuid>,
    current: i64,
    overrides: Value,
    restoring: bool,
    edit: Option<Edit>,
    body: ChangeRequest,
}

async fn apply_edit(
    mut tx: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    change: PublicationChange,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let PublicationChange { publication_ref, ref row, account_ref, account, current, restoring, ref edit, .. } = change;
    let member = command.member;
    if let Some(account) = account {
        let compatible =
            account_for_publication(&mut tx, account).await?.is_some_and(|(platform, domain, active, responsible)| {
                active
                    && platform == row.platform
                    && Some(domain) == row.native_business_domain_ref
                    && responsible == Some(member.member_ref)
            });
        if !compatible {
            return command
                .rejected(
                    tx,
                    Some(publication_ref),
                    None,
                    "ops_native_publication_account_invalid",
                    StatusCode::CONFLICT,
                )
                .await;
        }
    }
    let url = edit.as_ref().and_then(|edit| edit.url.clone()).filter(|url| *url != row.url);
    let note = if restoring || account.is_some() || url.is_some() {
        let (next_url, next_canonical) =
            url.as_deref().map_or((row.url.as_str(), row.canonical_url.as_str()), |url| (url, url));
        let note = match xhs_publication_note(&row.platform, next_url, next_canonical) {
            Ok(note) => note,
            Err(code) => {
                return command
                    .rejected(tx, Some(publication_ref), Some(current), code, StatusCode::UNPROCESSABLE_ENTITY)
                    .await;
            }
        };
        if let Some((note_id, _)) = &note {
            lock_platform_identity(&mut tx, "xhs:note", note_id).await?;
            if let Some(code) =
                xhs_note_conflict(&mut tx, account.unwrap_or(account_ref), Some(publication_ref), note_id).await?
            {
                return command.rejected(tx, Some(publication_ref), Some(current), code, StatusCode::CONFLICT).await;
            }
        }
        note
    } else {
        None
    };
    persist_edit(tx, command, change, url, note).await
}

async fn persist_edit(
    mut tx: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    change: PublicationChange,
    url: Option<String>,
    note: Option<(String, &'static str)>,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let PublicationChange { publication_ref, row, account, current, mut overrides, restoring, edit, body, .. } = change;
    let member = command.member;
    let request = command.request_ref;
    let next = current + 1;
    let receipt = command.accepted(publication_ref, next);
    insert_receipt(&mut tx, &receipt).await?;

    if let Some(edit) = edit {
        if account.is_some() || edit.date.is_some() || url.is_some() {
            sqlx::query(
                "UPDATE linggan_ops_publication SET account_ref=coalesce($2,account_ref),
                    native_version=native_version+CASE WHEN $2::uuid IS NOT NULL OR $4::text IS NOT NULL THEN 1 ELSE 0 END,
                    publication_url=coalesce($4,publication_url),
                    canonical_url=coalesce($4,canonical_url),
                    platform_content_id=CASE WHEN $4::text IS NULL THEN platform_content_id ELSE $5 END,
                    content_id_state=CASE WHEN $4::text IS NULL THEN content_id_state ELSE $6 END,
                    native_published_on=coalesce($3::date,native_published_on),
                    native_published_precision=CASE WHEN $3::date IS NULL THEN native_published_precision ELSE 'day' END,
                    published_at=CASE WHEN $3::date IS NULL THEN published_at ELSE NULL END
                 WHERE publication_ref=$1",
            ).bind(publication_ref).bind(account).bind(edit.date).bind(url.as_deref())
             .bind(note.as_ref().map(|(id, _)| id.as_str()))
             .bind(note.as_ref().map_or("pending_match", |(_, state)| *state))
             .execute(&mut *tx).await.map_err(|_| WriteError::Unavailable)?;
        }
        for field in OVERRIDES {
            if let Some(value) = edit.fields.get(field) {
                overrides[field] = value.clone();
            }
        }
        if let Some(views) = edit.views {
            insert_publication_report(
                &mut tx,
                publication_ref,
                request,
                member.member_ref,
                PublicationReport::Views(views),
            )
            .await?;
        }
        if let Some(rate) = edit.rate {
            insert_publication_report(
                &mut tx,
                publication_ref,
                request,
                member.member_ref,
                PublicationReport::CoverClickRate(rate),
            )
            .await?;
        }
    } else {
        sqlx::query(
            "UPDATE linggan_ops_publication SET native_record_state=CASE WHEN $2 THEN 'active' ELSE 'revoked' END,
                native_revoked_at=CASE WHEN $2 THEN NULL ELSE scope_001_now() END,
                native_revoked_by_member_ref=CASE WHEN $2 THEN NULL ELSE $3 END,
                native_revocation_reason=CASE WHEN $2 THEN NULL ELSE '从发布记录撤销登记' END
             WHERE publication_ref=$1",
        )
        .bind(publication_ref)
        .bind(restoring)
        .bind(member.member_ref)
        .execute(&mut *tx)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    }
    sqlx::query(
        "INSERT INTO linggan_ops_publication_operator_change
            (publication_ref,version,request_ref,previous_registration,changes,field_overrides)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(publication_ref)
    .bind(next)
    .bind(request)
    .bind(row.previous_registration)
    .bind(json!({"action": body.action, "fields": body.changes}))
    .bind(overrides)
    .execute(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((StatusCode::OK, receipt.receipt))
}

async fn lock_registration(
    tx: &mut Transaction<'_, Postgres>,
    member: &super::super::ops_auth::AuthenticatedMember,
    publication_ref: Uuid,
    requested_account: Option<Uuid>,
) -> Result<(Option<Uuid>, Option<Registration>), WriteError> {
    let scope = super::super::ops_api::member_scope(&mut **tx, member).await.map_err(|_| WriteError::Unavailable)?;
    // Imports and creation links both lock accounts before publication rows.
    let account_before_lock: Option<Uuid> =
        sqlx::query_scalar("SELECT account_ref FROM linggan_ops_publication WHERE publication_ref=$1")
            .bind(publication_ref)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| WriteError::Unavailable)?
            .flatten();
    let accounts: Vec<_> = [account_before_lock, requested_account].into_iter().flatten().collect();
    sqlx::query("SELECT account_ref FROM linggan_ops_account WHERE account_ref=ANY($1) ORDER BY account_ref FOR SHARE")
        .bind(accounts)
        .fetch_all(&mut **tx)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    let row = sqlx::query(
        "SELECT p.account_ref,p.source_system,p.native_record_state,p.native_business_domain_ref,
                p.platform,p.publication_url,p.canonical_url,
                jsonb_build_object('accountRef',p.account_ref,'publishedOn',p.native_published_on,
                  'publishedAt',p.published_at,'state',p.native_record_state,
                  'publicationUrl',p.publication_url,'canonicalUrl',p.canonical_url) AS previous_registration,
                coalesce(linggan_ops_publication_visible(p,a,$2::uuid[],$3::uuid),false) AS active_visible
         FROM linggan_ops_publication p LEFT JOIN linggan_ops_account a ON a.account_ref=p.account_ref
         WHERE p.publication_ref=$1 AND p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL
         FOR UPDATE OF p",
    )
    .bind(publication_ref)
    .bind(scope.as_deref())
    .bind(member.member_ref)
    .try_map(|row| {
        Ok(Registration {
            account_ref: row.try_get("account_ref")?,
            source_system: row.try_get("source_system")?,
            native_record_state: row.try_get("native_record_state")?,
            native_business_domain_ref: row.try_get("native_business_domain_ref")?,
            platform: row.try_get("platform")?,
            url: row.try_get("publication_url")?,
            canonical_url: row.try_get("canonical_url")?,
            previous_registration: row.try_get("previous_registration")?,
            active_visible: row.try_get("active_visible")?,
        })
    })
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    Ok((account_before_lock, row))
}
