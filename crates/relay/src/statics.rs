//! Static client files (tech §4.5 `GET /` and hashed assets): the trunk `dist/` directory, with
//! precompressed `.br` siblings served when the client accepts brotli.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

/// Maps a request path to a file under `root`, refusing anything that could escape it.
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let mut out = root.to_path_buf();
    for seg in path.split('/') {
        if seg.is_empty() || seg.starts_with('.') || seg.contains(['\\', '%', ':', '\0']) {
            return None;
        }
        out.push(seg);
    }
    Some(out)
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "txt" | "ron" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Trunk names hashed assets `<name>-<16+ hex>.<ext>`; those never change, so cache forever.
fn is_hashed(p: &Path) -> bool {
    let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let stem = stem.trim_end_matches("_bg");
    stem.rsplit_once('-')
        .is_some_and(|(_, h)| h.len() >= 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn cache_control(root: &Path, path: &Path) -> &'static str {
    if path.file_name().is_some_and(|n| n == "index.html") {
        "no-cache"
    } else if is_hashed(path) {
        "public, max-age=31536000, immutable"
    } else if path
        .strip_prefix(root)
        .ok()
        .is_some_and(|rel| rel.starts_with("music"))
        && path.extension().and_then(|e| e.to_str()) == Some("m4a")
    {
        "public, max-age=86400"
    } else {
        "public, max-age=300"
    }
}

pub async fn serve(root: &Path, method: &Method, uri: &Uri, headers: &HeaderMap) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(path) = resolve(root, uri.path()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let br = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|e| e.trim().starts_with("br")));
    let mut encoded = None;
    if br {
        let mut p = path.clone().into_os_string();
        p.push(".br");
        if let Ok(bytes) = tokio::fs::read(&p).await {
            encoded = Some(bytes);
        }
    }
    let (bytes, is_br) = match encoded {
        Some(b) => (b, true),
        None => match tokio::fs::read(&path).await {
            Ok(b) => (b, false),
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        },
    };
    let cache = cache_control(root, &path);
    let mut res = Response::new(if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes)
    });
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&path)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    if is_br {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("br"));
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_escape_the_root() {
        let root = Path::new("/srv/dist");
        assert_eq!(resolve(root, "/"), Some(root.join("index.html")));
        assert_eq!(resolve(root, "/a/b.js"), Some(root.join("a/b.js")));
        for bad in [
            "/../etc/passwd",
            "/a/../../x",
            "/.git/config",
            "/a//b",
            "/%2e%2e/x",
            "/a\\b",
        ] {
            assert_eq!(resolve(root, bad), None, "{bad}");
        }
    }

    #[test]
    fn hashed_assets_are_recognised() {
        assert!(is_hashed(Path::new("client-1a2b3c4d5e6f7a8b_bg.wasm")));
        assert!(is_hashed(Path::new("client-1a2b3c4d5e6f7a8b.js")));
        assert!(!is_hashed(Path::new("favicon.ico")));
        assert!(!is_hashed(Path::new("my-icon.png")));
    }

    #[tokio::test]
    async fn music_assets_get_audio_mp4_and_cache_headers() {
        let dir = std::env::temp_dir().join(format!(
            "spellpaint-relay-music-test-{}",
            std::process::id()
        ));
        let music = dir.join("music");
        tokio::fs::create_dir_all(&music).await.unwrap();
        tokio::fs::write(music.join("track.m4a"), b"fake-m4a")
            .await
            .unwrap();
        tokio::fs::write(music.join("manifest.json"), b"{}")
            .await
            .unwrap();

        let track_uri: Uri = "/music/track.m4a".parse().unwrap();
        let track_res = serve(&dir, &Method::GET, &track_uri, &HeaderMap::new()).await;
        assert_eq!(track_res.status(), StatusCode::OK);
        assert_eq!(
            track_res.headers().get(header::CONTENT_TYPE).unwrap(),
            "audio/mp4"
        );
        assert_eq!(
            track_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=86400"
        );

        let manifest_uri: Uri = "/music/manifest.json".parse().unwrap();
        let manifest_res = serve(&dir, &Method::GET, &manifest_uri, &HeaderMap::new()).await;
        assert_eq!(manifest_res.status(), StatusCode::OK);
        assert_eq!(
            manifest_res.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        assert_eq!(
            manifest_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=300"
        );

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
