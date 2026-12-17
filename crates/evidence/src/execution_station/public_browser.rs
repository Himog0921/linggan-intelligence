use super::*;
use crate::collection_control::{
    CREDENTIAL_VALID_FOR_DAYS, CollectionControlError, constant_time_equal, sha256_hex,
    validate_installation_credential_in,
};

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicBrowserStation {
    pub installation_ref: Uuid,
    pub station_ref: Uuid,
    pub station_display_name: String,
    pub station_accepting: bool,
    pub xhs_cooldown_until_ms: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum BrowserPairingError {
    #[error("pairing code is invalid, expired or already used")]
    InvalidCode,
    #[error("the installation identity is already registered")]
    InstallationConflict,
    #[error("the plugin version is unsupported")]
    UnsupportedVersion,
    #[error(transparent)]
    Station(#[from] StationError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// The code is a 244-bit secret. The raw value is returned once to the operator.
pub async fn issue_browser_pairing_code(
    database: &Database,
    station_ref: Uuid,
    issued_by: Uuid,
) -> Result<String, BrowserPairingError> {
    let mut tx = database.pool().begin().await?;
    lock_station(&mut tx, station_ref).await?;
    let code = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO execution_station_pairing_code (station_ref,code_hash,issued_by,expires_at)
         VALUES ($1,$2,$3,scope_001_now()+interval '15 minutes')
         ON CONFLICT(station_ref) DO UPDATE SET code_hash=EXCLUDED.code_hash,
         issued_by=EXCLUDED.issued_by,issued_at=EXCLUDED.issued_at,
         expires_at=EXCLUDED.expires_at,consumed_by=NULL",
    )
    .bind(station_ref)
    .bind(sha256_hex(code.as_bytes()))
    .bind(issued_by)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(code)
}

pub async fn pair_public_browser(
    database: &Database,
    code: &str,
    check_in: &InstallationCheckIn<'_>,
    credential: &str,
) -> Result<PublicBrowserStation, BrowserPairingError> {
    if !version_at_least(check_in.plugin_version, MINIMUM_PLUGIN_VERSION) {
        return Err(BrowserPairingError::UnsupportedVersion);
    }
    let mut tx = database.pool().begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,410))")
        .bind(check_in.install_key)
        .execute(&mut *tx)
        .await?;
    let hash = sha256_hex(code.as_bytes());
    let station_ref: Uuid = sqlx::query_scalar(
        "SELECT station_ref FROM execution_station_pairing_code
         WHERE code_hash=$1 AND expires_at>scope_001_now()",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(BrowserPairingError::InvalidCode)?;
    let (station_display_name, mut station_accepting) = lock_station(&mut tx, station_ref).await?;
    // Lock in the same order as issuance. Recheck after an operator rotates the code.
    let consumed_by: Option<Uuid> = sqlx::query_scalar(
        "SELECT consumed_by FROM execution_station_pairing_code
         WHERE station_ref=$1 AND code_hash=$2 AND expires_at>scope_001_now() FOR UPDATE",
    )
    .bind(station_ref)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(BrowserPairingError::InvalidCode)?;

    let installation_ref = if let Some(installation_ref) = consumed_by {
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT install_key FROM plugin_installation
             WHERE installation_ref=$1 AND station_ref=$2 AND superseded_at IS NULL
               AND public_paired_at IS NOT NULL",
        )
        .bind(installation_ref)
        .bind(station_ref)
        .fetch_optional(&mut *tx)
        .await?;
        if existing.as_deref() != Some(check_in.install_key)
            || !validate_installation_credential_in(&mut tx, installation_ref, credential).await?
        {
            return Err(BrowserPairingError::InvalidCode);
        }
        installation_ref
    } else {
        if let Some(installation_ref) =
            existing_public_installation(&mut tx, station_ref, check_in.install_key, credential)
                .await?
        {
            sqlx::query(
                "UPDATE installation_credential SET expires_at=scope_001_now()+make_interval(days=>$2)
                 WHERE installation_ref=$1 AND revoked_at IS NULL AND activated_at IS NOT NULL",
            )
            .bind(installation_ref).bind(CREDENTIAL_VALID_FOR_DAYS).execute(&mut *tx).await?;
            sqlx::query(
                "UPDATE execution_station_pairing_code SET consumed_by=$2 WHERE station_ref=$1",
            )
            .bind(station_ref)
            .bind(installation_ref)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Ok(PublicBrowserStation {
                installation_ref,
                station_ref,
                station_display_name,
                station_accepting,
                xhs_cooldown_until_ms: None,
            });
        }
        let installation_ref = Uuid::new_v4();
        supersede_active_installation(&mut tx, station_ref, installation_ref).await?;
        insert_installation(&mut tx, installation_ref, check_in, Some(station_ref), None).await?;
        sqlx::query(
            "UPDATE plugin_installation SET public_paired_at=scope_001_now(),claim_kind='person'
             WHERE installation_ref=$1",
        )
        .bind(installation_ref)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO installation_credential
              (credential_ref,installation_ref,credential_hash,hash_version,activated_at,expires_at)
             VALUES ($1,$2,$3,'sha256-v1',scope_001_now(),scope_001_now()+make_interval(days=>$4))",
        )
        .bind(Uuid::new_v4())
        .bind(installation_ref)
        .bind(sha256_hex(credential.as_bytes()))
        .bind(CREDENTIAL_VALID_FOR_DAYS)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE execution_station_pairing_code SET consumed_by=$2 WHERE station_ref=$1",
        )
        .bind(station_ref)
        .bind(installation_ref)
        .execute(&mut *tx)
        .await?;
        station_accepting = enable_default_acceptance_after_claim(&mut tx, station_ref).await?;
        installation_ref
    };
    tx.commit().await?;
    Ok(PublicBrowserStation {
        installation_ref,
        station_ref,
        station_display_name,
        station_accepting,
        xhs_cooldown_until_ms: None,
    })
}

