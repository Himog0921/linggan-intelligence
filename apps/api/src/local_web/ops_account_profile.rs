use linggan_intelligence::ops_ledger::xhs_profile_id;
use url::Url;

const INVALID: &str = "ops_xhs_profile_link_invalid";
const UNAVAILABLE: &str = "ops_xhs_profile_link_unavailable";

pub(in crate::local_web) fn is_short_host(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("xhslink.cn" | "www.xhslink.cn" | "xhslink.com" | "www.xhslink.com")
    )
}

pub(in crate::local_web) fn is_xhs_host(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("xiaohongshu.com" | "www.xiaohongshu.com")
    )
}

pub(in crate::local_web) fn is_standard_web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

pub(super) async fn profile_for_save(
    platform: &str,
    profile: Option<String>,
) -> Result<Option<String>, &'static str> {
    let Some(value) = profile else {
        return Ok(None);
    };
    if platform != "xhs" {
        return Ok(Some(value));
    }
    let url = Url::parse(&value).map_err(|_| INVALID)?;
    if !is_short_host(&url) && !is_xhs_host(&url) {
        return Ok(Some(value));
    }
    let id = resolve_xhs_profile(url, redirect_location).await?;
    Ok(Some(format!(
        "https://www.xiaohongshu.com/user/profile/{id}"
    )))
}

async fn resolve_xhs_profile(
    mut url: Url,
    redirect: impl AsyncFn(&Url) -> Option<String>,
) -> Result<String, &'static str> {
    for _ in 0..3 {
        if !is_standard_web_url(&url) {
            return Err(INVALID);
        }
        if is_xhs_host(&url) {
            return xhs_profile_id(url.as_str()).ok_or(INVALID);
        }
        if !is_short_host(&url) {
            return Err(INVALID);
        }
        url.set_scheme("https").map_err(|_| INVALID)?;
        let location = redirect(&url).await.ok_or(UNAVAILABLE)?;
        url = url.join(&location).map_err(|_| INVALID)?;
    }
    if is_standard_web_url(&url) && is_xhs_host(&url) {
        return xhs_profile_id(url.as_str()).ok_or(INVALID);
    }
    Err(INVALID)
}

// Read a redirect header from the platform short-link service. The subprocess never follows
// a redirect, and the caller accepts a profile destination without requesting that page.
pub(in crate::local_web) async fn redirect_location(url: &Url) -> Option<String> {
    let result = tokio::process::Command::new("/usr/bin/curl")
        .kill_on_drop(true)
        .args([
            "--disable",
            "--silent",
            "--globoff",
            "--proto",
            "=https",
            "--max-time",
            "2",
            "--output",
            "/dev/null",
            "--write-out",
            "%{redirect_url}",
            "--url",
            url.as_str(),
        ])
        .output()
        .await
        .ok()?;
    if !result.status.success() || result.stdout.is_empty() {
        return None;
    }
    String::from_utf8(result.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn accepts_only_platform_profile_destinations() {
        let short = Url::parse("https://xhslink.cn/a/example").unwrap();
        let valid = resolve_xhs_profile(short.clone(), async |url| {
            assert_eq!(url.host_str(), Some("xhslink.cn"));
            Some("https://www.xiaohongshu.com/user/profile/0123456789abcdef01234567?q=1".into())
        })
        .await;
        assert_eq!(valid, Ok("0123456789abcdef01234567".into()));
        for destination in [
            "https://www.xiaohongshu.com/explore/0123456789abcdef01234567",
            "https://other.example/user/profile/0123456789abcdef01234567",
            "https://www.xiaohongshu.com:4433/user/profile/0123456789abcdef01234567",
        ] {
            assert_eq!(
                resolve_xhs_profile(short.clone(), async |url| {
                    assert_eq!(url, &short);
                    Some(destination.into())
                })
                .await,
                Err(INVALID)
            );
        }
        assert_eq!(
            resolve_xhs_profile(short, async |_| None).await,
            Err(UNAVAILABLE)
        );
    }
}
