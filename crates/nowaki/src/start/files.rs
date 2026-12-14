//! Static files of `nowaki start`: the content-hashed `/_nowaki/*` build assets (in memory
//! up to a size cap) and `public/`.

use super::*;

/// A `/_nowaki/*` file in memory. Names are content-hashed, so they never change while running.
pub(super) struct Asset {
    content_type: &'static str,
    body: crate::encoding::Variants,
}

/// Files above this stay on disk and are read per request, uncompressed.
const ASSET_MEMORY_MAX: u64 = 8 * 1024 * 1024;

/// Loads `dist/client` (flat) into memory, pairing each file with the `.br` / `.gz` siblings that
/// `nowaki build` wrote.
pub(super) fn load_assets(client_dir: &std::path::Path) -> HashMap<String, Asset> {
    let mut out = HashMap::new();
    let Ok(dir) = std::fs::read_dir(client_dir) else {
        return out;
    };
    for entry in dir.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.ends_with(".gz")
            || name.ends_with(".br")
            || asset_name(&format!("/_nowaki/{name}")).is_none()
        {
            continue;
        }
        let path = entry.path();
        if !entry
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= ASSET_MEMORY_MAX)
        {
            continue;
        }
        let Ok(plain) = std::fs::read(&path) else {
            continue;
        };
        let sibling = |ext: &str| {
            std::fs::read(client_dir.join(format!("{name}.{ext}")))
                .ok()
                .map(axum::body::Bytes::from)
        };
        let body = crate::encoding::Variants::new(plain.into(), sibling("gz"), sibling("br"));
        out.insert(
            name.clone(),
            Asset {
                content_type: content_type(&name),
                body,
            },
        );
    }
    out
}

/// A `dist/public/*` file. Read from disk on each request (public/ can hold large media); the
/// index is built once at startup, so a miss costs a map lookup and nothing else.
pub(super) struct PublicFile {
    path: PathBuf,
    content_type: &'static str,
    /// Weak ETag from size and mtime: the files are never rewritten while `nowaki start` runs.
    etag: String,
}

/// Keyed by the URL path as requests send it: file names are percent-encoded the way a browser
/// would (`/a b.txt` → `/a%20b.txt`), and the decoded form is kept too for clients that don't.
pub(super) fn load_public(dir: &Path) -> HashMap<String, PublicFile> {
    let mut out = HashMap::new();
    for (url, path) in nowaki_core::public::list(dir).unwrap_or_default() {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let encoded = url_encode_path(&url);
        let content_type = nowaki_core::public::content_type(&url);
        let file = || PublicFile {
            path: path.clone(),
            content_type,
            etag: format!("W/\"{:x}-{:x}\"", meta.len(), mtime),
        };
        if encoded != url {
            out.insert(encoded, file());
        }
        out.insert(url, file());
    }
    out
}

/// Percent-encodes what a browser would in a path: everything but unreserved characters, `/`,
/// and the sub-delims that are safe in a path segment.
fn url_encode_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `no-cache` with an ETag: public/ names aren't hashed, so a browser revalidates each use and
/// gets a 304 while the file is unchanged. HTML files too under `NOWAKI_CSP`: the nonce goes only
/// on what Nowaki renders, never into a file's own tags, so the body is the same every time.
pub(super) async fn serve_public(file: &PublicFile, req: &axum::http::HeaderMap) -> Response {
    let not_modified = req
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .any(|t| t.trim() == file.etag || t.trim() == "*")
        });
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, file.content_type)
        .header(header::CACHE_CONTROL, "public, no-cache")
        .header(header::ETAG, &file.etag);
    if not_modified {
        return builder
            .status(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
    }
    match tokio::fs::read(&file.path).await {
        Ok(bytes) => builder
            .body(Body::from(bytes))
            .unwrap_or_else(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

pub(super) async fn serve_static(
    state: &ProdState,
    path: &str,
    req: &axum::http::HeaderMap,
) -> Response {
    let Some(name) = asset_name(path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    if let Some(asset) = state.assets.get(name) {
        let builder = Response::builder()
            .header(header::CONTENT_TYPE, asset.content_type)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable");
        return asset.body.respond(req, builder, 200);
    }
    let file = state.client_dir.join(name);
    match tokio::fs::read(&file).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, content_type(name)),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// The file name a `/_nowaki/<name>` request may serve from dist/client, or None.
/// Build output names are only [A-Za-z0-9._-], so anything else is rejected rather than
/// trusting the OS to split it: on Windows `\`, `C:` and `..` would escape dist/client.
fn asset_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix("/_nowaki/")?;
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    ok.then_some(name)
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_name_accepts_build_output_names() {
        assert_eq!(
            asset_name("/_nowaki/islands.ed8bc7e5.js"),
            Some("islands.ed8bc7e5.js")
        );
        assert_eq!(
            asset_name("/_nowaki/Badge.css.1a2b3c4d.js"),
            Some("Badge.css.1a2b3c4d.js")
        );
        assert_eq!(
            asset_name("/_nowaki/font_x-1.02b54027.woff2"),
            Some("font_x-1.02b54027.woff2")
        );
    }

    #[test]
    fn asset_name_rejects_traversal_on_every_os() {
        for path in [
            "/_nowaki/../../Cargo.toml",
            "/_nowaki/foo/../../etc/passwd",
            "/_nowaki/..\\..\\.env",
            "/_nowaki/C:\\Windows\\win.ini",
            "/_nowaki/C:win.ini",
            "/_nowaki/%2e%2e%2f.env",
            "/_nowaki/.env",
            "/_nowaki/..",
            "/_nowaki/",
            "/other/islands.js",
        ] {
            assert_eq!(asset_name(path), None, "{path} must be rejected");
        }
    }
}
