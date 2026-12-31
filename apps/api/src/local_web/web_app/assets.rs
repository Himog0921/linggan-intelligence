use super::WebAppConfig;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path as FsPath, PathBuf},
    sync::{OnceLock, RwLock},
    time::SystemTime,
};
use tokio::io::AsyncReadExt;

/// 静态资源只允许这些类型：Vite 产物的脚本、样式、图片和字体。入口 HTML 与构建信息不经这里。
const ASSET_TYPES: &[(&str, &str)] = &[
    ("js", "text/javascript; charset=utf-8"),
    ("css", "text/css; charset=utf-8"),
    ("svg", "image/svg+xml"),
    ("json", "application/json"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("woff2", "font/woff2"),
];

/// 这些字体和许可文件不是 Vite 指纹产物，但属于本次发布时明确随前端带上的固定原件。
/// 用精确清单而非放宽目录服务：字体 URL 与可见许可可读，其他嵌套文件仍不可枚举或读取。
const FONT_ASSETS: &[(&str, &str)] = &[
    ("fonts/lids/NOTICE.txt", "text/plain; charset=utf-8"),
    ("fonts/lids/manifest.json", "application/json"),
    ("fonts/lids/albertsans/AlbertSans[wght].woff2", "font/woff2"),
    ("fonts/lids/albertsans/OFL.txt", "text/plain; charset=utf-8"),
    ("fonts/lids/alumnisans/AlumniSans[wght].woff2", "font/woff2"),
    ("fonts/lids/alumnisans/OFL.txt", "text/plain; charset=utf-8"),
    (
        "fonts/lids/jetbrainsmono/JetBrainsMono[wght].woff2",
        "font/woff2",
    ),
    (
        "fonts/lids/jetbrainsmono/OFL.txt",
        "text/plain; charset=utf-8",
    ),
    ("fonts/lids/manrope/Manrope[wght].woff2", "font/woff2"),
    ("fonts/lids/manrope/OFL.txt", "text/plain; charset=utf-8"),
    ("fonts/lids/opposans/OPPOSans40.ttf", "font/ttf"),
    (
        "fonts/lids/opposans/LICENSE.txt",
        "text/plain; charset=utf-8",
    ),
];

#[derive(Clone, PartialEq, Eq)]
struct AssetStamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

impl AssetStamp {
    fn from_metadata(meta: &std::fs::Metadata) -> Option<Self> {
        let modified = meta.modified().ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Some(Self {
                modified,
                len: meta.len(),
                ino: meta.ino(),
                ctime: meta.ctime(),
                ctime_nsec: meta.ctime_nsec(),
            })
        }
        #[cfg(not(unix))]
        {
            Some(Self {
                modified,
                len: meta.len(),
            })
        }
    }
}

#[derive(Clone)]
struct CachedEtag {
    stamp: AssetStamp,
    etag: HeaderValue,
}

fn asset_etag_cache() -> &'static RwLock<HashMap<PathBuf, CachedEtag>> {
    static CACHE: OnceLock<RwLock<HashMap<PathBuf, CachedEtag>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn cached_etag_for(path: &FsPath, stamp: &AssetStamp) -> Option<HeaderValue> {
    let guard = asset_etag_cache().read().ok()?;
    let entry = guard.get(path)?;
    (entry.stamp == *stamp).then(|| entry.etag.clone())
}

fn store_cached_etag(path: PathBuf, stamp: AssetStamp, etag: HeaderValue) {
    if let Ok(mut guard) = asset_etag_cache().write() {
        guard.insert(path, CachedEtag { stamp, etag });
    }
}

fn compute_etag(bytes: &[u8]) -> Option<HeaderValue> {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(18);
    hex.push('"');
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex.push('"');
    HeaderValue::from_str(&hex).ok()
}

fn etag_matches(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let Ok(expected) = etag.to_str() else {
        return false;
    };
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|candidate| {
            candidate
                .split(',')
                .map(str::trim)
                .any(|tag| tag == "*" || tag == expected || tag.strip_prefix("W/") == Some(expected))
        })
}

fn finalize_asset_response(
    mut response: Response,
    file: &str,
    content_type: Option<&'static str>,
    etag: Option<HeaderValue>,
) -> Response {
    let response_headers = response.headers_mut();
    if let Some(content_type) = content_type {
        response_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    }
    if let Some(etag) = etag {
        response_headers.insert(header::ETAG, etag);
    }
    // Vite 文件名带内容指纹，内容变了名字就变，可以长期缓存；旧名字在新构建里自然消失。
    // 许可原件与原字体没有指纹，故不得标记 immutable，但支持 ETag / 304 条件复用。
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(asset_cache_control(file)),
    );
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

pub(super) async fn asset(
    State(config): State<WebAppConfig>,
    headers: HeaderMap,
    Path(file): Path<String>,
) -> Response {
    let Some(content_type) = asset_content_type(&file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = config.dist.join(&file);
    let Ok(mut opened) = tokio::fs::File::open(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(meta) = opened.metadata().await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let stamp = AssetStamp::from_metadata(&meta);
    if let Some(ref stamp_ref) = stamp
        && let Some(etag) = cached_etag_for(&path, stamp_ref)
        && etag_matches(&headers, &etag)
    {
        return finalize_asset_response(
            StatusCode::NOT_MODIFIED.into_response(),
            &file,
            None,
            Some(etag),
        );
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    if opened.read_to_end(&mut bytes).await.is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let etag = compute_etag(&bytes);
    if let (Some(stamp), Some(etag_ref)) = (stamp, etag.as_ref())
        && bytes.len() as u64 == stamp.len
    {
        store_cached_etag(path, stamp, etag_ref.clone());
    }
    let matched = etag.as_ref().is_some_and(|tag| etag_matches(&headers, tag));
    if matched {
        finalize_asset_response(
            StatusCode::NOT_MODIFIED.into_response(),
            &file,
            None,
            etag,
        )
    } else {
        finalize_asset_response(bytes.into_response(), &file, Some(content_type), etag)
    }
}

/// 只接受单段文件名：字母、数字、短横线、下划线，用点分段且必须有扩展名。
/// 例外是 `FONT_ASSETS` 的逐项许可字体路径；它们同样不是可浏览目录。
pub(super) fn asset_content_type(file: &str) -> Option<&'static str> {
    if let Some((_, content_type)) = FONT_ASSETS.iter().find(|(path, _)| *path == file) {
        return Some(*content_type);
    }
    let well_formed = file.len() <= 128
        && file.contains('.')
        && file.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        });
    if !well_formed
        || matches!(
            file.to_ascii_lowercase().as_str(),
            "build-info.json" | "package.json" | "package-lock.json"
        )
    {
        return None;
    }
    let extension = file.rsplit('.').next()?;
    ASSET_TYPES
        .iter()
        .find(|(known, _)| *known == extension)
        .map(|(_, content_type)| *content_type)
}

fn asset_cache_control(file: &str) -> &'static str {
    if FONT_ASSETS.iter().any(|(path, _)| *path == file) {
        "public, max-age=3600, must-revalidate"
    } else {
        "public, max-age=31536000, immutable"
    }
}
