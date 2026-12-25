use super::*;

pub async fn read_publication_link_checks(
    database: &linggan_storage_postgres::Database,
    member: &AuthenticatedMember,
    rows: Vec<PublicationLinkInput>,
) -> Result<Vec<Option<&'static str>>, WriteError> {
    let mut tx = database.pool().begin().await.map_err(|_| WriteError::Unavailable)?;
    require_current_writer(&mut tx, member).await?;
    let mut codes = Vec::with_capacity(rows.len());
    let mut notes = std::collections::HashSet::new();
    for row in rows {
        let code = read_publication_link_check(&mut tx, member, row, &mut notes).await?;
        codes.push(code);
    }
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok(codes)
}

async fn read_publication_link_check(
    tx: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
    row: PublicationLinkInput,
    notes: &mut std::collections::HashSet<String>,
) -> Result<Option<&'static str>, WriteError> {
    let Some((platform, _, true, _)) = account_for_publication(tx, row.account_ref).await? else {
        return Ok(Some("ops_native_account_inactive"));
    };
    if !can_write_account(tx, member, row.account_ref).await? {
        return Ok(Some("ops_native_forbidden"));
    }
    let url = match required_url(&row.publication_url) {
        Ok(url) => url,
        Err(WriteError::Invalid(code)) => return Ok(Some(code)),
        Err(error) => return Err(error),
    };
    match xhs_publication_note(&platform, &url, &url) {
        Ok(Some((id, _))) => {
            let conflict = xhs_note_conflict(tx, row.account_ref, None, &id).await?;
            Ok(conflict.or_else(|| (!notes.insert(id)).then_some(NOTE_ALREADY_REGISTERED)))
        }
        Ok(_) => Ok(None),
        Err(code) => Ok(Some(code)),
    }
}

pub async fn write_publication(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    body: CreatePublicationBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&body)?;
    let request_id = body.request_id;
    let publication = match PreparedPublication::parse(body) {
        Ok(publication) => publication,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request_id, "publication_create", &raw_payload, code).await;
        }
        Err(error) => return Err(error),
    };
    let payload = digest(publication.payload());
    let command = WriteCommand::new(publication.request_id, "publication_create", &member, &payload);
    let mut transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    let account = account_for_publication(&mut transaction, publication.account_ref).await?;
    let Some((platform, domain_ref, active, _)) = account else {
        return command
            .rejected(
                transaction,
                Some(publication.account_ref),
                None,
                "ops_native_account_not_found",
                Disposition::Missing,
            )
            .await;
    };
    if !active {
        return command
            .rejected(
                transaction,
                Some(publication.account_ref),
                None,
                "ops_native_account_inactive",
                Disposition::Conflict,
            )
            .await;
    }
    if !can_write_account(&mut transaction, &member, publication.account_ref).await? {
        return command
            .rejected(transaction, Some(publication.account_ref), None, "ops_native_forbidden", Disposition::Forbidden)
            .await;
    }
    let note = match xhs_publication_note(&platform, &publication.publication_url, &publication.canonical_url) {
        Ok(note) => note,
        Err(code) => {
            return command.rejected(transaction, None, None, code, Disposition::Invalid).await;
        }
    };
    if let Some((note_id, _)) = &note {
        lock_platform_identity(&mut transaction, "xhs:note", note_id).await?;
    }
    if let Some(draft) = &publication.creation {
        if let Err((code, status)) =
            validate_publication_draft(&mut transaction, &member, draft, publication.account_ref, domain_ref, &platform)
                .await?
        {
            return command.rejected(transaction, Some(publication.account_ref), None, code, status).await;
        }
        if let Some((record_ref, version)) = creation_assets::existing_native_publication_in(
            &mut transaction,
            draft.work_id,
            publication.account_ref,
            &publication.canonical_url,
        )
        .await
        .map_err(|_| WriteError::Unavailable)?
        {
            let receipt = command.unchanged(record_ref, version, "ops_native_draft_publication_exists");
            return finish_receipt(transaction, receipt, Disposition::Applied).await;
        }
    }
    // The exact same draft, account and link already returned its existing record above.
    // Reject only requests that would now create a second registration for the note.
    if let Some((note_id, _)) = &note
        && let Some(code) = xhs_note_conflict(&mut transaction, publication.account_ref, None, note_id).await?
    {
        return command.rejected(transaction, None, None, code, Disposition::Conflict).await;
    }
    insert_publication(transaction, &command, &publication, platform, domain_ref, note).await
}

