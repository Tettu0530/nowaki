//! Who may reach the dev server: the `/@fs/` allow roots and denied files, the `Host` check
//! (DNS rebinding) and the WebSocket `Origin` check (CSWSH).

use super::*;

/// The allowed roots (`DevState::fs_allow`): the app root and the workspace root (shared
/// `node_modules` in pnpm workspaces and monorepos). Anything else (`/etc`, the home directory,
/// an `.env` outside the root) is rejected.
pub(super) fn compute_fs_allow(root: &Path) -> Vec<PathBuf> {
    let mut allow = Vec::new();
    if let Ok(c) = dunce::canonicalize(root) {
        allow.push(c);
    }
    if let Some(ws) = workspace_root(root) {
        if let Ok(c) = dunce::canonicalize(&ws) {
            if !allow.contains(&c) {
                allow.push(c);
            }
        }
    }
    allow
}

/// Nearest workspace boundary (`pnpm-workspace.yaml` or `.git`). Never the home directory or the
/// filesystem root (a dotfiles repository in `$HOME` would otherwise put all of it under `/@fs/`).
fn workspace_root(root: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .and_then(|h| dunce::canonicalize(h).ok());
    workspace_root_below(root, home.as_deref())
}

fn workspace_root_below(root: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let mut dir = Some(root);
    while let Some(d) = dir {
        let too_wide = d.parent().is_none()
            || home.is_some_and(|h| dunce::canonicalize(d).is_ok_and(|c| c == h) || d == h);
        if too_wide {
            return None;
        }
        if d.join("pnpm-workspace.yaml").is_file() || d.join(".git").exists() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Directory or file names refused anywhere under the allowed roots: VCS data, env files, and
/// credential stores (SSH, cloud CLIs, package registry tokens, Wrangler's `.dev.vars`).
const DENIED_NAMES: [&str; 14] = [
    ".git",
    ".env",
    ".ssh",
    ".aws",
    ".gnupg",
    ".docker",
    ".npmrc",
    ".yarnrc.yml",
    ".netrc",
    ".pypirc",
    ".dev.vars",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
];

/// Sensitive paths refused even under allowed roots (see `DENIED_NAMES`, `.env.*`, `.dev.vars.*`,
/// private keys and keystores by extension).
pub(crate) fn is_denied_fs_path(p: &Path) -> bool {
    p.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        DENIED_NAMES.contains(&s.as_ref()) || s.starts_with(".env.") || s.starts_with(".dev.vars.")
    }) || matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("pem" | "key" | "p12" | "pfx" | "jks" | "keystore")
    )
}

pub(super) fn fs_path_allowed(canon: &Path, allow: &[PathBuf]) -> bool {
    !is_denied_fs_path(canon) && allow.iter().any(|root| canon.starts_with(root))
}

/// Whether a `Host` value (with or without a port) names `localhost`, `127.0.0.1` or `::1`.
pub(crate) fn is_loopback_host(host: &str) -> bool {
    let h = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else if host.matches(':').count() >= 2 {
        // Unbracketed IPv6 (e.g. `::1`) has no port.
        host
    } else {
        host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
    };
    matches!(h, "localhost" | "127.0.0.1" | "::1")
}

/// DNS-rebinding guard for every dev route. On a loopback bind (the default 127.0.0.1) a page on
/// another domain can rebind its name to 127.0.0.1 and read dev responses same-origin: server-only
/// source with its source map, `/@fs/` files, `.npmrc`. The browser still sends the attacker's
/// name as `Host`, so only `localhost` / `127.0.0.1` / `[::1]` are accepted. A non-loopback bind
/// (`--host`, `--host <addr>`, `NOWAKI_HOST`; `expose`, read from the socket, so `--host 127.0.0.1`
/// stays loopback-only) exposes the server on purpose; it accepts IP literals (what a LAN device
/// types), `localhost` / `*.localhost`, mDNS `*.local` names, and the names in
/// `NOWAKI_DEV_ALLOWED_HOSTS` (comma-separated, `*` for any): a public name the attacker controls
/// could otherwise be rebound to the developer's machine and read through their browser. MCP and
/// devtools check the peer address on top of this and stay loopback-only. A request without Host
/// (no browser sends one) is let through.
pub(crate) fn dev_host_allowed(headers: &axum::http::HeaderMap, expose: bool) -> bool {
    match headers.get(header::HOST) {
        None => true,
        Some(v) => v.to_str().is_ok_and(|h| {
            is_loopback_host(h) || (expose && exposed_host_allowed(h, dev_allowed_hosts()))
        }),
    }
}

