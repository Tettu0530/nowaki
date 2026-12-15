//! `nowaki dev`: the dev server. It serves app modules transformed on request, proxies pages to
//! the dev sidecar, watches the app for HMR, and mounts the dev-only endpoints (Jetstream WS, MCP,
//! devtools, `/@fs/`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, Request, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use notify::{EventKind, RecursiveMode, Watcher};
use nowaki_core::{is_transformable, Mode, NowakiCore, VIRTUAL_DIR};
use serde_json::json;
use tokio::sync::broadcast;

use crate::sidecar;

mod guard;
mod hmr;

use guard::{compute_fs_allow, fs_path_allowed, host_guard, ws_origin_ok};
pub(crate) use guard::{is_denied_fs_path, is_loopback_host};
use hmr::{hmr_ws, start_watcher, HmrGraph};

/// State shared by every dev route: the core, the sidecar connection, the HMR channel and the
/// security settings of the bind.
pub struct DevState {
    pub(crate) core: NowakiCore,
    hmr_tx: broadcast::Sender<String>,
    pub(crate) ssr_version: AtomicU64,
    pub(crate) sidecar_port: u16,
    pub(crate) http: reqwest::Client,
    pub(crate) live_hub: Arc<crate::live::LiveHub>,
    /// Recent build / SSR / live / HMR errors for the MCP `recent_errors` tool.
    pub(crate) errors: Arc<crate::mcp::ErrorLog>,
    pub(crate) port: u16,
    /// The address the dev server listens on (`--host` / `NOWAKI_HOST`), for `dev_config`.
    pub(crate) bind_ip: std::net::IpAddr,
    pub(crate) plugins: bool,
    /// Roots that `/@fs/`, `/__nowaki/ssr-module`, `/__nowaki/css` and `/__nowaki/image` may read
    /// from (canonical paths). Anything else is rejected.
    fs_allow: Vec<PathBuf>,
    /// Whether the bind is reachable from other machines (`--host`, `--host <addr>` or a
    /// non-loopback `NOWAKI_HOST`). Used for the Host and WS Origin checks.
    pub(crate) expose: bool,
    /// nowaki.config routing from `.nowaki/routing.json`, read at startup. A change needs a
    /// restart, which `apply_changes` reports.
    front: Option<Arc<crate::front::Front>>,
    /// Set when nowaki.config has `openapi`. Absent: `/__nowaki/openapi.json` is 404.
    /// Production never serves the document.
    openapi: Option<crate::openapi::Spec>,
    /// What `apply_changes` needs between batches: import edges and CSS Module class maps.
    hmr_graph: std::sync::Mutex<HmrGraph>,
}

impl DevState {
    /// Remembers the class map of a CSS Module the browser got, so a later edit can tell a rule
    /// change (`css`) from a class name change (the importers re-import).
    fn record_css_map(&self, abs: &Path, map: &[(String, String)]) {
        let mut graph = self.hmr_graph.lock().unwrap_or_else(|e| e.into_inner());
        graph
            .css_maps
            .insert(abs.to_path_buf(), nowaki_core::css::mapping_object(map));
    }
}

