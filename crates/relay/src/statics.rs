//! Static client files (tech §4.5 `GET /` and hashed assets): the trunk `dist/` directory, with
//! precompressed `.br` siblings served when the client accepts brotli.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use futures_core::Stream;
use tokio::io::{AsyncRead, ReadBuf};

use crate::idle::Open;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

struct FileStream {
    file: tokio::fs::File,
    /// Counts the download until its last byte is handed over or the client is gone.
    _answer: Option<Open>,
}

impl Stream for FileStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
        let mut read_buf = ReadBuf::new(&mut buf);
        match Pin::new(&mut self.file).poll_read(cx, &mut read_buf) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => {
                let n = read_buf.filled().len();
                if n == 0 {
                    Poll::Ready(None)
                } else {
                    buf.truncate(n);
                    Poll::Ready(Some(Ok(Bytes::from(buf))))
                }
            }
            Poll::Ready(Err(e)) => Poll::Ready(Some(Err(e))),
        }
    }
}

/// Maps a request path to a file under `root`, refusing anything that could escape it.
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = path.trim_start_matches('/');
    let path = match path {
        "" => "index.html",
        "feedback" | "feedback/" => "feedback/index.html",
        _ => path,
    };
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
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "txt" | "ron" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

/// Returns `true` when `name` ends with `-<6+ hex digits>` (ignoring an optional `_bg` suffix),
/// matching Trunk's unpadded 64-bit hex hashes (e.g. `client-77b8c06c70e3f4e_bg.wasm`, which has
/// 15 hex chars when the leading nibble is 0, or shorter test hashes like `client-abc123.js`) and
/// wasm-bindgen's snippet directory names (`client-cda1b8d006d10648`).
fn has_hex_hash_suffix(name: &str) -> bool {
    let name = name.trim_end_matches("_bg");
    name.rsplit_once('-').is_some_and(|(prefix, h)| {
        !prefix.is_empty() && h.len() >= 6 && h.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Trunk names hashed assets `<name>-<hex>[_bg].<ext>` and wasm-bindgen places JS snippets under
/// `snippets/<crate>-<hex>/...`; those never change at a given URL, so cache forever.
fn is_hashed(rel: &Path) -> bool {
    if rel
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(has_hex_hash_suffix)
    {
        return true;
    }
    let mut comps = rel.components().filter_map(|c| match c {
        std::path::Component::Normal(s) => s.to_str(),
        _ => None,
    });
    comps.next() == Some("snippets") && comps.next().is_some_and(has_hex_hash_suffix)
}

fn cache_control(root: &Path, path: &Path) -> &'static str {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let file_name = rel.file_name().and_then(|n| n.to_str());
    let is_music_audio = rel.starts_with("music")
        && matches!(
            rel.extension().and_then(|e| e.to_str()),
            Some("m4a" | "opus")
        );
    if matches!(
        file_name,
        Some("index.html" | "element-map.html" | "version.json")
    ) {
        "no-cache"
    } else if matches!(file_name, Some("manifest.json")) {
        "public, max-age=300"
    } else if is_hashed(rel) || is_music_audio {
        "public, max-age=31536000, immutable"
    } else if matches!(file_name, Some("favicon.ico" | "favicon.svg")) {
        "public, max-age=86400"
    } else {
        "public, max-age=300"
    }
}

pub async fn serve(
    root: &Path,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    answer: Option<Open>,
) -> Response {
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
    let mut selected: Option<(PathBuf, u64, bool)> = None;
    if br {
        let mut p = path.clone().into_os_string();
        p.push(".br");
        let br_path = PathBuf::from(p);
        if let Ok(meta) = tokio::fs::metadata(&br_path).await
            && meta.is_file()
        {
            selected = Some((br_path, meta.len(), true));
        }
    }
    let (file_path, meta_len, is_br) = match selected {
        Some(s) => s,
        None => match tokio::fs::metadata(&path).await {
            Ok(meta) if meta.is_file() => (path.clone(), meta.len(), false),
            _ => return StatusCode::NOT_FOUND.into_response(),
        },
    };
    let cache = cache_control(root, &path);
    let (len, body) = if method == Method::HEAD {
        (meta_len, Body::empty())
    } else {
        match tokio::fs::File::open(&file_path).await {
            Ok(file) => match file.metadata().await {
                Ok(meta) if meta.is_file() => (
                    meta.len(),
                    Body::from_stream(FileStream {
                        file,
                        _answer: answer,
                    }),
                ),
                _ => return StatusCode::NOT_FOUND.into_response(),
            },
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        }
    };
    let mut res = Response::new(body);
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&path)),
    );
    if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
        h.insert(header::CONTENT_LENGTH, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    if path
        .strip_prefix(root)
        .is_ok_and(|p| p.starts_with("feedback"))
    {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("frame-ancestors 'self'"),
        );
        h.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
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
        assert_eq!(
            resolve(root, "/feedback"),
            Some(root.join("feedback/index.html"))
        );
        assert_eq!(
            resolve(root, "/feedback/"),
            Some(root.join("feedback/index.html"))
        );
        assert_eq!(
            resolve(root, "/feedback/index.html"),
            Some(root.join("feedback/index.html"))
        );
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
        assert!(is_hashed(Path::new("client-77b8c06c70e3f4e_bg.wasm")));
        assert!(is_hashed(Path::new("client-abc123_bg.wasm")));
        assert!(is_hashed(Path::new("client-1a2b3c4d5e6f7a8b.js")));
        assert!(is_hashed(Path::new("client-abc123.js")));
        assert!(is_hashed(Path::new(
            "snippets/client-cda1b8d006d10648/src/audio.js"
        )));
        assert!(is_hashed(Path::new("favicon-abc123.svg")));
        assert!(!is_hashed(Path::new("favicon.ico")));
        assert!(!is_hashed(Path::new("my-icon.png")));
        assert!(!is_hashed(Path::new("index.html")));
        assert!(!is_hashed(Path::new("version.json")));
        assert!(!is_hashed(Path::new("music/manifest.json")));
        assert!(!is_hashed(Path::new("snippets/plain/audio.js")));
    }

    #[tokio::test]
    async fn music_assets_get_audio_mp4_and_cache_headers() {
        let dir = std::env::temp_dir().join(format!(
            "artificers-relay-music-test-{}",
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
        let track_res = serve(&dir, &Method::GET, &track_uri, &HeaderMap::new(), None).await;
        assert_eq!(track_res.status(), StatusCode::OK);
        assert_eq!(
            track_res.headers().get(header::CONTENT_TYPE).unwrap(),
            "audio/mp4"
        );
        assert_eq!(
            track_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=31536000, immutable"
        );

        let manifest_uri: Uri = "/music/manifest.json".parse().unwrap();
        let manifest_res = serve(&dir, &Method::GET, &manifest_uri, &HeaderMap::new(), None).await;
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

    #[tokio::test]
    async fn cache_control_headers_for_entry_hashed_snippets_music_and_favicon() {
        let dir = std::env::temp_dir().join(format!(
            "artificers-relay-cache-headers-test-{}",
            std::process::id()
        ));
        let snippets = dir.join("snippets/client-cda1b8d006d10648/src");
        let music = dir.join("music");
        tokio::fs::create_dir_all(&snippets).await.unwrap();
        tokio::fs::create_dir_all(&music).await.unwrap();

        tokio::fs::write(dir.join("index.html"), b"<!doctype html>")
            .await
            .unwrap();
        tokio::fs::write(dir.join("element-map.html"), b"<!doctype html>")
            .await
            .unwrap();
        tokio::fs::write(dir.join("version.json"), b"{\"sim\":1}")
            .await
            .unwrap();
        tokio::fs::write(dir.join("manifest.json"), b"{}")
            .await
            .unwrap();
        tokio::fs::write(dir.join("client-abc123_bg.wasm"), b"\0asm")
            .await
            .unwrap();
        tokio::fs::write(dir.join("client-77b8c06c70e3f4e_bg.wasm"), b"\0asm")
            .await
            .unwrap();
        tokio::fs::write(dir.join("client-77b8c06c70e3f4e_bg.wasm.br"), b"br-bytes")
            .await
            .unwrap();
        tokio::fs::write(dir.join("client-abc123.js"), b"export {};")
            .await
            .unwrap();
        tokio::fs::write(snippets.join("audio.js"), b"export {};")
            .await
            .unwrap();
        tokio::fs::write(music.join("track.m4a"), b"m4a-bytes")
            .await
            .unwrap();
        tokio::fs::write(music.join("loop.opus"), b"OggS")
            .await
            .unwrap();
        tokio::fs::write(dir.join("favicon.ico"), b"\0\0\x01\0")
            .await
            .unwrap();
        tokio::fs::write(dir.join("favicon-abc123.svg"), b"<svg/>")
            .await
            .unwrap();

        let cases = [
            ("/", "text/html; charset=utf-8", "no-cache"),
            ("/index.html", "text/html; charset=utf-8", "no-cache"),
            ("/element-map.html", "text/html; charset=utf-8", "no-cache"),
            ("/version.json", "application/json", "no-cache"),
            ("/manifest.json", "application/json", "public, max-age=300"),
            (
                "/client-abc123_bg.wasm",
                "application/wasm",
                "public, max-age=31536000, immutable",
            ),
            (
                "/client-77b8c06c70e3f4e_bg.wasm",
                "application/wasm",
                "public, max-age=31536000, immutable",
            ),
            (
                "/client-abc123.js",
                "text/javascript; charset=utf-8",
                "public, max-age=31536000, immutable",
            ),
            (
                "/snippets/client-cda1b8d006d10648/src/audio.js",
                "text/javascript; charset=utf-8",
                "public, max-age=31536000, immutable",
            ),
            (
                "/music/track.m4a",
                "audio/mp4",
                "public, max-age=31536000, immutable",
            ),
            (
                "/music/loop.opus",
                "audio/ogg",
                "public, max-age=31536000, immutable",
            ),
            ("/favicon.ico", "image/x-icon", "public, max-age=86400"),
            (
                "/favicon-abc123.svg",
                "image/svg+xml",
                "public, max-age=31536000, immutable",
            ),
        ];

        for (path, want_ct, want_cc) in cases {
            let uri: Uri = path.parse().unwrap();
            let res = serve(&dir, &Method::GET, &uri, &HeaderMap::new(), None).await;
            assert_eq!(res.status(), StatusCode::OK, "path={path}");
            assert_eq!(
                res.headers().get(header::CONTENT_TYPE).unwrap(),
                want_ct,
                "content-type for {path}"
            );
            assert_eq!(
                res.headers().get(header::CACHE_CONTROL).unwrap(),
                want_cc,
                "cache-control for {path}"
            );
        }

        // Brotli sibling of a 15-hex-char Trunk WASM hash also serves immutable + Content-Encoding: br.
        let mut br_headers = HeaderMap::new();
        br_headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip, br"),
        );
        let br_uri: Uri = "/client-77b8c06c70e3f4e_bg.wasm".parse().unwrap();
        let br_res = serve(&dir, &Method::GET, &br_uri, &br_headers, None).await;
        assert_eq!(br_res.status(), StatusCode::OK);
        assert_eq!(
            br_res.headers().get(header::CONTENT_ENCODING).unwrap(),
            "br"
        );
        assert_eq!(
            br_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(br_res.headers().get(header::CONTENT_LENGTH).unwrap(), "8");

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn head_sets_content_length_with_empty_body_and_preserves_headers() {
        let dir =
            std::env::temp_dir().join(format!("artificers-relay-head-test-{}", std::process::id()));
        let feedback = dir.join("feedback");
        tokio::fs::create_dir_all(&feedback).await.unwrap();
        tokio::fs::write(dir.join("app.wasm"), b"0123456789")
            .await
            .unwrap();
        tokio::fs::write(dir.join("app.wasm.br"), b"12345")
            .await
            .unwrap();
        tokio::fs::write(feedback.join("index.html"), b"<p>hi</p>")
            .await
            .unwrap();

        let wasm_uri: Uri = "/app.wasm".parse().unwrap();
        let res = serve(&dir, &Method::HEAD, &wasm_uri, &HeaderMap::new(), None).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers().get(header::CONTENT_LENGTH).unwrap(), "10");
        assert_eq!(res.headers().get(header::VARY).unwrap(), "accept-encoding");
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(body.is_empty());

        let mut br_headers = HeaderMap::new();
        br_headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("br"));
        let br_res = serve(&dir, &Method::HEAD, &wasm_uri, &br_headers, None).await;
        assert_eq!(br_res.status(), StatusCode::OK);
        assert_eq!(br_res.headers().get(header::CONTENT_LENGTH).unwrap(), "5");
        assert_eq!(
            br_res.headers().get(header::CONTENT_ENCODING).unwrap(),
            "br"
        );
        let br_body = axum::body::to_bytes(br_res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(br_body.is_empty());

        let fb_uri: Uri = "/feedback".parse().unwrap();
        let fb_res = serve(&dir, &Method::HEAD, &fb_uri, &HeaderMap::new(), None).await;
        assert_eq!(fb_res.status(), StatusCode::OK);
        assert_eq!(fb_res.headers().get(header::CONTENT_LENGTH).unwrap(), "9");
        assert_eq!(
            fb_res
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap(),
            "frame-ancestors 'self'"
        );
        assert_eq!(
            fb_res
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            fb_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-cache"
        );

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