async fn existing_public_installation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    station_ref: Uuid,
    install_key: &str,
    credential: &str,
) -> Result<Option<Uuid>, BrowserPairingError> {
    let Some((installation_ref, same_station)) = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT installation_ref,COALESCE(station_ref=$2,false) AND public_paired_at IS NOT NULL
           AND superseded_at IS NULL FROM plugin_installation WHERE install_key=$1
         ORDER BY first_seen_at DESC LIMIT 1 FOR UPDATE",
    )
    .bind(install_key)
    .bind(station_ref)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    if same_station
        && authenticate_installation_check_in_in(tx, installation_ref, Some(credential)).await?
    {
        Ok(Some(installation_ref))
    } else {
        Err(BrowserPairingError::InstallationConflict)
    }
}

async fn lock_station(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    station_ref: Uuid,
) -> Result<(String, bool), StationError> {
    sqlx::query_as(
        "SELECT display_name,accepting_tasks FROM execution_station
         WHERE station_ref=$1 AND retired_at IS NULL FOR UPDATE",
    )
    .bind(station_ref)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StationError::UnknownStation)
}

/// Public routes use only a currently active credential issued through explicit pairing.
pub async fn authenticate_public_browser(
    database: &Database,
    install_key: &str,
    credential: &str,
) -> Result<PublicBrowserStation, CollectionControlError> {
    let row: Option<(Uuid, Uuid, String, bool, String, Option<i64>)> = sqlx::query_as(
        "SELECT i.installation_ref,s.station_ref,s.display_name,s.accepting_tasks,c.credential_hash,
                (SELECT (extract(epoch FROM cooldown.until_at)*1000)::bigint
                 FROM collection_installation_risk_cooldown cooldown
                 WHERE cooldown.installation_ref=i.installation_ref AND cooldown.platform='xhs'
                   AND cooldown.until_at>scope_001_now())
         FROM plugin_installation i
         JOIN execution_station s USING (station_ref)
         JOIN installation_credential c USING (installation_ref)
         WHERE i.install_key=$1 AND i.public_paired_at IS NOT NULL AND i.superseded_at IS NULL
           AND s.retired_at IS NULL AND c.revoked_at IS NULL
           AND c.activated_at IS NOT NULL AND c.expires_at>scope_001_now()
         ORDER BY c.issued_at DESC LIMIT 1",
    )
    .bind(install_key)
    .fetch_optional(database.pool())
    .await?;
    let expected = row
        .as_ref()
        .map(|r| r.4.as_str())
        .unwrap_or("0000000000000000000000000000000000000000000000000000000000000000");
    if !constant_time_equal(
        sha256_hex(credential.as_bytes()).as_bytes(),
        expected.as_bytes(),
    ) {
        return Err(CollectionControlError::InvalidCredential);
    }
    let (
        installation_ref,
        station_ref,
        station_display_name,
        station_accepting,
        _,
        xhs_cooldown_until_ms,
    ) = row.ok_or(CollectionControlError::InvalidCredential)?;
    Ok(PublicBrowserStation {
        installation_ref,
        station_ref,
        station_display_name,
        station_accepting,
        xhs_cooldown_until_ms,
    })
}

pub async fn touch_public_browser(
    database: &Database,
    station: &PublicBrowserStation,
    plugin_version: &str,
    capabilities: &Value,
    selector_health: Option<&Value>,
) -> Result<(), sqlx::Error> {
    let report = crate::selector_health::accepted_selector_health(selector_health);
    sqlx::query(
        "UPDATE plugin_installation SET last_seen_at=scope_001_now(),plugin_version=$2,capabilities=$3,
             selector_health=COALESCE($4::jsonb,selector_health)
         WHERE installation_ref=$1 AND superseded_at IS NULL
           AND (last_seen_at<scope_001_now()-interval '45 seconds'
                OR plugin_version<>$2 OR capabilities IS DISTINCT FROM $3
                OR ($4::jsonb IS NOT NULL AND selector_health IS DISTINCT FROM $4))",
    )
    .bind(station.installation_ref)
    .bind(plugin_version)
    .bind(capabilities)
    .bind(report.as_ref())
    .execute(database.pool())
    .await?;
    Ok(())
}
