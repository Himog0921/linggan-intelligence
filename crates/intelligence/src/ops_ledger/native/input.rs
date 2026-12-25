use super::*;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateAccountBody {
    pub(super) request_id: Uuid,
    pub(super) domain_ref: Uuid,
    pub(super) platform: String,
    pub(super) account_name: String,
    pub(super) profile_url: Option<String>,
    pub(super) platform_user_id: Option<String>,
    pub(super) handle: Option<String>,
    pub(super) status: Option<String>,
    pub(super) is_retained: Option<bool>,
    pub(super) follower_count: Option<i64>,
    pub(super) device_code: Option<String>,
    pub(super) ip_location: Option<String>,
    pub(super) notes: Option<String>,
}

/// Ordinary account maintenance deliberately cannot change platform or platform identity.
/// Those fields bind a stable external account and need their own administrator-only correction
/// workflow rather than becoming an accidental side effect of editing a display name.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateAccountBody {
    pub(super) request_id: Uuid,
    pub(super) expected_version: i64,
    pub(super) account_name: String,
    pub(super) profile_url: Option<String>,
    pub(super) handle: Option<String>,
    pub(super) status: String,
    pub(super) is_retained: bool,
    pub(super) follower_count: Option<i64>,
    pub(super) device_code: Option<String>,
    pub(super) ip_location: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountLifecycleBody {
    pub(super) request_id: Uuid,
    pub(super) expected_version: i64,
    pub(super) reason: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreatePublicationBody {
    pub request_id: Uuid,
    pub(super) account_ref: Uuid,
    pub(super) publication_url: String,
    pub(super) canonical_url: Option<String>,
    pub(super) published_at: Option<String>,
    pub(super) published_on: Option<String>,
    pub(super) title: Option<String>,
    pub(super) body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) creation: Option<CreationPublicationBody>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreationPublicationBody {
    pub(super) work_id: Uuid,
    pub(super) expected_revision: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferAccountResponsibilityBody {
    pub(super) request_id: Uuid,
    pub(super) next_member_ref: Option<Uuid>,
    pub(super) expected_version: i64,
    pub(super) reason: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordViewBody {
    pub request_id: Uuid,
    pub(super) report_kind: String,
    pub(super) view_count: Option<i64>,
    pub(super) as_of: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordCoverClickRateBody {
    pub(super) request_id: Uuid,
    pub(super) report_kind: String,
    pub(super) rate_bps: Option<i32>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordExecutionLocatorBody {
    pub(super) request_id: Uuid,
    pub(super) signed_locator: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordDailyBody {
    pub(super) request_id: Uuid,
    pub(super) daily_ref: Option<Uuid>,
    pub(super) business_date: String,
    pub(super) links_opened_count: Option<i32>,
    pub(super) followers_gained: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) push_cards_count: Option<i32>,
    pub(super) expected_version: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublicationLinkInput {
    pub(super) account_ref: Uuid,
    pub(super) publication_url: String,
}

pub(super) fn required(value: &str, maximum: usize) -> Result<String, WriteError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > maximum {
        return Err(WriteError::Invalid("ops_native_input_invalid"));
    }
    Ok(value.to_owned())
}

pub(super) fn optional(value: Option<String>, maximum: usize) -> Result<Option<String>, WriteError> {
    value.map(|value| required(&value, maximum)).transpose()
}

pub(super) fn choice(value: &str, options: &[&str]) -> Result<String, WriteError> {
    let value = value.trim();
    options.contains(&value).then(|| value.to_owned()).ok_or(WriteError::Invalid("ops_native_input_invalid"))
}

pub(super) fn required_url(value: &str) -> Result<String, WriteError> {
    let value = required(value, 4_096)?;
    if !(value.starts_with("https://") || value.starts_with("http://")) || value.chars().any(char::is_whitespace) {
        return Err(WriteError::Invalid("ops_native_url_invalid"));
    }
    Ok(value)
}

pub(super) fn optional_url(value: Option<String>) -> Result<Option<String>, WriteError> {
    value.map(|value| required_url(&value)).transpose()
}

pub(super) fn is_xhs_id(value: &str) -> bool {
    value.len() == 24 && value.bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
}

pub(super) fn is_date(value: &str) -> bool {
    let Some((year, month, day)) =
        value.split_once('-').and_then(|(year, rest)| rest.split_once('-').map(|(month, day)| (year, month, day)))
    else {
        return false;
    };
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || !year.bytes().all(|byte| byte.is_ascii_digit())
        || !month.bytes().all(|byte| byte.is_ascii_digit())
        || !day.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let year: i32 = match year.parse() {
        Ok(year) => year,
        Err(_) => return false,
    };
    let month: u32 = match month.parse() {
        Ok(month) => month,
        Err(_) => return false,
    };
    let day: u32 = match day.parse() {
        Ok(day) => day,
        Err(_) => return false,
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    year >= 1 && (1..=days).contains(&day)
}

pub(super) fn publication_date(
    published_at: Option<String>,
    published_on: Option<String>,
) -> Result<(String, Option<String>, Option<String>), WriteError> {
    match (published_at, published_on) {
        (Some(instant), None) if has_offset_timestamp(&instant) => {
            Ok(("instant".to_owned(), Some(instant.trim().to_owned()), None))
        }
        (None, Some(day)) if is_date(day.trim()) => Ok(("day".to_owned(), None, Some(day.trim().to_owned()))),
        _ => Err(WriteError::Invalid("ops_native_publication_date_invalid")),
    }
}

pub(super) fn has_offset_timestamp(value: &str) -> bool {
    let value = value.trim();
    let Some((date, time)) = value.split_once('T') else {
        return false;
    };
    if !is_date(date) {
        return false;
    }
    if let Some(clock) = time.strip_suffix('Z') {
        return is_clock(clock);
    }
    let Some(index) = time.rfind(['+', '-']) else {
        return false;
    };
    let (clock, offset) = time.split_at(index);
    is_clock(clock) && is_offset(&offset[1..])
}

fn is_clock(value: &str) -> bool {
    let (clock, fractional) =
        value.split_once('.').map_or((value, None), |(clock, fractional)| (clock, Some(fractional)));
    if fractional
        .is_some_and(|fractional| fractional.is_empty() || !fractional.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return false;
    }
    let Some((hours, rest)) = clock.split_once(':') else {
        return false;
    };
    let Some((minutes, seconds)) = rest.split_once(':') else {
        return false;
    };
    time_part(hours, 23) && time_part(minutes, 59) && time_part(seconds, 59)
}

fn is_offset(value: &str) -> bool {
    let Some((hours, minutes)) = value.split_once(':') else {
        return false;
    };
    time_part(hours, 15) && time_part(minutes, 59)
}

fn time_part(value: &str, maximum: u8) -> bool {
    value.len() == 2
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<u8>().is_ok_and(|value| value <= maximum)
}
