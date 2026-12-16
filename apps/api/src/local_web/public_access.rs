//! Explicit HTTPS entry for the internal team. The listener remains on loopback; a proxy may
//! forward one configured host, while every other Host keeps the existing local-only boundary.
use super::{LocalWebState, ops_auth};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{io, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct PublicAccess {
    origin: Option<Arc<str>>,
    host: Option<Arc<str>>,
    browser_enabled: bool,
}

impl PublicAccess {
    pub(super) fn from_environment() -> io::Result<Self> {
        match std::env::var("LINGGAN_PUBLIC_ORIGIN") {
            Ok(value) => {
                if std::env::var("LINGGAN_OPS_COOKIE_SECURE").as_deref() != Ok("1") {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "LINGGAN_OPS_COOKIE_SECURE=1 is required with LINGGAN_PUBLIC_ORIGIN",
                    ));
                }
                let mut access = Self::parse(&value)?;
                access.browser_enabled =
                    std::env::var("LINGGAN_PUBLIC_BROWSER").as_deref() == Ok("enabled");
                Ok(access)
            }
            Err(std::env::VarError::NotPresent) => Ok(Self::default()),
            Err(_) => Err(invalid_origin()),
        }
    }

    pub(super) fn parse(value: &str) -> io::Result<Self> {
        let uri: axum::http::Uri = value.parse().map_err(|_| invalid_origin())?;
        let authority = uri.authority().ok_or_else(invalid_origin)?;
        if uri.scheme_str() != Some("https")
            || value != format!("https://{authority}")
            || authority.port_u16().is_some()
            || authority.as_str() != authority.host()
            || !authority.host().contains('.')
            || authority.host().parse::<std::net::IpAddr>().is_ok()
        {
            return Err(invalid_origin());
        }
        Ok(Self {
            origin: Some(Arc::from(value)),
            host: Some(Arc::from(authority.as_str())),
            browser_enabled: false,
        })
    }

    #[cfg(test)]
    pub(super) fn enable_browser_for_test(mut self) -> Self {
        self.browser_enabled = true;
        self
    }

    pub(super) fn is_public_host(&self, host: &str) -> bool {
        self.host.as_deref() == Some(host)
    }

    pub(super) fn allows_public_origin(&self, headers: &HeaderMap) -> bool {
        let Some(origin) = self.origin.as_deref() else {
            return false;
        };
        if !headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|host| self.is_public_host(host))
        {
            return false;
        }
        if headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| !matches!(value, "same-origin" | "none"))
        {
            return false;
        }
        headers
            .get(header::ORIGIN)
            .is_none_or(|value| value.to_str().is_ok_and(|value| value == origin))
    }

    fn allows_public_request(&self, method: &Method, headers: &HeaderMap) -> bool {
        if !self.allows_public_origin(headers) {
            return false;
        }
        method == Method::GET
            || method == Method::HEAD
            || method == Method::OPTIONS
            || headers
                .get(header::ORIGIN)
                .and_then(|value| value.to_str().ok())
                == self.origin.as_deref()
    }
}

fn invalid_origin() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "LINGGAN_PUBLIC_ORIGIN must be one HTTPS hostname without a path or port",
    )
}

fn is_local_host(host: &str) -> bool {
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    matches!(name, "localhost" | "127.0.0.1") && port.parse::<u16>().is_ok_and(|port| port > 0)
}

/// A copied credential link can be opened from a team chat or another website. Only the
/// anonymous HTML document is allowed here; credential submission remains a same-origin POST.
fn linked_credential_page(method: &Method, path: &str, headers: &HeaderMap) -> bool {
    method == Method::GET
        && matches!(path, "/cli" | "/invite/accept" | "/password-reset")
        && !headers.contains_key(header::ORIGIN)
        && headers
            .get("sec-fetch-site")
            .is_some_and(|site| site == "same-site" || site == "cross-site")
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|mode| mode == "navigate")
        && headers
            .get("sec-fetch-dest")
            .is_some_and(|dest| dest == "document")
}

fn anonymous_path(method: &Method, path: &str) -> bool {
    (method == Method::GET
        && matches!(
            path,
            "/cli"
                | "/cli/install.sh"
                | "/cli/lgi-macos-arm64"
                | "/"
                | "/login"
                | "/invite/accept"
                | "/password-reset"
        ))
        || (method == Method::GET && path.starts_with("/ui-assets/"))
        || (method == Method::POST
            && matches!(
                path,
                "/api/local/auth/cli/exchange"
                    | "/api/local/auth/login"
                    | "/api/local/auth/logout"
                    | "/api/local/auth/invitations/accept"
                    | "/api/local/auth/password-reset/accept"
            ))
}

