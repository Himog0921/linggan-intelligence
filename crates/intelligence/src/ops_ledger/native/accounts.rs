use super::*;

pub async fn write_account(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    body: CreateAccountBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&body)?;
    let request_id = body.request_id;
    let mut account = match PreparedAccount::parse(body) {
        Ok(account) => account,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request_id, "account_create", &raw_payload, code).await;
        }
        Err(error) => return Err(error),
    };
    let payload = digest(json!({
        "domainRef": account.domain_ref,
        "platform": account.platform,
        "accountName": account.account_name,
        "profileUrl": account.profile_url,
        "platformUserId": account.platform_user_id,
        "handle": account.handle,
        "status": account.status,
        "isRetained": account.is_retained,
        "followerCount": account.follower_count,
        "deviceCode": account.device_code,
        "ipLocation": account.ip_location,
        "notes": account.notes,
    }));
    let command = WriteCommand::new(account.request_id, "account_create", &member, &payload);
    let mut transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    let known_domain: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')")
            .bind(account.domain_ref)
            .fetch_one(&mut *transaction)
            .await
            .map_err(|_| WriteError::Unavailable)?;
    if !known_domain {
        return command.rejected(transaction, None, None, "ops_native_domain_unknown", Disposition::Invalid).await;
    }
    account.profile_url = match account_profile::profile_for_save(&account.platform, account.profile_url).await {
        Ok(profile) => profile,
        Err(code) => return command.rejected(transaction, None, None, code, Disposition::Invalid).await,
    };
    if let Some(profile_id) = account.profile_url.as_deref().and_then(xhs_profile_id)
        && account.platform == "xhs"
        && account.platform_user_id.as_ref().is_some_and(|id| id != &profile_id)
    {
        return command
            .rejected(transaction, None, None, "ops_native_platform_identity_conflict", Disposition::Conflict)
            .await;
    }
    if let Some(identity) = account.platform_user_id.as_deref() {
        lock_platform_identity(&mut transaction, &account.platform, identity).await?;
        if identity_claimed(&mut transaction, &account.platform, identity).await? {
            return command
                .rejected(transaction, None, None, "ops_native_platform_identity_conflict", Disposition::Conflict)
                .await;
        }
    }
    let account_ref = insert_account(&mut transaction, &member, &account).await?;
    let receipt = command.accepted(account_ref, 1);
    finish_receipt(transaction, receipt, Disposition::Created).await
}

async fn insert_account(
    transaction: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
    account: &PreparedAccount,
) -> Result<Uuid, WriteError> {
    let account_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_account \
         (account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,handle,\
          status,is_retained,operator_name,follower_count,profile_url,profile_link_state,platform_user_id,\
          device_code,ip_location,notes,review_status,current_responsible_member_ref,native_record_state,\
          native_version,native_created_by_member_ref,native_updated_by_member_ref) \
         VALUES($1,'linggan_native',$1::text,$2,'native_active',$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,\
          'confirmed',$16,'active',1,$16,$16)",
    )
    .bind(account_ref)
    .bind(account.domain_ref)
    .bind(&account.platform)
    .bind(&account.account_name)
    .bind(&account.handle)
    .bind(&account.status)
    .bind(account.is_retained)
    .bind(&member.display_name)
    .bind(account.follower_count)
    .bind(&account.profile_url)
    .bind(account.profile_state())
    .bind(&account.platform_user_id)
    .bind(&account.device_code)
    .bind(&account.ip_location)
    .bind(&account.notes)
    .bind(member.member_ref)
    .execute(&mut **transaction)
    .await
    .map_err(|error| {
        eprintln!(
            "ops native account create unavailable: database_kind={:?}",
            error.as_database_error().and_then(|value| value.code())
        );
        WriteError::Unavailable
    })?;
    Ok(account_ref)
}