/// Runs `nowaki dev` for the app at `root` (canonical) until a shutdown signal. `open` opens the
/// browser once the server listens.
pub async fn run(root: PathBuf, bind: crate::listen::Bind, open: bool) -> Result<()> {
    let started = Instant::now();
    // Bound first: a taken port fails before any child process starts. What the bind exposes is
    // read from the socket, so a name that resolves to loopback keeps the loopback-only checks.
    let listener = crate::listen::bind(&bind).await?;
    let local = listener.local_addr()?;
    let port = local.port();
    let expose = crate::listen::is_exposed(local.ip());
    // The renderer (server/sidecar.mjs) calls back on 127.0.0.1:<port>, and the MCP endpoint is
    // loopback-only: a bind that doesn't cover 127.0.0.1 (`--host 10.0.0.5`, `--host ::1`) also
    // listens there.
    let loopback = if crate::listen::covers_loopback_v4(local.ip()) {
        None
    } else {
        let lo = crate::listen::Bind {
            host: crate::listen::DEFAULT_HOST.to_string(),
            port,
        };
        match crate::listen::bind(&lo).await {
            Ok(l) => Some(l),
            // `::` on a dual-stack system already answers on 127.0.0.1.
            Err(_) if local.ip().is_unspecified() => None,
            Err(e) => {
                return Err(e.context(format!(
                    "the dev renderer also needs 127.0.0.1:{port} next to {}:{port}",
                    bind.host
                )))
            }
        }
    };

    // The plugin host imports nowaki.config (plugins, and the build-time config site-config.mjs
    // normalizes) while typegen runs and the sidecar starts. It is waited for before serving,
    // because routing (.nowaki/routing.json) must be in place for the first request.
    let plugin_host = crate::plugins::spawn(&root, true)?;
    // env.ts is checked in Node while the sidecar and plugin host start.
    let env_check = crate::env_schema::start(&root)?;
    crate::typegen::write(&root).ok();

    let live_hub = crate::live::LiveHub::new();
    let errors = crate::mcp::ErrorLog::new(&root);
    let sidecar = sidecar::spawn(&root, port, live_hub.clone(), errors.clone()).await?;

    let (plugin_host, config) = plugin_host.finish()?;
    let mut core = NowakiCore::new(root.clone());
    // Fast Refresh for island modules (browser transforms of app files only).
    core.set_dev_refresh(true);
    if let Some(ph) = &plugin_host {
        core.set_plugins(ph.bridge.clone());
    }
    // env.ts: validated at startup (a change to it or to .env needs a restart); its public values
    // are what the browser modules inline.
    crate::env_schema::finish(env_check, &mut core)?;

    // An invalid config is reported (site-config.mjs printed why) and dev runs without it.
    let config = config.unwrap_or_else(|e| {
        eprintln!("[nowaki] {e:#}");
        serde_json::Value::Object(Default::default())
    });
    if let Err(e) = crate::site::write_dev(&root, &config) {
        eprintln!("[nowaki] {e:#}");
    }
    let front = crate::front::load(&root.join(".nowaki/routing.json")).unwrap_or_else(|e| {
        eprintln!("[nowaki] {e:#}");
        None
    });
    if let Err(e) = crate::remote_images::configure(&mut core, &root, &config) {
        eprintln!("[nowaki] {e:#}");
    }
    if let Err(e) = crate::site::configure(&mut core, &config) {
        eprintln!("[nowaki] {e:#}");
    }
    let openapi = match crate::openapi::spec_from_config(&config) {
        Ok(spec) => spec,
        Err(e) => {
            eprintln!("[nowaki] {e:#}");
            None
        }
    };
    // Fonts build in the background: startup doesn't wait on a download, and the renderer picks
    // up .nowaki/fonts.json once it exists.
    {
        let root = root.clone();
        std::thread::spawn(move || crate::fonts::build_dev(&root, &config));
    }

    let (hmr_tx, _) = broadcast::channel(64);
    let state = Arc::new(DevState {
        core,
        hmr_tx: hmr_tx.clone(),
        ssr_version: AtomicU64::new(1),
        sidecar_port: sidecar.port,
        // Redirects from the sidecar go to the browser as they are, not followed here.
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build reqwest client"),
        live_hub,
        errors,
        port,
        bind_ip: local.ip(),
        plugins: plugin_host.is_some(),
        fs_allow: compute_fs_allow(&root),
        expose,
        front: front.clone(),
        openapi,
        hmr_graph: Default::default(),
    });

    dev_content(&state);
    let _watcher = start_watcher(&root, state.clone())?;

    let base = front.clone().filter(|f| f.has_base());
    let mut app = Router::new()
        .route("/__nowaki/openapi.json", get(openapi_json))
        .route("/__nowaki/hmr", get(hmr_ws))
        .route("/__nowaki/live", get(live_ws))
        .route("/__nowaki/server-functions", get(server_functions))
        .route("/__nowaki/ssr-module", get(ssr_module))
        .route("/__nowaki/route-css", get(route_css))
        .route("/__nowaki/css", get(dev_css))
        .route("/__nowaki/image", get(dev_image))
        .route("/__nowaki/fonts/{file}", get(dev_font))
        .route("/@fs/{*path}", get(serve_fs))
        .route(crate::mcp::PATH, axum::routing::any(crate::mcp::handle))
        .route(crate::mcp::DEVTOOLS_PATH, get(crate::mcp::devtools))
        .fallback(serve_or_proxy)
        .with_state(state);
    if let Some(front) = front.filter(|f| f.has_response_layer()) {
        app = app.layer(axum::middleware::from_fn_with_state(
            front,
            crate::front::headers_layer,
        ));
    }
    let app = app
        .layer(axum::middleware::from_fn_with_state(expose, host_guard))
        .layer(axum::middleware::from_fn(crate::csp::layer))
        .layer(axum::middleware::map_response(crate::security_headers::add));

    let mut features: Vec<&str> = Vec::new();
    if plugin_host.is_some() {
        features.push("plugins");
    }
    crate::ui::server_banner(
        "Nowaki",
        env!("CARGO_PKG_VERSION"),
        port,
        started.elapsed().as_millis(),
        &features,
        local.ip(),
        Some(&crate::mcp::url(port)),
    );

    if open {
        crate::ui::open_browser(&crate::ui::browser_url(local.ip(), port));
    }

    // Shutdown does not wait for open HMR / live sockets: it stops serving and drops the children.
    let also_loopback = {
        let (app, base) = (app.clone(), base.clone());
        async move {
            match loopback {
                Some(l) => serve(l, app, base).await,
                None => std::future::pending().await,
            }
        }
    };
    tokio::select! {
        r = serve(listener, app, base) => r?,
        r = also_loopback => r?,
        _ = crate::shutdown::signal() => {}
    }
    drop(plugin_host);
    drop(sidecar);
    Ok(())
}

