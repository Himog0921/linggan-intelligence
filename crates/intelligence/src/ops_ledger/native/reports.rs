use super::*;

pub async fn write_view_report(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    publication_ref: Uuid,
    body: RecordViewBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let request_id = body.request_id;
    let raw_payload = digest(json!({ "publicationRef": publication_ref, "body": &body }));
    let report = match PreparedViewReport::parse(body) {
        Ok(report) => report,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request_id, "view_report_record", &raw_payload, code).await;
        }
        Err(error) => return Err(error),
    };
    let payload = digest(json!({
        "publicationRef": publication_ref,
        "reportKind": report.report_kind,
        "viewCount": report.view_count,
        "asOf": report.as_of,
    }));
    write_publication_report(database, member, publication_ref, request_id, payload, PublicationReport::Views(report))
        .await
}

pub async fn write_cover_click_rate_report(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    publication_ref: Uuid,
    body: RecordCoverClickRateBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let request_id = body.request_id;
    let kind = body.report_kind.trim();
    let valid = match (kind, body.rate_bps) {
        ("value", Some(rate)) => (0..=10_000).contains(&rate),
        ("cleared", None) => true,
        _ => false,
    };
    if !valid {
        let raw_payload = digest(json!({ "publicationRef": publication_ref, "body": &body }));
        return reject_invalid_input(
            database,
            &member,
            request_id,
            "cover_click_rate_record",
            &raw_payload,
            "ops_native_cover_click_rate_invalid",
        )
        .await;
    }
    let payload = digest(json!({
        "publicationRef": publication_ref, "reportKind": kind, "rateBps": body.rate_bps,
    }));
    write_publication_report(
        database,
        member,
        publication_ref,
        request_id,
        payload,
        PublicationReport::CoverClickRate(body.rate_bps),
    )
    .await
}

pub(super) enum PublicationReport {
    Views(PreparedViewReport),
    CoverClickRate(Option<i32>),
}

async fn write_publication_report(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    publication_ref: Uuid,
    request_id: Uuid,
    payload: [u8; 32],
    report: PublicationReport,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let command_kind = match &report {
        PublicationReport::Views(_) => "view_report_record",
        PublicationReport::CoverClickRate(_) => "cover_click_rate_record",
    };
    let command = WriteCommand::new(request_id, command_kind, &member, &payload);
    let mut transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    let account_ref: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT account_ref FROM linggan_ops_publication \
         WHERE publication_ref=$1 AND missing_since_batch_ref IS NULL \
           AND (source_system <> 'linggan_native' OR native_record_state='active') FOR SHARE",
    )
    .bind(publication_ref)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some(account_ref) = account_ref else {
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
    let Some(account_ref) = account_ref else {
        return command
            .rejected(transaction, Some(publication_ref), None, "ops_native_account_unassigned", Disposition::Invalid)
            .await;
    };
    // Hold the current account row while applying D02's publication predicate.
    let can_report = can_write_account(&mut transaction, &member, account_ref).await?;
    let scope = member_scope(&mut *transaction, &member).await.map_err(|_| WriteError::Unavailable)?;
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_ops_publication p
             JOIN linggan_ops_account a ON a.account_ref=p.account_ref
            WHERE p.publication_ref=$1 AND linggan_ops_publication_visible(p,a,$2::uuid[],$3::uuid))",
    )
    .bind(publication_ref)
    .bind(scope.as_deref())
    .bind(member.member_ref)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    if !can_report || !visible {
        return command
            .rejected(transaction, Some(publication_ref), None, "ops_native_forbidden", Disposition::Forbidden)
            .await;
    }
    let receipt = command.accepted(publication_ref, 1);
    insert_receipt(&mut transaction, &receipt).await?;
    insert_publication_report(&mut transaction, publication_ref, request_id, member.member_ref, report).await?;
    transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((Disposition::Created, receipt.receipt))
}

pub(super) async fn insert_publication_report(
    transaction: &mut Transaction<'_, Postgres>,
    publication_ref: Uuid,
    request_id: Uuid,
    actor: Uuid,
    report: PublicationReport,
) -> Result<(), WriteError> {
    match report {
        PublicationReport::Views(report) => {
            sqlx::query(
                "INSERT INTO linggan_ops_view_report \
                 (report_ref,publication_ref,report_kind,view_count,source_kind,as_of,reported_by_member_ref,request_ref) \
                 VALUES($1,$2,$3,$4,'linggan_ops_manual',$5::timestamptz,$6,$7)",
            )
            .bind(Uuid::new_v4())
            .bind(publication_ref)
            .bind(&report.report_kind)
            .bind(report.view_count)
            .bind(&report.as_of)
            .bind(actor)
            .bind(request_id)
            .execute(&mut **transaction)
            .await
            .map_err(|_| WriteError::Unavailable)?;
        }
        PublicationReport::CoverClickRate(rate_bps) => {
            sqlx::query(
                "INSERT INTO linggan_ops_cover_click_rate_report \
                 (publication_ref,rate_bps,reported_by_member_ref,request_ref) VALUES($1,$2,$3,$4)",
            )
            .bind(publication_ref)
            .bind(rate_bps)
            .bind(actor)
            .bind(request_id)
            .execute(&mut **transaction)
            .await
            .map_err(|_| WriteError::Unavailable)?;
        }
    }
    Ok(())
}

pub(super) struct PreparedViewReport {
    pub(super) report_kind: String,
    pub(super) view_count: Option<i64>,
    pub(super) as_of: String,
}

impl PreparedViewReport {
    fn parse(body: RecordViewBody) -> Result<Self, WriteError> {
        let report_kind = choice(&body.report_kind, &["value", "cleared"])?;
        if (report_kind == "value") != body.view_count.is_some() || body.view_count.is_some_and(|value| value < 0) {
            return Err(WriteError::Invalid("ops_native_view_report_invalid"));
        }
        if !has_offset_timestamp(&body.as_of) {
            return Err(WriteError::Invalid("ops_native_as_of_invalid"));
        }
        Ok(Self { report_kind, view_count: body.view_count, as_of: body.as_of.trim().to_owned() })
    }
}
