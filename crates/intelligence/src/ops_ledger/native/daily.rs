use super::*;

pub async fn write_daily_report(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    body: RecordDailyBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&body)?;
    let request_id = body.request_id;
    let report = match PreparedDailyReport::parse(body) {
        Ok(report) => report,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request_id, "daily_report_record", &raw_payload, code)
                .await;
        }
        Err(error) => return Err(error),
    };
    let mut fields = json!({
        "businessDate": report.business_date,
        "linksOpenedCount": report.links_opened_count,
        "followersGained": report.followers_gained,
        "expectedVersion": report.expected_version,
        "dailyRef": report.daily_ref,
    });
    if let Some(push_cards) = report.push_cards_count {
        fields["pushCardsCount"] = json!(push_cards);
    }
    let payload = digest(fields);
    let command = WriteCommand::new(report.request_id, "daily_report_record", &member, &payload);
    let mut transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    let invalid_metrics = if member.push_cards_only {
        report.links_opened_count.is_some() || report.followers_gained.is_some() || report.push_cards_count.is_none()
    } else {
        report.push_cards_count.is_some()
    };
    if invalid_metrics {
        return command
            .rejected(transaction, None, None, "ops_native_daily_metrics_not_applicable", Disposition::Invalid)
            .await;
    }
    lock_daily(&mut transaction, member.member_ref, &report.business_date).await?;
    let existing = daily_for_update(&mut transaction, member.member_ref, &report.business_date).await?;
    match existing {
        Some((daily_ref, _)) if report.daily_ref.is_some_and(|target| target != daily_ref) => {
            command
                .rejected(transaction, report.daily_ref, None, "ops_native_daily_not_owned", Disposition::Forbidden)
                .await
        }
        Some((daily_ref, current)) if report.expected_version != Some(current) => {
            command.stale_for(transaction, daily_ref, current, "ops_native_version_stale").await
        }
        None if report.expected_version.is_some() => {
            command.rejected(transaction, None, None, "ops_native_daily_not_found", Disposition::Conflict).await
        }
        Some((daily_ref, current)) => update_daily(transaction, &command, &report, daily_ref, current).await,
        None => create_daily(transaction, &command, &report).await,
    }
}

async fn create_daily(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    report: &PreparedDailyReport,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let member = command.member;
    let daily_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_daily_report \
         (daily_ref,source_system,source_record_id,operator_name,business_date,links_opened_count,followers_gained,\
          review_status,native_member_ref,native_version,native_created_by_member_ref,native_updated_by_member_ref,push_cards_count) \
         VALUES($1,'linggan_native',$1::text,$2,$3::date,$4,$5,'confirmed',$6,1,$6,$6,$7)",
    )
    .bind(daily_ref)
    .bind(&member.display_name)
    .bind(&report.business_date)
    .bind(report.links_opened_count)
    .bind(report.followers_gained)
    .bind(member.member_ref)
    .bind(report.push_cards_count)
    .execute(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(daily_ref, 1);
    insert_receipt(&mut transaction, &receipt).await?;
    append_daily_revision(&mut transaction, report, member.member_ref, daily_ref, None, 1).await?;
    transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((Disposition::Created, receipt.receipt))
}

async fn update_daily(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    report: &PreparedDailyReport,
    daily_ref: Uuid,
    current: i64,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let member = command.member;
    let next = current + 1;
    sqlx::query(
        "UPDATE linggan_ops_daily_report SET \
         links_opened_count=CASE WHEN $7::integer IS NULL THEN $2 ELSE links_opened_count END, \
         followers_gained=CASE WHEN $7::integer IS NULL THEN $3 ELSE followers_gained END, \
         native_version=$4,native_updated_by_member_ref=$5,push_cards_count=$7 \
         WHERE daily_ref=$1 AND native_version=$6",
    )
    .bind(daily_ref)
    .bind(report.links_opened_count)
    .bind(report.followers_gained)
    .bind(next)
    .bind(member.member_ref)
    .bind(current)
    .bind(report.push_cards_count)
    .execute(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(daily_ref, next);
    insert_receipt(&mut transaction, &receipt).await?;
    append_daily_revision(&mut transaction, report, member.member_ref, daily_ref, Some(current), next).await?;
    transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((Disposition::Applied, receipt.receipt))
}

async fn append_daily_revision(
    transaction: &mut Transaction<'_, Postgres>,
    report: &PreparedDailyReport,
    member_ref: Uuid,
    daily_ref: Uuid,
    previous: Option<i64>,
    resulting: i64,
) -> Result<(), WriteError> {
    sqlx::query(
        "INSERT INTO linggan_ops_daily_report_revision \
         (revision_ref,daily_ref,previous_version,resulting_version,links_opened_count,followers_gained,\
          changed_by_member_ref,request_ref,push_cards_count) \
         SELECT $1,daily_ref,$3,$4,links_opened_count,followers_gained,$5,$6,push_cards_count \
           FROM linggan_ops_daily_report WHERE daily_ref=$2",
    )
    .bind(Uuid::new_v4())
    .bind(daily_ref)
    .bind(previous)
    .bind(resulting)
    .bind(member_ref)
    .bind(report.request_id)
    .execute(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    Ok(())
}

async fn lock_daily(
    transaction: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
    business_date: &str,
) -> Result<(), WriteError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(format!("ops-native-daily:{member_ref}:{business_date}"))
        .execute(&mut **transaction)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    Ok(())
}

async fn daily_for_update(
    transaction: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
    business_date: &str,
) -> Result<Option<(Uuid, i64)>, WriteError> {
    sqlx::query_as(
        "SELECT daily_ref,native_version FROM linggan_ops_daily_report \
         WHERE source_system='linggan_native' AND native_member_ref=$1 AND business_date=$2::date FOR UPDATE",
    )
    .bind(member_ref)
    .bind(business_date)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)
}

struct PreparedDailyReport {
    request_id: Uuid,
    daily_ref: Option<Uuid>,
    business_date: String,
    links_opened_count: Option<i32>,
    followers_gained: Option<i32>,
    push_cards_count: Option<i32>,
    expected_version: Option<i64>,
}

impl PreparedDailyReport {
    fn parse(body: RecordDailyBody) -> Result<Self, WriteError> {
        let business_date = body.business_date.trim().to_owned();
        if !is_date(&business_date)
            || body.links_opened_count.is_some_and(|value| value < 0)
            || body.followers_gained.is_some_and(|value| value < 0)
            || body.push_cards_count.is_some_and(|value| value < 0)
            || body.expected_version.is_some_and(|value| value < 1)
            || (body.expected_version.is_some() != body.daily_ref.is_some())
        {
            return Err(WriteError::Invalid("ops_native_daily_invalid"));
        }
        Ok(Self {
            request_id: body.request_id,
            daily_ref: body.daily_ref,
            business_date,
            links_opened_count: body.links_opened_count,
            followers_gained: body.followers_gained,
            push_cards_count: body.push_cards_count,
            expected_version: body.expected_version,
        })
    }
}