pub async fn write_account_update(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    account_ref: Uuid,
    body: UpdateAccountBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&json!({ "accountRef": account_ref, "body": body }))?;
    let request_id = body.request_id;
    let account = match PreparedAccountUpdate::parse(body) {
        Ok(account) => account,
        Err(WriteError::Invalid(code)) => {
            return reject_invalid_input(database, &member, request_id, "account_update", &raw_payload, code).await;
        }
        Err(error) => return Err(error),
    };
    let payload = digest(json!({ "accountRef": account_ref, "expectedVersion": account.expected_version,
        "accountName": account.account_name, "profileUrl": account.profile_url, "handle": account.handle,
        "status": account.status, "isRetained": account.is_retained, "followerCount": account.follower_count,
        "deviceCode": account.device_code, "ipLocation": account.ip_location, "notes": account.notes }));
    let command = WriteCommand::new(account.request_id, "account_update", &member, &payload);
    let transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    apply_account_update(transaction, &command, account_ref, account).await
}

type AccountUpdateRow = (
    String,
    Option<i64>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    String,
    bool,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);

async fn lock_account_for_update(
    transaction: &mut Transaction<'_, Postgres>,
    account_ref: Uuid,
) -> Result<Option<AccountUpdateRow>, WriteError> {
    sqlx::query_as(
        "SELECT source_system,native_version,native_record_state,account_name,profile_url,handle,status,is_retained,follower_count,device_code,ip_location,notes,platform,platform_user_id \
         FROM linggan_ops_account WHERE account_ref=$1 FOR UPDATE",
    )
    .bind(account_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)
}

async fn updated_profile(
    platform: &str,
    platform_user_id: Option<&str>,
    profile: Option<String>,
) -> Result<Option<String>, (&'static str, Disposition)> {
    let profile =
        account_profile::profile_for_save(platform, profile).await.map_err(|code| (code, Disposition::Invalid))?;
    if platform == "xhs"
        && let (Some(current_id), Some(profile_id)) = (platform_user_id, profile.as_deref().and_then(xhs_profile_id))
        && current_id != profile_id
    {
        return Err(("ops_native_platform_identity_conflict", Disposition::Conflict));
    }
    Ok(profile)
}

async fn apply_account_update(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    account_ref: Uuid,
    mut account: PreparedAccountUpdate,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let member = command.member;
    let current = lock_account_for_update(&mut transaction, account_ref).await?;
    let Some((
        source_system,
        native_version,
        native_state,
        account_name,
        profile_url,
        handle,
        status,
        is_retained,
        follower_count,
        device_code,
        ip_location,
        notes,
        platform,
        platform_user_id,
    )) = current
    else {
        return command
            .rejected(transaction, Some(account_ref), None, "ops_native_account_not_found", Disposition::Missing)
            .await;
    };
    let Some(current_version) = native_version.filter(|_| source_system == "linggan_native") else {
        return command
            .rejected(transaction, Some(account_ref), None, "ops_native_account_not_editable", Disposition::Forbidden)
            .await;
    };
    if native_state.as_deref() != Some("active") {
        return command
            .rejected(
                transaction,
                Some(account_ref),
                Some(current_version),
                "ops_native_account_inactive",
                Disposition::Conflict,
            )
            .await;
    }
    if !can_write_account(&mut transaction, member, account_ref).await? {
        return command
            .rejected(
                transaction,
                Some(account_ref),
                Some(current_version),
                "ops_native_forbidden",
                Disposition::Forbidden,
            )
            .await;
    }
    if account.expected_version != current_version {
        return command.stale_for(transaction, account_ref, current_version, "ops_native_version_stale").await;
    }
    if account.profile_url != profile_url {
        account.profile_url = match updated_profile(&platform, platform_user_id.as_deref(), account.profile_url).await {
            Ok(profile) => profile,
            Err((code, status)) => {
                return command.rejected(transaction, Some(account_ref), Some(current_version), code, status).await;
            }
        };
    }
    if account_name == account.account_name
        && profile_url == account.profile_url
        && handle == account.handle
        && status == account.status
        && is_retained == account.is_retained
        && follower_count == account.follower_count
        && device_code == account.device_code
        && ip_location == account.ip_location
        && notes == account.notes
    {
        let receipt = command.unchanged(account_ref, current_version, "ops_native_unchanged");
        return finish_receipt(transaction, receipt, Disposition::Applied).await;
    }
    save_account_update(transaction, command, account_ref, current_version + 1, &account).await
}