async fn insert_publication(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    publication: &PreparedPublication,
    platform: String,
    domain_ref: Uuid,
    note: Option<(String, &'static str)>,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let publication_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_publication \
         (publication_ref,source_system,source_record_id,account_ref,platform,publication_url,canonical_url,\
          content_id_state,platform_content_id,published_at,published_date_state,title,body,entry_source,review_status,\
          native_record_state,native_version,native_publisher_member_ref,native_registered_by_member_ref,\
          native_business_domain_ref,native_published_on,native_published_precision) \
         VALUES($1,'linggan_native',$1::text,$2,$3,$4,$5,$13,$14,\
          CASE WHEN $6='instant' THEN $7::timestamptz ELSE NULL END,'as_recorded',$8,$9,\
          'linggan_ops_manual','confirmed','active',1,$10,$10,$11,\
          CASE WHEN $6='instant' THEN ($7::timestamptz AT TIME ZONE 'Asia/Shanghai')::date ELSE $12::date END,$6)",
    )
    .bind(publication_ref)
    .bind(publication.account_ref)
    .bind(platform)
    .bind(&publication.publication_url)
    .bind(&publication.canonical_url)
    .bind(&publication.precision)
    .bind(&publication.published_at)
    .bind(&publication.title)
    .bind(&publication.body)
    .bind(command.member.member_ref)
    .bind(domain_ref)
    .bind(&publication.published_on)
    .bind(note.as_ref().map_or("pending_match", |(_, state)| *state))
    .bind(note.as_ref().map(|(id, _)| id.as_str()))
    .execute(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(publication_ref, 1);
    insert_receipt(&mut transaction, &receipt).await?;
    insert_native_publication_field_adoptions(
        &mut transaction,
        publication_ref,
        publication.request_id,
        &publication.title,
        &publication.body,
    )
    .await?;
    if let Some(draft) = &publication.creation {
        creation_assets::link_native_publication_in(
            &mut transaction,
            draft.work_id,
            &creation_assets::PublicationLinkCommand {
                request_id: publication.request_id,
                expected_revision: draft.expected_revision,
                publication_ref,
            },
            command.member.member_ref,
        )
        .await
        .map_err(|error| match error {
            creation_assets::AssetsError::RequestConflict => WriteError::Invalid("ops_native_request_conflict"),
            _ => WriteError::Unavailable,
        })?;
    }
    transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((Disposition::Created, receipt.receipt))
}

const NOTE_ALREADY_REGISTERED: &str = "ops_native_note_already_registered";
const NOTE_ACCOUNT_CONFLICT: &str = "ops_native_note_other_account";

pub(super) fn xhs_publication_note(
    platform: &str,
    url: &str,
    canonical: &str,
) -> Result<Option<(String, &'static str)>, &'static str> {
    if platform != "xhs" {
        return Ok(None);
    }
    let note = xhs_note_id(url);
    let canonical_note = xhs_note_id(canonical);
    if xhs_profile_id(url).is_some()
        || xhs_profile_id(canonical).is_some()
        || note.as_ref().zip(canonical_note.as_ref()).is_some_and(|(a, b)| a != b)
    {
        return Err("ops_native_note_url_invalid");
    }
    Ok(note.map(|id| (id, "parsed_publication_url")).or_else(|| canonical_note.map(|id| (id, "parsed_canonical_url"))))
}

// An existing primary may refresh its own signed link even with a legacy duplicate.
// New registrations, transfers and restores cannot claim that exception.
pub(super) async fn xhs_note_conflict(
    tx: &mut Transaction<'_, Postgres>,
    account_ref: Uuid,
    except: Option<Uuid>,
    note_id: &str,
) -> Result<Option<&'static str>, WriteError> {
    let same = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        "WITH {} SELECT account_ref IS NOT DISTINCT FROM $1 FROM ops_note_identity
         WHERE ($2::uuid IS NULL OR publication_ref<>$2) AND note_id=$3
           AND NOT (account_ref IS NOT DISTINCT FROM $1 AND EXISTS (
               SELECT 1 FROM ops_note_identity current_note
                WHERE current_note.publication_ref=$2 AND current_note.account_ref=$1 AND current_note.note_id=$3
                  AND NOT EXISTS (SELECT 1 FROM ops_duplicate_notes d WHERE d.publication_ref=$2)
           ))
         ORDER BY 1 DESC LIMIT 1",
        crate::ops_ledger::read::OPS_NOTE_IDENTITIES
    )))
    .bind(account_ref)
    .bind(except)
    .bind(note_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    Ok(same.map(|same| if same { NOTE_ALREADY_REGISTERED } else { NOTE_ACCOUNT_CONFLICT }))
}