/// `NOWAKI_DEV_ALLOWED_HOSTS`, read once: lowercased names without ports.
fn dev_allowed_hosts() -> &'static [String] {
    static HOSTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    HOSTS.get_or_init(|| {
        std::env::var("NOWAKI_DEV_ALLOWED_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().trim_end_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    })
}

/// Whether an exposed bind accepts a `Host` (see `dev_host_allowed`).
fn exposed_host_allowed(host: &str, extra: &[String]) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        // A bracketed IPv6 literal.
        return rest
            .split(']')
            .next()
            .is_some_and(|ip| ip.parse::<std::net::Ipv6Addr>().is_ok());
    } else {
        host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name.parse::<std::net::Ipv4Addr>().is_ok()
        || name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || extra.iter().any(|e| e == "*" || *e == name)
}

pub(super) async fn host_guard(
    State(expose): State<bool>,
    req: Request,
    next: axum::middleware::Next,
) -> Response {
    if dev_host_allowed(req.headers(), expose) {
        return next.run(req).await;
    }
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("?");
    (
        StatusCode::FORBIDDEN,
        format!(
            "Blocked request: Host \"{host}\" is not allowed by the dev server. \
             Open it at localhost; `nowaki dev --host` also accepts IP addresses and *.local \
             names, and the names listed in NOWAKI_DEV_ALLOWED_HOSTS.\n"
        ),
    )
        .into_response()
}

/// Checks the `Origin` of a WebSocket upgrade (CSWSH guard). No `Origin` (not a browser) passes.
/// Otherwise the page must come from this dev server: an `Origin` equal to `Host` (when `Host`
/// passes [`dev_host_allowed`]), or an `Origin` on the dev server's own `port` whose host the
/// server answers to: `localhost` / `127.0.0.1` / `[::1]` (the default bind, and the extra
/// 127.0.0.1 listener of an exposed one), and with `--host` the names [`exposed_host_allowed`]
/// accepts (IP literals, `*.local`, `NOWAKI_DEV_ALLOWED_HOSTS`). Another server on localhost (a
/// different port) can't open the HMR or live socket.
pub(super) fn ws_origin_ok(headers: &axum::http::HeaderMap, expose: bool, port: u16) -> bool {
    ws_origin_allowed(headers, expose, port, dev_allowed_hosts())
}

fn ws_origin_allowed(
    headers: &axum::http::HeaderMap,
    expose: bool,
    port: u16,
    extra: &[String],
) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some((authority, origin_port)) = origin.to_str().ok().and_then(parse_origin) else {
        return false;
    };
    // The names the dev server answers to (as dev_host_allowed checks `Host`).
    let answers_to = |a: &str| is_loopback_host(a) || (expose && exposed_host_allowed(a, extra));
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    if host.is_some_and(|h| h.eq_ignore_ascii_case(authority)) {
        return answers_to(authority);
    }
    origin_port == port && answers_to(authority)
}