async fn save_account_update(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    account_ref: Uuid,
    next_version: i64,
    account: &PreparedAccountUpdate,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    sqlx::query(
        "UPDATE linggan_ops_account SET account_name=$2,profile_url=$3,handle=$4,status=$5,is_retained=$6, \
         follower_count=$7,device_code=$8,ip_location=$9,notes=$10, \
         profile_link_state=CASE WHEN platform_user_id IS NOT NULL THEN 'parsed' \
              WHEN $3 IS NOT NULL THEN 'pending_match' ELSE 'missing' END, \
         native_version=$11,native_updated_by_member_ref=$12 \
         WHERE account_ref=$1",
    )
    .bind(account_ref)
    .bind(&account.account_name)
    .bind(&account.profile_url)
    .bind(&account.handle)
    .bind(&account.status)
    .bind(account.is_retained)
    .bind(account.follower_count)
    .bind(&account.device_code)
    .bind(&account.ip_location)
    .bind(&account.notes)
    .bind(next_version)
    .bind(command.member.member_ref)
    .execute(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(account_ref, next_version);
    finish_receipt(transaction, receipt, Disposition::Applied).await
}

pub async fn write_account_lifecycle(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    account_ref: Uuid,
    body: AccountLifecycleBody,
    archive: bool,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let command_kind = if archive { "account_archive" } else { "account_restore" };
    let raw_payload = raw_payload(&json!({ "accountRef": account_ref, "body": body }))?;
    let request_id = body.request_id;
    let reason = body.reason.trim().to_owned();
    if body.expected_version < 1 || reason.is_empty() || reason.chars().count() > 1_000 {
        return reject_invalid_input(
            database,
            &member,
            request_id,
            command_kind,
            &raw_payload,
            "ops_native_account_lifecycle_invalid",
        )
        .await;
    }
    let payload =
        digest(json!({ "accountRef": account_ref, "expectedVersion": body.expected_version, "reason": reason }));
    let command = WriteCommand::new(request_id, command_kind, &member, &payload);
    let mut transaction = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    let current: Option<(String, Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT source_system,native_version,native_record_state FROM linggan_ops_account WHERE account_ref=$1 FOR UPDATE",
    ).bind(account_ref).fetch_optional(&mut *transaction).await.map_err(|_| WriteError::Unavailable)?;
    let Some((source_system, native_version, state)) = current else {
        return command
            .rejected(transaction, Some(account_ref), None, "ops_native_account_not_found", Disposition::Missing)
            .await;
    };
    let Some(current_version) = native_version.filter(|_| source_system == "linggan_native") else {
        return command
            .rejected(transaction, Some(account_ref), None, "ops_native_account_not_editable", Disposition::Forbidden)
            .await;
    };
    if !can_write_account(&mut transaction, &member, account_ref).await? {
        return command
            .rejected(
                transaction,
                Some(account_ref),
                Some(current_version),
                "ops_native_forbidden",
                Disposition::Forbidden,
            )
            .await;
    }
    if body.expected_version != current_version {
        return command.stale_for(transaction, account_ref, current_version, "ops_native_version_stale").await;
    }
    let wanted = if archive { "archived" } else { "active" };
    if state.as_deref() == Some(wanted) {
        let receipt = command.unchanged(account_ref, current_version, "ops_native_unchanged");
        return finish_receipt(transaction, receipt, Disposition::Applied).await;
    }
    let next_version = current_version + 1;
    if archive {
        sqlx::query("UPDATE linggan_ops_account SET native_record_state='archived',ledger_state='native_archived', \
                     native_archived_at=scope_001_now(),native_archive_reason=$2,native_version=$3,native_updated_by_member_ref=$4 \
                     WHERE account_ref=$1")
            .bind(account_ref).bind(&reason).bind(next_version).bind(member.member_ref).execute(&mut *transaction).await
            .map_err(|_| WriteError::Unavailable)?;
    } else {
        sqlx::query("UPDATE linggan_ops_account SET native_record_state='active',ledger_state='native_active', \
                     native_archived_at=NULL,native_archive_reason=NULL,native_version=$2,native_updated_by_member_ref=$3 \
                     WHERE account_ref=$1")
            .bind(account_ref).bind(next_version).bind(member.member_ref).execute(&mut *transaction).await
            .map_err(|_| WriteError::Unavailable)?;
    }
    let receipt = command.accepted(account_ref, next_version);
    finish_receipt(transaction, receipt, Disposition::Applied).await
}

async fn identity_claimed(
    transaction: &mut Transaction<'_, Postgres>,
    platform: &str,
    identity: &str,
) -> Result<bool, WriteError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM linggan_ops_account WHERE platform=$1 AND platform_user_id=$2)")
        .bind(platform)
        .bind(identity)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| WriteError::Unavailable)
}

