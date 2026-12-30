use super::*;

type LocatorPublicationRow =
    (Uuid, String, Option<i64>, bool, Option<String>, String, String, Option<String>, Option<String>);

async fn lock_locator_publication(
    transaction: &mut Transaction<'_, Postgres>,
    publication_ref: Uuid,
) -> Result<Option<LocatorPublicationRow>, WriteError> {
    sqlx::query_as(
        "SELECT publication.account_ref,publication.platform,publication.native_version, \
                publication.source_system='linggan_native' AND publication.native_record_state='active' AS active, \
                account.platform_user_id,publication.publication_url,publication.canonical_url,publication.platform_content_id, \
                CASE WHEN profile.version IS NULL THEN account.profile_url ELSE profile.profile_url END \
           FROM linggan_ops_publication publication \
           JOIN linggan_ops_account account ON account.account_ref=publication.account_ref \
           LEFT JOIN linggan_ops_imported_account_profile_current profile ON profile.account_ref=account.account_ref \
          WHERE publication.publication_ref=$1 FOR SHARE OF publication",
    )
    .bind(publication_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)
}

pub async fn write_execution_locator(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    publication_ref: Uuid,
    body: RecordExecutionLocatorBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&body)?;
    let request_id = body.request_id;
    let locator = match required_url(&body.signed_locator).and_then(|value| {
        (xhs_note_id(&value).is_some() && has_xhs_signature(&value))
            .then_some(value)
            .ok_or(WriteError::Invalid("ops_native_execution_locator_invalid"))
    }) {
        Ok(locator) => locator,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(
                database,
                &member,
                request_id,
                "publication_locator_record",
                &raw_payload,
                code,
            )
            .await;
        }
        Err(error) => return Err(error),
    };
    let content_id = xhs_note_id(&locator).expect("validated signed locator has XHS content identity");
    let payload = digest(json!({ "publicationRef": publication_ref, "signedLocator": locator }));
    let command = WriteCommand::new(request_id, "publication_locator_record", &member, &payload);
    let transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };

    apply_locator(transaction, &command, publication_ref, locator, content_id).await
}

async fn apply_locator(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    publication_ref: Uuid,
    locator: String,
    content_id: String,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let publication = lock_locator_publication(&mut transaction, publication_ref).await?;
    let Some((
        account_ref,
        platform,
        version,
        active,
        author_id,
        registered_url,
        canonical_url,
        registered_id,
        profile_url,
    )) = publication
    else {
        return command
            .rejected(
                transaction,
                Some(publication_ref),
                None,
                "ops_native_publication_not_found",
                Disposition::Missing,
            )
            .await;
    };
    if !active {
        return command
            .rejected(
                transaction,
                Some(publication_ref),
                version,
                "ops_native_publication_inactive",
                Disposition::Conflict,
            )
            .await;
    }
    if platform != "xhs" {
        return command
            .rejected(
                transaction,
                Some(publication_ref),
                version,
                "ops_native_execution_locator_platform_unsupported",
                Disposition::Invalid,
            )
            .await;
    }
    if !can_write_account(&mut transaction, command.member, account_ref).await? {
        return command
            .rejected(transaction, Some(publication_ref), version, "ops_native_forbidden", Disposition::Forbidden)
            .await;
    }
    if [registered_id, xhs_note_id(&registered_url), xhs_note_id(&canonical_url)]
        .into_iter()
        .flatten()
        .any(|known| known != content_id)
    {
        return command
            .rejected(
                transaction,
                Some(publication_ref),
                version,
                "ops_native_execution_locator_identity_conflict",
                Disposition::Conflict,
            )
            .await;
    }
    let Some(author_id) = xhs_author_id(author_id.as_deref(), profile_url.as_deref()) else {
        return command
            .rejected(
                transaction,
                Some(publication_ref),
                version,
                "ops_native_execution_locator_author_unresolved",
                Disposition::Invalid,
            )
            .await;
    };
    let Some(version) = version else {
        return Err(WriteError::Unavailable);
    };
    let target = LocatorTarget { publication_ref, account_ref, version, content_id, author_id };
    save_locator(transaction, command, target, locator).await
}

struct LocatorTarget {
    publication_ref: Uuid,
    account_ref: Uuid,
    version: i64,
    content_id: String,
    author_id: String,
}

async fn save_locator(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    target: LocatorTarget,
    locator: String,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let LocatorTarget { publication_ref, account_ref, version, content_id, author_id } = target;
    let locator_sha256 = Sha256::digest(locator.as_bytes()).to_vec();
    if let Some(existing) = sqlx::query_scalar::<_, Uuid>(
        "SELECT locator_ref FROM linggan_ops_publication_execution_locator \
          WHERE publication_ref=$1 AND locator_sha256=$2 AND publication_version=$3 FOR SHARE",
    )
    .bind(publication_ref)
    .bind(&locator_sha256)
    .bind(version)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?
    {
        let receipt = command.accepted(existing, version);
        return finish_receipt(transaction, receipt, Disposition::Applied).await;
    }
    let locator_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_publication_execution_locator \
         (locator_ref,publication_ref,account_ref,platform,expected_content_id,expected_author_id,publication_version, \
          locator_url,locator_sha256,provided_by_member_ref,validation_state) \
         VALUES($1,$2,$3,'xhs',$4,$5,$6,$7,$8,$9,'accepted_xhs_signed_locator')",
    )
    .bind(locator_ref)
    .bind(publication_ref)
    .bind(account_ref)
    .bind(&content_id)
    .bind(&author_id)
    .bind(version)
    .bind(&locator)
    .bind(&locator_sha256)
    .bind(command.member.member_ref)
    .execute(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(locator_ref, version);
    finish_receipt(transaction, receipt, Disposition::Created).await
}