/// The public member surface includes the Operations ledgers, writing, Opportunity v2
/// claiming/corrections, and account security. Other Intelligence areas remain admin-only.
fn member_path(method: &Method, path: &str) -> bool {
    (method == Method::GET
        && matches!(
            path,
            "/ops"
                | "/ops/publications"
                | "/ops/accounts"
                | "/ops/daily"
                | "/ops/creation"
                | "/opportunity"
                | "/settings/account"
                | "/api/local/auth/session"
                | "/api/local/opportunity/status"
                | "/api/local/opportunity/v2/status"
                | "/api/local/opportunity/v2/domains"
                | "/api/local/ops/businesses"
                | "/api/local/ops/account-creation-businesses"
                | "/api/local/ops/summary"
                | "/api/local/ops/publications"
                | "/api/local/ops/accounts"
                | "/api/local/ops/members"
                | "/api/local/ops/daily"
                | "/api/local/ops/export"
        ))
        || (method == Method::GET && path.starts_with("/ops/covers/"))
        || (method == Method::POST && path == "/api/local/ops/publication-syncs")
        || (method == Method::GET
            && path
                .strip_prefix("/api/local/ops/publication-syncs/")
                .is_some_and(|reference| uuid::Uuid::parse_str(reference).is_ok()))
        || (method == Method::POST && path == "/api/local/auth/password/change")
        || (method == Method::POST && path.starts_with("/api/local/ops/native/"))
        || opportunity_member_path(method, path)
        || super::creation_members::public_member_path(method, path)
}

fn opportunity_member_path(method: &Method, path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/api/local/opportunity/v2/") else {
        return false;
    };
    let parts = rest.split('/').collect::<Vec<_>>();
    match (method, parts.as_slice()) {
        (&Method::GET, ["domains", domain, "weeks", week]) => {
            uuid::Uuid::parse_str(domain).is_ok() && !week.is_empty()
        }
        (&Method::GET, ["domains", domain, "items", source_kind, source_ref]) => {
            uuid::Uuid::parse_str(domain).is_ok()
                && matches!(
                    *source_kind,
                    "own_hit" | "external_hit" | "comment_problem" | "manual_seed"
                )
                && uuid::Uuid::parse_str(source_ref).is_ok()
        }
        (&Method::GET, ["domains", domain, "problems", problem])
        | (&Method::GET, ["domains", domain, "problems", problem, "comments"])
        | (&Method::GET, ["domains", domain, "problems", problem, "works"]) => {
            uuid::Uuid::parse_str(domain).is_ok() && uuid::Uuid::parse_str(problem).is_ok()
        }
        (&Method::POST, ["picks", pick, "claim" | "corrections"]) => {
            uuid::Uuid::parse_str(pick).is_ok()
        }
        (&Method::POST, ["corrections", decision, "undo"]) => {
            uuid::Uuid::parse_str(decision).is_ok()
        }
        (&Method::POST, ["problems", problem, "supply-disputes"]) => {
            uuid::Uuid::parse_str(problem).is_ok()
        }
        _ => false,
    }
}