/// The authority (`host[:port]`, as `Host` writes it) and the port of an `http(s)://` Origin; the
/// port defaults to the scheme's. None for `null` or another scheme.
fn parse_origin(origin: &str) -> Option<(&str, u16)> {
    let (scheme, rest) = origin.split_once("://")?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.trim_end_matches('/');
    if authority.is_empty() || authority.contains(['/', '@', '?', '#']) {
        return None;
    }
    // `[::1]:3000` / `[::1]`, else `name:3000` / `name`.
    let port = if authority.starts_with('[') {
        authority.split_once("]:").map(|(_, p)| p)
    } else {
        authority.rsplit_once(':').map(|(_, p)| p)
    };
    let port = match port {
        Some(p) => p.parse().ok()?,
        None => default,
    };
    Some((authority, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_paths_outside_allow_roots() {
        let allow = vec![PathBuf::from("/proj/node_modules")];
        // Paths outside the allowed roots (arbitrary file reads).
        assert!(!fs_path_allowed(Path::new("/etc/passwd"), &allow));
        assert!(!fs_path_allowed(Path::new("/home/u/.ssh/id_rsa"), &allow));
        // A sibling directory that only shares the prefix.
        assert!(!fs_path_allowed(
            Path::new("/proj/node_modules_evil/x"),
            &allow
        ));
    }

    #[test]
    fn allows_paths_under_allow_roots() {
        let allow = vec![PathBuf::from("/proj/node_modules")];
        assert!(fs_path_allowed(
            Path::new("/proj/node_modules/.pnpm/preact@10/node_modules/preact/index.js"),
            &allow,
        ));
    }

    #[test]
    fn denies_sensitive_files_even_within_allow_roots() {
        let allow = vec![PathBuf::from("/proj")];
        // Never .env, files inside .git or private keys, even under an allowed root.
        assert!(!fs_path_allowed(Path::new("/proj/.env"), &allow));
        assert!(!fs_path_allowed(Path::new("/proj/.env.local"), &allow));
        assert!(!fs_path_allowed(Path::new("/proj/.git/config"), &allow));
        assert!(!fs_path_allowed(Path::new("/proj/keys/server.pem"), &allow));
        assert!(!fs_path_allowed(Path::new("/proj/id_rsa.key"), &allow));
        assert!(fs_path_allowed(
            Path::new("/proj/packages/ui/Button.tsx"),
            &allow
        ));
    }

    #[test]
    fn is_denied_fs_path_matches_components_not_substrings() {
        // A directory whose name merely contains "env" is not denied.
        assert!(!is_denied_fs_path(Path::new("/proj/environments/dev.js")));
        assert!(is_denied_fs_path(Path::new("/proj/.env.production")));
    }

    fn hdrs(pairs: &[(&str, &str)]) -> axum::http::HeaderMap {
        let mut h = axum::http::HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        h
    }

    #[test]
    fn ws_origin_rejects_cross_site() {
        // A cross-origin upgrade is refused on either bind (CSWSH).
        let h = hdrs(&[("host", "localhost:3000"), ("origin", "http://evil.com")]);
        assert!(!ws_origin_ok(&h, false, 3000));
        assert!(!ws_origin_ok(&h, true, 3000));
    }

    #[test]
    fn ws_origin_allows_same_origin_loopback() {
        let h = hdrs(&[
            ("host", "localhost:3000"),
            ("origin", "http://localhost:3000"),
        ]);
        assert!(ws_origin_ok(&h, false, 3000));
        let h2 = hdrs(&[
            ("host", "127.0.0.1:3000"),
            ("origin", "http://127.0.0.1:3000"),
        ]);
        assert!(ws_origin_ok(&h2, false, 3000));
    }

    #[test]
    fn ws_origin_defeats_dns_rebinding_on_default_bind() {
        // Origin matches a non-loopback Host: refused on a loopback bind, and when exposed too
        // unless the name is allowed (the Host check refuses the same names).
        let h = hdrs(&[
            ("host", "attacker.test:3000"),
            ("origin", "http://attacker.test:3000"),
        ]);
        assert!(!ws_origin_allowed(&h, false, 3000, &[]));
        assert!(!ws_origin_allowed(&h, true, 3000, &[]));
        assert!(ws_origin_allowed(
            &h,
            true,
            3000,
            &["attacker.test".to_string()]
        ));
    }

    #[test]
    fn ws_origin_allows_missing_origin() {
        // Non-browser WS clients (no Origin) are allowed.
        let h = hdrs(&[("host", "localhost:3000")]);
        assert!(ws_origin_ok(&h, false, 3000));
    }

    #[test]
    fn ws_origin_lan_same_origin_under_host() {
        // When exposed, a same-origin upgrade on a LAN IP is allowed.
        let h = hdrs(&[
            ("host", "192.168.1.10:3000"),
            ("origin", "http://192.168.1.10:3000"),
        ]);
        assert!(ws_origin_ok(&h, true, 3000));
        assert!(!ws_origin_ok(&h, false, 3000));
    }

    #[test]
    fn ws_origin_is_only_this_dev_server() {
        let ok = |host: &str, origin: &str, expose: bool| {
            let h = hdrs(&[("host", host), ("origin", origin)]);
            ws_origin_allowed(&h, expose, 3000, &["devbox.example.com".to_string()])
        };
        // Another dev server on localhost (another port) is not this one.
        assert!(!ok("localhost:3000", "http://localhost:5173", false));
        assert!(!ok("127.0.0.1:3000", "http://127.0.0.1:8080", false));
        assert!(!ok("localhost:3000", "http://[::1]:5173", true));
        assert!(!ok("localhost:3000", "http://localhost", false));
        // Its own port under another loopback name passes (localhost page, 127.0.0.1 socket).
        assert!(ok("127.0.0.1:3000", "http://localhost:3000", false));
        assert!(ok("localhost:3000", "http://[::1]:3000", false));
        // Exposed: the extra 127.0.0.1 listener, LAN IPs and allowlisted names on the same port.
        assert!(ok("10.0.0.5:3000", "http://127.0.0.1:3000", true));
        assert!(ok("127.0.0.1:3000", "http://10.0.0.5:3000", true));
        assert!(ok("10.0.0.5:3000", "http://devbox.example.com:3000", true));
        assert!(!ok("10.0.0.5:3000", "http://devbox.example.com:4000", true));
        assert!(!ok("10.0.0.5:3000", "http://other.example.com:3000", true));
        // Allowlisted names count only with --host.
        assert!(!ok(
            "localhost:3000",
            "http://devbox.example.com:3000",
            false
        ));
        // Behind a proxy that keeps Host, Origin == Host is the dev server's own origin.
        assert!(ok("devbox.example.com", "https://devbox.example.com", true));
        assert!(!ok(
            "devbox.example.com",
            "https://devbox.example.com",
            false
        ));
        // Not an http(s) origin.
        assert!(!ok("localhost:3000", "null", false));
        assert!(!ok("localhost:3000", "file://localhost:3000", false));
        assert!(!ok("localhost:3000", "http://localhost:abc", false));
    }

    #[test]
    fn parses_origins() {
        assert_eq!(
            parse_origin("http://localhost:3000"),
            Some(("localhost:3000", 3000))
        );
        assert_eq!(
            parse_origin("https://example.com"),
            Some(("example.com", 443))
        );
        assert_eq!(
            parse_origin("http://[::1]:3000"),
            Some(("[::1]:3000", 3000))
        );
        assert_eq!(parse_origin("http://[::1]"), Some(("[::1]", 80)));
        assert_eq!(parse_origin("http://a@b:1"), None);
        assert_eq!(parse_origin("null"), None);
    }

    #[test]
    fn loopback_host_parsing() {
        assert!(is_loopback_host("localhost:3000"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("[::1]:3000"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("192.168.1.10:3000"));
        assert!(!is_loopback_host("evil.com"));
    }

    #[test]
    fn dev_host_guard_defeats_dns_rebinding() {
        for ok in [
            "localhost:3000",
            "127.0.0.1:3000",
            "[::1]:3000",
            "localhost",
        ] {
            assert!(dev_host_allowed(&hdrs(&[("host", ok)]), false), "{ok}");
        }
        for bad in [
            "attacker.test:3000",
            "192.168.1.10:3000",
            "localhost.evil.com",
        ] {
            assert!(!dev_host_allowed(&hdrs(&[("host", bad)]), false), "{bad}");
        }
        assert!(dev_host_allowed(&hdrs(&[]), false));
        // --host: LAN addresses and local names, but not a public name that could be rebound.
        for ok in [
            "192.168.1.10:3000",
            "[fe80::1]:3000",
            "my-mac.local:3000",
            "app.localhost",
        ] {
            assert!(dev_host_allowed(&hdrs(&[("host", ok)]), true), "{ok}");
        }
        for bad in ["attacker.test:3000", "localhost.evil.com", "[evil.com]:80"] {
            assert!(!dev_host_allowed(&hdrs(&[("host", bad)]), true), "{bad}");
        }
    }

    #[test]
    fn exposed_host_allow_list() {
        let extra = vec!["devbox.example.com".to_string()];
        assert!(exposed_host_allowed("devbox.example.com:3000", &extra));
        assert!(exposed_host_allowed("DevBox.Example.com.", &extra));
        assert!(!exposed_host_allowed("other.example.com", &extra));
        assert!(exposed_host_allowed("anything.test", &["*".to_string()]));
        assert!(exposed_host_allowed("10.0.0.2", &[]));
    }

    /// Exposure comes from the bound socket (`listen::is_exposed`), the accepted `Host`s from the
    /// `--host` allowlist, and MCP / devtools check the peer on top: an exposed bind answers an
    /// allowlisted Host, refuses a foreign one, and never lets a LAN peer reach MCP.
    #[tokio::test]
    async fn exposed_bind_uses_the_allowlist_and_mcp_stays_loopback() {
        use tower_layer::Layer;
        use tower_service::Service;
        let status = |expose: bool, host: &'static str| async move {
            let router = axum::Router::new().fallback(|| async { "ok" });
            let mut svc = axum::middleware::from_fn_with_state(expose, host_guard).layer(router);
            let req = Request::builder()
                .uri("/")
                .header(header::HOST, host)
                .body(axum::body::Body::empty())
                .unwrap();
            svc.call(req).await.unwrap().status()
        };
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();

        // `--host 127.0.0.1` (or a name resolving to loopback) stays loopback-only.
        let loopback = crate::listen::is_exposed(ip("127.0.0.1"));
        assert_eq!(status(loopback, "localhost:3000").await, StatusCode::OK);
        assert_eq!(
            status(loopback, "192.168.1.10:3000").await,
            StatusCode::FORBIDDEN
        );

        // `--host` (0.0.0.0): LAN addresses and local names pass, a public name is refused.
        let exposed = crate::listen::is_exposed(ip("0.0.0.0"));
        assert!(exposed);
        for ok in ["192.168.1.10:3000", "my-mac.local:3000", "localhost:3000"] {
            assert_eq!(status(exposed, ok).await, StatusCode::OK, "{ok}");
        }
        assert_eq!(
            status(exposed, "attacker.test:3000").await,
            StatusCode::FORBIDDEN
        );

        // MCP / devtools: an allowlisted Host from a LAN peer is still refused (403 in `mcp.rs`).
        let lan = hdrs(&[("host", "192.168.1.10:3000")]);
        assert!(dev_host_allowed(&lan, exposed));
        assert!(!crate::mcp::request_allowed(ip("192.168.1.20"), &lan));
        let local = hdrs(&[("host", "127.0.0.1:3000")]);
        assert!(crate::mcp::request_allowed(ip("127.0.0.1"), &local));
    }

    #[test]
    fn denied_fs_paths_cover_credential_stores() {
        for p in [
            "/home/u/.ssh/id_ed25519",
            "/home/u/.aws/credentials",
            "/proj/.npmrc",
            "/proj/.dev.vars",
            "/proj/.dev.vars.staging",
            "/proj/certs/site.p12",
            "/home/u/id_rsa",
        ] {
            assert!(is_denied_fs_path(Path::new(p)), "{p}");
        }
        assert!(!is_denied_fs_path(Path::new("/proj/src/id_token.ts")));
        assert!(!is_denied_fs_path(Path::new(
            "/proj/node_modules/ssh/index.js"
        )));
    }

    #[test]
    fn workspace_root_stops_below_home_and_root() {
        let tmp = std::env::temp_dir().join(format!("nowaki-ws-{}", std::process::id()));
        let app = tmp.join("home/projects/app");
        std::fs::create_dir_all(&app).unwrap();
        // A dotfiles repository in the home directory is not a workspace.
        std::fs::create_dir_all(tmp.join("home/.git")).unwrap();
        let home = tmp.join("home");
        assert_eq!(workspace_root_below(&app, Some(&home)), None);
        // A real workspace below home still counts.
        std::fs::write(tmp.join("home/projects/pnpm-workspace.yaml"), "").unwrap();
        assert_eq!(
            workspace_root_below(&app, Some(&home)),
            Some(tmp.join("home/projects"))
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// The guard is a layer, so it covers the fallback (app files) and every `/__nowaki/*` route.
    #[tokio::test]
    async fn dev_host_guard_layer_refuses_a_rebound_host() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let app = Router::new()
            .route("/@fs/{*path}", get(|| async { "file" }))
            .fallback(|| async { "secret" })
            .layer(axum::middleware::from_fn_with_state(false, host_guard));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await });

        let get = |path: &'static str, host: String| async move {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        };
        let port = addr.port();
        for path in ["/lib/secret.server.ts", "/@fs/etc/x", "/.npmrc"] {
            let r = get(path, format!("attacker.test:{port}")).await;
            assert!(r.starts_with("HTTP/1.1 403"), "{path}: {r}");
            assert!(!r.contains("secret\r") && !r.ends_with("secret"), "{r}");
            let r = get(path, format!("localhost:{port}")).await;
            assert!(r.starts_with("HTTP/1.1 200"), "{path}: {r}");
        }
        server.abort();
    }
}