/// Serves `app` with the peer address (the MCP endpoint checks it), behind the basePath layer when
/// there is a basePath: the client reaches `/__nowaki/*` under the base, dev module URLs stay at
/// the root.
async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    base: Option<Arc<crate::front::Front>>,
) -> std::io::Result<()> {
    use axum::ServiceExt;
    use tower_layer::Layer;
    type Peer = std::net::SocketAddr;
    match base {
        None => axum::serve(listener, app.into_make_service_with_connect_info::<Peer>()).await,
        Some(front) => {
            let app =
                axum::middleware::from_fn_with_state(front, crate::front::base_layer).layer(app);
            let app = ServiceExt::<Request>::into_make_service_with_connect_info::<Peer>(app);
            axum::serve(listener, app).await
        }
    }
}

/// Content collections in dev: re-read content/ into .nowaki/content/index.json, which the
/// sidecar loads for the next SSR version. A bad file is reported (overlay, MCP) and the last
/// good output is kept.
fn dev_content(state: &DevState) {
    let root = &state.core.root;
    if !crate::content::enabled(root) {
        return;
    }
    crate::typegen::write(root).ok();
    // i18n locales from the routing config `run` wrote before the first call.
    let routing = std::fs::read_to_string(root.join(".nowaki/routing.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    if let Err(e) = crate::content::write(
        root,
        &root.join(".nowaki/content"),
        &crate::content::Images::Dev,
        &crate::content::locales(routing.as_ref()),
    ) {
        let msg = format!("{e:#}");
        eprintln!("[nowaki] content: {msg}");
        state.errors.record("build", &msg, None, None, None);
    }
}

/// The Jetstream WebSocket for live islands; the session itself runs in `crate::live`.
async fn live_ws(
    ws: WebSocketUpgrade,
    headers: axum::http::HeaderMap,
    State(state): State<Arc<DevState>>,
) -> Response {
    // Cross-site WebSocket hijacking (CSWSH) guard: reject cross-origin upgrades.
    if !ws_origin_ok(&headers, state.expose, state.port) {
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    let http = state.http.clone();
    let port = state.sidecar_port;
    // The current SSR version at each render: after a hot update, the open socket renders the
    // edited island with the state it holds.
    let versions = state.clone();
    let version: crate::live::Version =
        Arc::new(move || versions.ssr_version.load(Ordering::SeqCst).to_string());
    let hub = state.live_hub.clone();
    let request = crate::live::context_headers(&headers);
    ws.on_upgrade(move |socket| {
        crate::live::handle_versioned(socket, hub, http, port, version, request)
    })
}

/// The server function allowlist (id → `{ module, export }`). Dev has no `functions.json`, so
/// the sidecar looks RPC ids up here to dispatch them.
async fn server_functions(State(state): State<Arc<DevState>>) -> Response {
    let core_state = state.clone();
    let body = tokio::task::spawn_blocking(move || {
        let found = nowaki_core::server_fn::discover(
            &core_state.core,
            &["routes", "islands", "components", "lib", "actions"],
        );
        let mut entries = serde_json::Map::new();
        for f in found {
            entries.insert(f.id, json!({ "module": f.source_rel, "export": f.export }));
        }
        json!({ "entries": entries }).to_string()
    })
    .await;
    match body {
        Ok(json) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            json,
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Query of `/__nowaki/ssr-module`, sent by the dev loader hooks (`server/loader-hooks.mjs`).
#[derive(serde::Deserialize)]
pub struct SsrModuleQuery {
    path: String,
    #[allow(dead_code)] // The SSR version, a cache buster for Node's module cache.
    v: Option<String>,
}

/// The SSR transform for the Node loader hooks. `path` is user input: it is canonicalized, and
/// only transformable, non-sensitive files under an allowed root pass (no `?path=/etc/passwd`).
async fn ssr_module(
    State(state): State<Arc<DevState>>,
    Query(q): Query<SsrModuleQuery>,
) -> Response {
    let Ok(canon) = dunce::canonicalize(&q.path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    if !fs_path_allowed(&canon, &state.fs_allow) || !is_transformable(&canon) {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    transform_response(state, canon, Mode::Ssr).await
}

#[derive(serde::Deserialize)]
struct RouteCssQuery {
    file: String,
}

/// A self-hosted font file built by `fonts::build_dev` (`.nowaki/fonts/<name>`; names only).
async fn dev_font(
    State(state): State<Arc<DevState>>,
    axum::extract::Path(file): axum::extract::Path<String>,
) -> Response {
    let ok = !file.is_empty()
        && !file.starts_with('.')
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !ok {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match tokio::fs::read(state.core.root.join(".nowaki/fonts").join(&file)).await {
        Ok(bytes) => (
            [
                (
                    header::CONTENT_TYPE,
                    nowaki_core::public::content_type(&file),
                ),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ImageVariantQuery {
    /// The image's dev URL (`/photo.png`, or `/@fs/...` outside the root).
    f: String,
    w: u32,
    /// `avif` or `orig` (the source format, resized).
    fmt: String,
    q: Option<u8>,
}

/// One `?image` variant in dev, encoded on first request (cached on disk by nowaki-core). The file
/// must be one the dev server would serve anyway: under the root, or an allowed /@fs/ root.
async fn dev_image(
    State(state): State<Arc<DevState>>,
    Query(q): Query<ImageVariantQuery>,
) -> Response {
    let requested = match q.f.strip_prefix("/@fs/") {
        Some(rest) => nowaki_core::resolve::fs_url_to_path(rest),
        None => state.core.root.join(q.f.trim_start_matches('/')),
    };
    let Ok(canon) = dunce::canonicalize(&requested) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let allowed = (canon.starts_with(&state.core.root) && !is_denied_fs_path(&canon))
        || fs_path_allowed(&canon, &state.fs_allow);
    if !allowed || !nowaki_core::is_asset(&canon) {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    let root = state.core.root.clone();
    let avif = q.fmt == "avif";
    let out = tokio::task::spawn_blocking(move || {
        nowaki_core::image::dev_variant(&root, &canon, q.w, avif, q.q)
    })
    .await;
    match out {
        Ok(Ok((bytes, mime))) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The stylesheets a route (and its layouts) imports, as `/__nowaki/css` URLs, for the dev
/// sidecar to link in the page head. Only route files under `routes/` are accepted.
async fn route_css(State(state): State<Arc<DevState>>, Query(q): Query<RouteCssQuery>) -> Response {
    let routes_dir = state.core.root.join("routes");
    let Ok(canon) = dunce::canonicalize(&q.file) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let Some(rel) = canon
        .strip_prefix(&routes_dir)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
    else {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    };
    let core_state = state.clone();
    let hrefs = tokio::task::spawn_blocking(move || {
        let mut entries = nowaki_core::budget::layouts_for(&routes_dir, &rel);
        entries.push(canon);
        nowaki_core::route_css::css_of(&core_state.core, &entries)
            .into_iter()
            .map(|css| {
                let shown = css
                    .strip_prefix(&core_state.core.root)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| css.to_string_lossy().into_owned());
                format!("/__nowaki/css?f={}", query_encode(&shown))
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        serde_json::to_string(&hrefs).unwrap_or_else(|_| "[]".into()),
    )
        .into_response()
}

/// Percent-encodes a query value (unreserved characters and `/` stay as they are).
pub(crate) fn query_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(serde::Deserialize)]
struct DevCssQuery {
    f: String,
}

/// One stylesheet in dev (CSS Modules scoped like their JS). `f` is user input: it must resolve
/// to a `.css` file under an allowed root.
async fn dev_css(State(state): State<Arc<DevState>>, Query(q): Query<DevCssQuery>) -> Response {
    let requested = state.core.root.join(&q.f);
    let Ok(canon) = dunce::canonicalize(&requested) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    if !fs_path_allowed(&canon, &state.fs_allow) || !nowaki_core::css::is_css(&canon) {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    let Ok(css) = state.core.read_css(&canon) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let sheet = if nowaki_core::css::is_css_module(&canon) {
        let id = nowaki_core::css::css_scope_id(&state.core.root, &canon);
        let (scoped, map) = nowaki_core::css::scope_css(&id, &css);
        state.record_css_map(&canon, &map);
        scoped
    } else {
        css
    };
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        sheet,
    )
        .into_response()
}

/// `/@fs/<absolute path>`: files outside the app root (the pnpm store, a workspace package).
/// `rest` is user input: it is canonicalized and must be a non-sensitive file under an allowed
/// root, so a path traversal goes nowhere.
async fn serve_fs(
    State(state): State<Arc<DevState>>,
    axum::extract::Path(rest): axum::extract::Path<String>,
) -> Response {
    let requested = nowaki_core::resolve::fs_url_to_path(&rest);
    let Ok(canon) = dunce::canonicalize(&requested) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    if !fs_path_allowed(&canon, &state.fs_allow) {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    serve_file(state, canon).await
}

/// `GET /__nowaki/openapi.json`. 404 unless nowaki.config has `openapi`. The body is rebuilt
/// from the current route files, so an edit shows up on the next fetch. A route that does not
/// parse is a 500 naming the file; production never mounts this route.
async fn openapi_json(State(state): State<Arc<DevState>>) -> Response {
    let Some(spec) = &state.openapi else {
        return (
            StatusCode::NOT_FOUND,
            "openapi is off (set openapi: { title, version } in nowaki.config)",
        )
            .into_response();
    };
    match crate::openapi::render(&state.core, spec) {
        Ok(doc) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            doc.json,
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}

/// The fallback: config routing, then `public/` files, virtual modules and app files, else the
/// sidecar renders the request.
async fn serve_or_proxy(State(state): State<Arc<DevState>>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    if crate::forward::is_internal_path(&path) {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let read = matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    );
    // nowaki.config routing. Dev module URLs (the app's own files, the runtime, virtual modules)
    // are served ahead of it, at the root, where the pages reference them.
    let route_path = match &state.front {
        Some(front) if !dev_module_url(&state.core.root, &path, read) => {
            match front.apply(req.method(), req.uri()) {
                crate::front::Step::Respond(resp) => return resp,
                crate::front::Step::Continue(route_path) => route_path,
            }
        }
        _ => None,
    };
    let lookup = route_path.as_deref().unwrap_or(&path);
    // public/ files are sent as they are (no CSS shim, no TS transform), ahead of routes.
    if read {
        if let Some(resp) = serve_public(&state, lookup).await {
            return resp;
        }
    }
    // Virtual ids never contain `..`, so a path with one is refused (no traversal through
    // `root.join` when the virtual directory exists).
    if path.starts_with(&format!("/{VIRTUAL_DIR}/")) {
        if path.split('/').any(|seg| seg == "..") {
            return (StatusCode::NOT_FOUND, "not found").into_response();
        }
        let abs = state.core.root.join(path.trim_start_matches('/'));
        return transform_response(state, abs, Mode::Browser).await;
    }
    if read && path != "/" {
        if let Some(candidate) = app_file(&state.core.root, &path) {
            return serve_file(state, candidate).await;
        }
    }
    proxy_to_sidecar(state, req, route_path).await
}

/// URLs `nowaki dev` serves itself, which config rules never apply to: framework endpoints, the
/// runtime and dependencies, virtual modules, islands, and (on GET / HEAD) any other file of the
/// app.
fn dev_module_url(root: &Path, path: &str, read: bool) -> bool {
    path.starts_with("/__nowaki/")
        || path.starts_with("/node_modules/")
        || path.starts_with("/islands/")
        || path
            .strip_prefix('/')
            .and_then(|p| p.strip_prefix(VIRTUAL_DIR))
            .is_some_and(|p| p.starts_with('/'))
        || (read && path != "/" && app_file(root, path).is_some())
}

/// The app file a request path names, decoded (the renderer writes island and script URLs
/// unencoded, so the browser asks for `/islands/Cnt%20%C3%84.tsx`). None for a malformed escape,
/// a `.` / `..` / empty segment, a backslash or NUL, a missing file, a real path that leaves the
/// root (via a symlink), a sensitive file, or a file under `public/` (served at its own URL, `/x`
/// for `public/x`, not at `/public/x` as in production). `root` is canonical (main.rs).
fn app_file(root: &Path, url_path: &str) -> Option<PathBuf> {
    let decoded = nowaki_core::public::percent_decode(url_path)?;
    if decoded == "/public" || decoded.starts_with("/public/") {
        return None;
    }
    let mut candidate = root.to_path_buf();
    for seg in decoded.strip_prefix('/')?.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(['\\', '\0']) {
            return None;
        }
        candidate.push(seg);
    }
    if !candidate.is_file() {
        return None;
    }
    let canon = dunce::canonicalize(&candidate).ok()?;
    if is_denied_fs_path(&canon) {
        return None;
    }
    (canon.starts_with(root) || in_runtime_package(root, &decoded, &canon)).then_some(candidate)
}

/// The page loads the client runtime from `/node_modules/@nowaki-dev/runtime/client/*`. In a pnpm
/// workspace or after `npm link` that package is a symlink whose real path is outside the root, so
/// it is allowed by name: only files inside the package's own real directory, nothing it links to.
fn in_runtime_package(root: &Path, decoded: &str, canon: &Path) -> bool {
    const RUNTIME: &str = "/node_modules/@nowaki-dev/runtime/";
    if !decoded.starts_with(RUNTIME) {
        return false;
    }
    let Ok(pkg) = dunce::canonicalize(root.join("node_modules/@nowaki-dev/runtime")) else {
        return false;
    };
    canon
        .strip_prefix(&pkg)
        .is_ok_and(|rest| !rest.components().any(|c| c.as_os_str() == "node_modules"))
}

/// `public/<path>` for `/<path>`, read on each request so added or edited files show up at once.
/// The real path must stay inside `public/` (a symlink pointing out of it is refused).
async fn serve_public(state: &DevState, url_path: &str) -> Option<Response> {
    let base = nowaki_core::public::dir(&state.core.root);
    let candidate = nowaki_core::public::resolve(&base, url_path)?;
    if !candidate.is_file() {
        return None;
    }
    let canon_base = dunce::canonicalize(&base).ok()?;
    let canon = dunce::canonicalize(&candidate).ok()?;
    if !canon.starts_with(&canon_base) || is_denied_fs_path(&canon) {
        return None;
    }
    let bytes = tokio::fs::read(&canon).await.ok()?;
    Some(
        (
            [
                (
                    header::CONTENT_TYPE,
                    nowaki_core::public::content_type(url_path),
                ),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
    )
}

async fn serve_file(state: Arc<DevState>, abs: PathBuf) -> Response {
    // Serve .css as a JS shim that injects a <style> (applied as an import side effect).
    // *.module.css scopes class names and default-exports the name map.
    if nowaki_core::css::is_css(&abs) {
        return match state.core.read_css(&abs) {
            Ok(css) => {
                let id = nowaki_core::css::css_scope_id(&state.core.root, &abs);
                let shim = if nowaki_core::css::is_css_module(&abs) {
                    let (scoped, map) = nowaki_core::css::scope_css(&id, &css);
                    state.record_css_map(&abs, &map);
                    nowaki_core::css::css_module_client_js(&id, &scoped, &map)
                } else {
                    nowaki_core::css::css_shim(&id, &css)
                };
                (
                    [
                        (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
                        (header::CACHE_CONTROL, "no-cache"),
                    ],
                    shim,
                )
                    .into_response()
            }
            Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
        };
    }
    if is_transformable(&abs) {
        return transform_response(state, abs, Mode::Browser).await;
    }
    match tokio::fs::read(&abs).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, mime_for(&abs))], bytes).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn transform_response(state: Arc<DevState>, abs: PathBuf, mode: Mode) -> Response {
    // oxc transforms are CPU-bound, so they run on the blocking pool.
    let core_state = state.clone();
    let file = abs.clone();
    let result = tokio::task::spawn_blocking(move || core_state.core.load_module(&abs, mode)).await;
    match result {
        Ok(Ok(code)) => (
            [
                (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            code,
        )
            .into_response(),
        Ok(Err(err)) => {
            let msg = format!("{err:#}");
            eprintln!("[nowaki] transform error: {msg}");
            state.errors.record("build", &msg, Some(&file), None, None);
            // Diagnostics may contain the full source: they go only to the same-origin HMR
            // overlay, never into the HTTP body.
            let _ = state
                .hmr_tx
                .send(json!({ "type": "error", "message": msg }).to_string());
            (StatusCode::INTERNAL_SERVER_ERROR, "transform error").into_response()
        }
        Err(join_err) => (StatusCode::INTERNAL_SERVER_ERROR, join_err.to_string()).into_response(),
    }
}

async fn proxy_to_sidecar(
    state: Arc<DevState>,
    req: Request,
    route_path: Option<String>,
) -> Response {
    let started = Instant::now();
    let path_q = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    let url = format!("http://127.0.0.1:{}{}", state.sidecar_port, path_q);
    let method = req.method().clone();
    let method_str = method.to_string();
    let log_path = req.uri().path().to_string();
    let headers = req.headers().clone();

    if let Some(rejected) = crate::form_body::reject_before_read(&headers) {
        return rejected.into_response();
    }

    let proxy_limit = crate::form_body::proxy_body_limit();
    let body = match axum::body::to_bytes(req.into_body(), proxy_limit).await {
        Ok(b) => b,
        Err(err) => {
            let (status, body) = crate::form_body::proxy_body_to_bytes_error(&err);
            return (status, body).into_response();
        }
    };

    let mut builder = state
        .http
        .request(method, &url)
        .header(
            "x-nowaki-ssr-version",
            state.ssr_version.load(Ordering::SeqCst).to_string(),
        )
        .body(body.to_vec());
    builder = crate::forward::apply(builder, &headers, crate::forward::trust_proxy());
    // After forward::apply, which drops a client's own value of this header.
    if let Some(r) = &route_path {
        builder = builder.header(crate::front::ROUTE_PATH_HEADER, r);
    }

    match builder.send().await {
        Ok(resp) => {
            let status = resp.status();
            crate::ui::request_log(
                &method_str,
                &log_path,
                status.as_u16(),
                started.elapsed().as_millis(),
            );
            let mut response = Response::builder().status(status.as_u16());
            for (name, value) in resp.headers().iter() {
                if name != header::TRANSFER_ENCODING && name != header::CONTENT_LENGTH {
                    response = response.header(name, value);
                }
            }
            // Streamed through as the sidecar writes it (streaming SSR, SSE, large API bodies).
            response
                .body(Body::from_stream(resp.bytes_stream()))
                .unwrap_or_else(|e| {
                    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
                })
        }
        Err(err) => {
            crate::ui::request_log(&method_str, &log_path, 502, started.elapsed().as_millis());
            (
                StatusCode::BAD_GATEWAY,
                format!("failed to connect to SSR sidecar: {err}"),
            )
                .into_response()
        }
    }
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("map") => "application/json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_file_decodes_the_request_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("islands")).unwrap();
        std::fs::write(root.join("islands/Cnt Ä.tsx"), "x").unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        std::fs::create_dir_all(root.join("public")).unwrap();
        std::fs::write(root.join("public/robots.txt"), "User-agent: *").unwrap();
        assert_eq!(
            app_file(&root, "/islands/Cnt%20%C3%84.tsx"),
            Some(root.join("islands").join("Cnt Ä.tsx"))
        );
        for bad in [
            "/islands/Cnt%20%C3%8",
            "/islands/Cnt%zz.tsx",
            "/islands/%2e%2e/islands/Cnt%20%C3%84.tsx",
            "/islands/..%2fislands/Cnt%20%C3%84.tsx",
            "/islands%5cCnt%20%C3%84.tsx",
            "/%2eenv",
            "/.env",
            "/islands/missing.tsx",
            "/public/robots.txt",
            "/%70ublic/robots.txt",
        ] {
            assert_eq!(app_file(&root, bad), None, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn app_file_serves_a_symlinked_runtime_package_only() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        let root = base.join("app");
        let pkg = base.join("packages/nowaki-runtime");
        std::fs::create_dir_all(root.join("node_modules/@nowaki-dev")).unwrap();
        std::fs::create_dir_all(pkg.join("client")).unwrap();
        std::fs::create_dir_all(pkg.join("node_modules/dep")).unwrap();
        std::fs::write(pkg.join("client/islands.js"), "x").unwrap();
        std::fs::write(pkg.join("node_modules/dep/index.js"), "x").unwrap();
        std::fs::write(pkg.join(".env"), "SECRET=1").unwrap();
        std::fs::write(base.join("secret.txt"), "s").unwrap();
        symlink(base.join("secret.txt"), pkg.join("client/leak.js")).unwrap();
        symlink(&pkg, root.join("node_modules/@nowaki-dev/runtime")).unwrap();
        symlink(&base, root.join("node_modules/other")).unwrap();
        assert!(app_file(&root, "/node_modules/@nowaki-dev/runtime/client/islands.js").is_some());
        for bad in [
            "/node_modules/@nowaki-dev/runtime/client/leak.js",
            "/node_modules/@nowaki-dev/runtime/node_modules/dep/index.js",
            "/node_modules/@nowaki-dev/runtime/.env",
            "/node_modules/other/secret.txt",
            "/node_modules/@nowaki-dev/runtime/../../secret.txt",
        ] {
            assert_eq!(app_file(&root, bad), None, "{bad}");
        }
    }
}