async fn validate_publication_draft(
    transaction: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
    draft: &CreationPublicationBody,
    account_ref: Uuid,
    domain_ref: Uuid,
    platform: &str,
) -> Result<Result<(), (&'static str, Disposition)>, WriteError> {
    if platform != "xhs" {
        return Ok(Err(("ops_native_draft_account_conflict", Disposition::Conflict)));
    }
    let owner = (member.role != "admin").then_some(member.member_ref);
    match creation_assets::lock_native_publication_draft(
        transaction,
        draft.work_id,
        draft.expected_revision,
        owner,
        account_ref,
        domain_ref,
    )
    .await
    {
        Ok(()) => Ok(Ok(())),
        Err(creation_assets::AssetsError::NotFound) => Ok(Err(("ops_native_draft_not_found", Disposition::Missing))),
        Err(creation_assets::AssetsError::Stale) => {
            Ok(Err(("ops_native_draft_revision_conflict", Disposition::Conflict)))
        }
        Err(creation_assets::AssetsError::Invalid(_)) => {
            Ok(Err(("ops_native_draft_account_conflict", Disposition::Conflict)))
        }
        Err(_) => Err(WriteError::Unavailable),
    }
}

/// A native registration's explicitly supplied text enters the same current-field model as an
/// imported baseline or a later receipt. Empty inputs deliberately create no manual override, so
/// a qualified detail observation may supply that still-unknown field.
async fn insert_native_publication_field_adoptions(
    transaction: &mut Transaction<'_, Postgres>,
    publication_ref: Uuid,
    request_ref: Uuid,
    title: &Option<String>,
    body: &Option<String>,
) -> Result<(), WriteError> {
    sqlx::query(
        "INSERT INTO linggan_ops_publication_field_adoption \
         (adoption_ref,publication_ref,publication_version,field_name,disposition,source_kind, \
          source_request_ref,value_text,observed_at) \
         SELECT gen_random_uuid(),$1,1,candidate.field_name,'adopted','native_registration',$2, \
                candidate.value_text,scope_001_now()::text \
           FROM (VALUES ('title'::text,$3::text),('body'::text,$4::text)) \
                AS candidate(field_name,value_text) \
          WHERE candidate.value_text IS NOT NULL \
         ON CONFLICT (source_request_ref,publication_ref,field_name) DO NOTHING",
    )
    .bind(publication_ref)
    .bind(request_ref)
    .bind(title)
    .bind(body)
    .execute(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    Ok(())
}

struct PreparedPublication {
    request_id: Uuid,
    account_ref: Uuid,
    publication_url: String,
    canonical_url: String,
    precision: String,
    published_at: Option<String>,
    published_on: Option<String>,
    title: Option<String>,
    body: Option<String>,
    creation: Option<CreationPublicationBody>,
}

impl PreparedPublication {
    fn parse(body: CreatePublicationBody) -> Result<Self, WriteError> {
        let publication_url = required_url(&body.publication_url)?;
        let canonical_url = match body.canonical_url {
            Some(value) => required_url(&value)?,
            None => publication_url.clone(),
        };
        let (precision, published_at, published_on) = publication_date(body.published_at, body.published_on)?;
        Ok(Self {
            request_id: body.request_id,
            account_ref: body.account_ref,
            publication_url,
            canonical_url,
            precision,
            published_at,
            published_on,
            title: optional(body.title, 1_000)?,
            body: optional(body.body, 100_000)?,
            creation: body.creation,
        })
    }

    fn payload(&self) -> Value {
        let mut payload = json!({ "accountRef": self.account_ref, "publicationUrl": self.publication_url, "canonicalUrl": self.canonical_url, "precision": self.precision, "publishedAt": self.published_at, "publishedOn": self.published_on, "title": self.title, "body": self.body });
        if let Some(draft) = &self.creation {
            payload["creation"] = json!(draft);
        }
        payload
    }
}