pub(super) async fn guard(
    State((state, access)): State<(LocalWebState, PublicAccess)>,
    mut request: Request,
    next: Next,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let is_public = access.is_public_host(host);
    if request
        .uri()
        .path()
        .starts_with(super::browser_station::PREFIX)
    {
        if !access.browser_enabled
            || !is_public
            || request
                .headers()
                .get("x-forwarded-proto")
                .and_then(|value| value.to_str().ok())
                != Some("https")
        {
            return StatusCode::FORBIDDEN.into_response();
        }
        // Machine routes have per-installation proof. They never use the team's session cookie.
        let mut response = next.run(request).await;
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("private, no-store"),
        );
        return response;
    }
    if access.origin.is_some() {
        if is_public {
            if request
                .headers()
                .get("x-forwarded-proto")
                .and_then(|value| value.to_str().ok())
                != Some("https")
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            let path = request.uri().path();
            if !access.allows_public_request(request.method(), request.headers())
                && !linked_credential_page(request.method(), path, request.headers())
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            if path == "/health"
                || path == "/api/local/discovery-packages"
                || matches!(
                    path,
                    "/api/local/collection/authorizations"
                        | "/api/local/collection/archive-requests"
                        | "/api/local/collection/work-order-leases"
                        | "/api/local/collection/material-deepening"
                )
                || path.starts_with("/api/local/producer/")
                || path.starts_with("/api/local/stations")
                || path.starts_with("/api/local/dispatch/")
            {
                return StatusCode::FORBIDDEN.into_response();
            }
            if !anonymous_path(request.method(), path) {
                match ops_auth::current_member(&state, request.headers()).await {
                    Ok(member)
                        if member.role == "admin"
                            || member_path(request.method(), path)
                            || super::note_jobs::member_route(request.method(), path)
                            || (request.method() == Method::GET
                                && path == "/api/local/auth/cli")
                            || (request.method() == Method::POST
                                && path == "/api/local/auth/cli/approve")
                            || super::note_jobs::research_read(
                                &state,
                                &member,
                                request.method(),
                                request.uri(),
                            )
                            .await
                            || path == "/api/local/auth/logout" => {}
                    Ok(_) => return StatusCode::FORBIDDEN.into_response(),
                    Err(response) => return response,
                }
            }
        } else if !is_local_host(host)
            || request.headers().contains_key("x-forwarded-proto")
            || request.headers().contains_key("cf-connecting-ip")
            || request.headers().contains_key("forwarded")
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    request.extensions_mut().insert(access);
    let mut response = next.run(request).await;
    if is_public && response.headers().get(header::CACHE_CONTROL).is_none() {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("private, no-store"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{HeaderValue, Request},
    };
    use tower::ServiceExt;

    #[test]
    fn public_origin_is_exact_https_and_does_not_accept_cross_site_requests() {
        for invalid in [
            "http://intelligence.example.com",
            "https://localhost",
            "https://intelligence.example.com:443",
            "https://intelligence.example.com/path",
        ] {
            assert!(PublicAccess::parse(invalid).is_err(), "{invalid}");
        }
        let access = PublicAccess::parse("https://intelligence.example.com").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("intelligence.example.com"),
        );
        assert!(access.allows_public_request(&Method::GET, &headers));
        assert!(!access.allows_public_request(&Method::POST, &headers));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://intelligence.example.com"),
        );
        assert!(access.allows_public_request(&Method::POST, &headers));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://elsewhere.example.com"),
        );
        assert!(!access.allows_public_request(&Method::POST, &headers));
    }

    #[test]
    fn public_anonymous_routes_cover_login_logout_and_static_assets() {
        assert!(anonymous_path(&Method::GET, "/login"));
        assert!(anonymous_path(&Method::POST, "/api/local/auth/login"));
        assert!(anonymous_path(&Method::POST, "/api/local/auth/logout"));
        assert!(anonymous_path(&Method::GET, "/password-reset"));
        assert!(anonymous_path(
            &Method::POST,
            "/api/local/auth/password-reset/accept"
        ));
        assert!(!anonymous_path(
            &Method::POST,
            "/api/local/auth/members/00000000-0000-0000-0000-000000000000/password-reset"
        ));
        assert!(!anonymous_path(&Method::GET, "/api/local/auth/groups"));
        assert!(!anonymous_path(&Method::GET, "/corpus/evidence"));
        assert!(!anonymous_path(&Method::GET, "/api/local/work-resources"));
        assert!(!anonymous_path(&Method::GET, "/api/local/media/id/hash"));
    }

    #[test]
    fn public_member_routes_allow_opportunity_v2_and_keep_admin_surfaces_closed() {
        let id = "00000000-0000-4000-8000-000000000001";
        let problem = "00000000-0000-4000-8000-000000000002";
        for (method, path) in [
            (Method::GET, "/opportunity".to_owned()),
            (Method::GET, "/api/local/opportunity/status".to_owned()),
            (Method::GET, "/api/local/opportunity/v2/status".to_owned()),
            (Method::GET, "/api/local/opportunity/v2/domains".to_owned()),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/weeks/current"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/items/own_hit/{problem}"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/items/external_hit/{problem}"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/items/manual_seed/{problem}"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/problems/{problem}"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/problems/{problem}/comments"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/problems/{problem}/works"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/picks/{problem}/claim"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/picks/{problem}/corrections"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/corrections/{problem}/undo"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/problems/{problem}/supply-disputes"),
            ),
        ] {
            assert!(
                member_path(&method, &path),
                "expected member access: {method} {path}"
            );
        }
        for (method, path) in [
            (Method::GET, "/corpus/evidence".to_owned()),
            (Method::GET, "/corpus/comments".to_owned()),
            (Method::GET, "/topics".to_owned()),
            (Method::GET, "/collection".to_owned()),
            (Method::GET, "/api/local/corpus/shell".to_owned()),
            (
                Method::GET,
                format!("/api/local/opportunity/domains/{id}/opportunities"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/domains/{id}/weeks/current"),
            ),
            (
                Method::POST,
                "/api/local/opportunity/v2/picks/not-a-uuid/claim".to_owned(),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/items/invalid_kind/{problem}"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/policy"),
            ),
            (
                Method::PUT,
                format!("/api/local/opportunity/v2/domains/{id}/policy"),
            ),
            (
                Method::GET,
                format!("/api/local/opportunity/v2/domains/{id}/manual-seeds"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/domains/{id}/manual-seeds"),
            ),
            (
                Method::POST,
                format!("/api/local/opportunity/v2/domains/{id}/candidates/refresh"),
            ),
            (
                Method::DELETE,
                format!("/api/local/opportunity/v2/domains/{id}/manual-seeds/{problem}"),
            ),
        ] {
            assert!(
                !member_path(&method, &path),
                "expected member denial: {method} {path}"
            );
        }
    }

    #[tokio::test]
    async fn public_credential_links_accept_only_top_level_navigation_from_other_sites() {
        let app = super::super::router_with_public_access(
            LocalWebState {
                database: super::super::LocalDatabaseState::NotConfigured,
                active_media_sessions: Arc::new(tokio::sync::Mutex::new(Default::default())),
                account_digest_key: None,
            },
            PublicAccess::parse("https://intelligence.example.com").unwrap(),
        );
        let navigate = |method: &'static str, path: &str, site, mode, dest| {
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "intelligence.example.com")
                .header("x-forwarded-proto", "https")
                .header("sec-fetch-site", site)
                .header("sec-fetch-mode", mode)
                .header("sec-fetch-dest", dest)
        };
        for path in ["/invite/accept", "/password-reset"] {
            for site in ["same-site", "cross-site"] {
                let request = navigate("GET", path, site, "navigate", "document")
                    .body(Body::empty())
                    .unwrap();
                let response = app.clone().oneshot(request).await.unwrap();
                // This router test can run with or without a built web entry.
                assert!(
                    matches!(
                        response.status(),
                        StatusCode::OK | StatusCode::SERVICE_UNAVAILABLE
                    ),
                    "{path}: {}",
                    response.status()
                );
            }
        }
        let foreign_origin = navigate(
            "GET",
            "/password-reset",
            "cross-site",
            "navigate",
            "document",
        )
        .header(header::ORIGIN, "https://other.example.com");
        for request in [
            navigate("GET", "/password-reset", "cross-site", "navigate", "iframe"),
            navigate("GET", "/invite/accept", "cross-site", "cors", "empty"),
            navigate(
                "GET",
                "/settings/team",
                "cross-site",
                "navigate",
                "document",
            ),
            navigate(
                "POST",
                "/api/local/auth/password-reset/accept",
                "cross-site",
                "navigate",
                "document",
            ),
            navigate(
                "POST",
                "/api/local/auth/invitations/accept",
                "cross-site",
                "navigate",
                "document",
            ),
            foreign_origin,
        ] {
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }

    #[tokio::test]
    async fn public_router_denies_machine_and_untrusted_hosts_before_any_handler() {
        let app = super::super::router_with_public_access(
            LocalWebState {
                database: super::super::LocalDatabaseState::NotConfigured,
                active_media_sessions: Arc::new(tokio::sync::Mutex::new(Default::default())),
                account_digest_key: None,
            },
            PublicAccess::parse("https://intelligence.example.com").unwrap(),
        );
        for (host, forwarded, path, expected) in [
            (
                "intelligence.example.com",
                "https",
                "/health",
                StatusCode::FORBIDDEN,
            ),
            (
                "intelligence.example.com",
                "https",
                "/api/local/stations",
                StatusCode::FORBIDDEN,
            ),
            (
                "intelligence.example.com",
                "https",
                "/api/local/discovery-packages",
                StatusCode::FORBIDDEN,
            ),
            (
                "intelligence.example.com",
                "https",
                "/api/local/collection/authorizations",
                StatusCode::FORBIDDEN,
            ),
            (
                "intelligence.example.com",
                "https",
                "/api/local/collection/work-order-leases",
                StatusCode::FORBIDDEN,
            ),
            (
                "intelligence.example.com",
                "http",
                "/login",
                StatusCode::FORBIDDEN,
            ),
            (
                "elsewhere.example.com",
                "https",
                "/login",
                StatusCode::FORBIDDEN,
            ),
            ("localhost:3001", "https", "/health", StatusCode::FORBIDDEN),
        ] {
            let request = Request::builder()
                .uri(path)
                .header(header::HOST, host)
                .header("x-forwarded-proto", forwarded)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), expected, "{host} {path}");
        }
        let local = Request::builder()
            .uri("/health")
            .header(header::HOST, "localhost:3001")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(local).await.unwrap().status(),
            StatusCode::OK
        );
        let public_login = Request::builder()
            .uri("/login")
            .header(header::HOST, "intelligence.example.com")
            .header("x-forwarded-proto", "https")
            .body(Body::empty())
            .unwrap();
        assert_ne!(
            app.oneshot(public_login).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
}