struct PreparedAccount {
    request_id: Uuid,
    domain_ref: Uuid,
    platform: String,
    account_name: String,
    profile_url: Option<String>,
    platform_user_id: Option<String>,
    handle: Option<String>,
    status: String,
    is_retained: bool,
    follower_count: Option<i64>,
    device_code: Option<String>,
    ip_location: Option<String>,
    notes: Option<String>,
}

impl PreparedAccount {
    fn parse(body: CreateAccountBody) -> Result<Self, WriteError> {
        let platform = choice(&body.platform, &["xhs", "douyin"])?;
        let account_name = required(&body.account_name, 512)?;
        let profile_url = optional_url(body.profile_url)?;
        let platform_user_id = optional(body.platform_user_id, 128)?;
        if platform_user_id.as_deref().is_some_and(|value| platform != "xhs" || !is_xhs_id(value)) {
            return Err(WriteError::Invalid("ops_native_account_identity_invalid"));
        }
        let status = body
            .status
            .map(|value| choice(&value, &["active", "warming", "paused", "archived"]))
            .transpose()?
            .unwrap_or_else(|| "active".to_owned());
        if body.follower_count.is_some_and(|value| value < 0) {
            return Err(WriteError::Invalid("ops_native_account_invalid"));
        }
        Ok(Self {
            request_id: body.request_id,
            domain_ref: body.domain_ref,
            platform,
            account_name,
            profile_url,
            platform_user_id,
            handle: optional(body.handle, 512)?,
            status,
            is_retained: body.is_retained.unwrap_or(true),
            follower_count: body.follower_count,
            device_code: optional(body.device_code, 512)?,
            ip_location: optional(body.ip_location, 512)?,
            notes: optional(body.notes, 4_000)?,
        })
    }

    fn profile_state(&self) -> &'static str {
        if self.platform_user_id.is_some() {
            "parsed"
        } else if self.profile_url.is_some() {
            "pending_match"
        } else {
            "missing"
        }
    }
}

struct PreparedAccountUpdate {
    request_id: Uuid,
    expected_version: i64,
    account_name: String,
    profile_url: Option<String>,
    handle: Option<String>,
    status: String,
    is_retained: bool,
    follower_count: Option<i64>,
    device_code: Option<String>,
    ip_location: Option<String>,
    notes: Option<String>,
}

impl PreparedAccountUpdate {
    fn parse(body: UpdateAccountBody) -> Result<Self, WriteError> {
        if body.expected_version < 1 || body.follower_count.is_some_and(|value| value < 0) {
            return Err(WriteError::Invalid("ops_native_account_update_invalid"));
        }
        Ok(Self {
            request_id: body.request_id,
            expected_version: body.expected_version,
            account_name: required(&body.account_name, 512)?,
            profile_url: optional_url(body.profile_url)?,
            handle: optional(body.handle, 512)?,
            status: choice(&body.status, &["active", "warming", "paused"])?,
            is_retained: body.is_retained,
            follower_count: body.follower_count,
            device_code: optional(body.device_code, 512)?,
            ip_location: optional(body.ip_location, 512)?,
            notes: optional(body.notes, 4_000)?,
        })
    }
}
