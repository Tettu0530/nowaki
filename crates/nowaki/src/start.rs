//! `nowaki start`: the production server.
//!
//! Rust (axum) is the front: routing config, static files, the ISR cache, `/__nowaki/health`,
//! the Jetstream WebSocket and HTML assembly. The Node prod-sidecar (`server/prod-sidecar.mjs`)
//! only renders (pages come back as body + meta JSON). The deploy adapters don't use this module.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use axum::body::Body;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

mod files;
mod isr;

use files::{load_assets, load_public, serve_public, serve_static, Asset, PublicFile};
use isr::{
    csp_marker_of, isr_eligible, isr_key, isr_lookup, isr_path, isr_secs_of, isr_warm_enabled,
    maybe_store, purge_from, purge_line, route_of, warm_isr, IsrCache,
};

/// `dist/client/manifest.json`: the runtime chunks, island entries and their preloads.
#[derive(serde::Deserialize, Default)]
struct Manifest {
    runtime: Option<String>,
    #[serde(default, rename = "routerRuntime")]
    router_runtime: Option<String>,
    #[serde(default, rename = "liveRuntime")]
    live_runtime: Option<String>,
    #[serde(default)]
    islands: HashMap<String, String>,
    #[serde(default)]
    preload: HashMap<String, Vec<String>>,
    /// Where the files above are served: `/_nowaki/`, or `<basePath>/_nowaki/`.
    #[serde(skip)]
    asset_base: String,
}

/// A page render from the sidecar (`x-nowaki-page`), assembled into HTML by [`assemble`].
#[derive(serde::Deserialize)]
struct PageMeta {
    body: String,
    title: String,
    head: String,
    lang: String,
    /// ` name="value"…` for `<html>` / `<body>`, escaped by the runtime (document.mjs
    /// `pageMeta`).
    #[serde(default, rename = "htmlAttrs")]
    html_attrs: String,
    #[serde(default, rename = "bodyAttrs")]
    body_attrs: String,
    /// A slot on the page intercepts URLs (handler.mjs): it gets the islands runtime, and so the
    /// client router, even without islands.
    #[serde(default)]
    router: bool,
}

struct ProdState {
    client_dir: PathBuf,
    /// `/_nowaki/*` files held in memory with their `.br` / `.gz` siblings (see `load_assets`).
    assets: HashMap<String, Asset>,
    /// `dist/public/*` by URL path (see `load_public`).
    public: HashMap<String, PublicFile>,
    sidecar_port: u16,
    http: reqwest::Client,
    manifest: Manifest,
    live_hub: Arc<crate::live::LiveHub>,
    /// Shared with the sidecar's stdout reader (`NOWAKI_PURGE` lines).
    isr: Arc<IsrCache>,
    /// nowaki.config routing; `None` (no routing.json) costs nothing per request.
    front: Option<Arc<crate::front::Front>>,
    /// The last sidecar ping of `GET /__nowaki/health` and its result.
    health: Mutex<Option<(Instant, bool)>>,
}
/// The internal response headers of the sidecar hop: Rust consumes them, so they never reach the
/// browser, on either branch of `proxy`.
const PURGE_HEADER: &str = "x-nowaki-purge";
const TAGS_HEADER: &str = "x-nowaki-tags";
const ROUTE_HEADER: &str = "x-nowaki-route";
const INTERNAL_RESPONSE_HEADERS: [&str; 3] = [PURGE_HEADER, TAGS_HEADER, ROUTE_HEADER];

/// Page responses drop every `x-nowaki-*` header; passthrough ones keep those the browser runtime
/// reads (`x-nowaki-slot`) and drop these.
fn is_internal_response_header(name: &str) -> bool {
    name.starts_with("x-nowaki-") && INTERNAL_RESPONSE_HEADERS.contains(&name)
}

/// Runs `nowaki start` for the built app in `root` until a shutdown signal.
pub async fn run(root: PathBuf, bind: crate::listen::Bind) -> Result<()> {
    let started = std::time::Instant::now();
    let client_dir = root.join("dist/client");
    if !client_dir.join("manifest.json").exists() {
        anyhow::bail!(
            "Not built yet. Run `nowaki build {}` first.",
            root.display()
        );
    }
    let entry = root.join("node_modules/@nowaki-dev/runtime/server/prod-sidecar.mjs");
    if !entry.exists() {
        anyhow::bail!(
            "Dependencies are not installed ({} not found).\n  → Run `npm install` in the app directory.",
            entry.display()
        );
    }
    // Bound before the sidecar starts, so a taken port fails right away.
    let listener = crate::listen::bind(&bind).await?;
    let local = listener.local_addr()?;

    // Read the observability settings now (the OTLP exporter task starts on this runtime).
    let obs = crate::obs::get();
    let live_hub = crate::live::LiveHub::new();
    let mut child = Command::new("node")
        .arg("--enable-source-maps")
        .arg(&entry)
        .current_dir(&root)
        .env("NOWAKI_PUBLISH_TOKEN", crate::live::publish_token())
        // The pipe stays in `child`; when this process ends (even by SIGKILL) it closes and the
        // sidecar exits (server/exit-with-parent.mjs) instead of lingering.
        .env("NOWAKI_EXIT_WITH_PARENT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .context("failed to start prod-sidecar (node)")?;
    let stdout = child.stdout.take().expect("piped stdout");
    let mut lines = BufReader::new(stdout).lines();
    let mut sidecar_port = None;
    while let Some(line) = lines.next_line().await? {
        if let Some(rest) = line.strip_prefix("NOWAKI_START_READY ") {
            sidecar_port = Some(rest.trim().parse::<u16>().context("invalid sidecar port")?);
            break;
        }
        // Nothing is cached yet; a purge from startup code only needs to stay out of the log.
        if purge_line(&line).is_some() {
            continue;
        }
        crate::obs::sidecar_line(&line);
    }
    let sidecar_port =
        sidecar_port.ok_or_else(|| anyhow!("prod-sidecar exited without reporting READY"))?;
    let hub_for_lines = live_hub.clone();
    let isr = Arc::new(IsrCache::new());
    let isr_for_lines = isr.clone();
    tokio::spawn(async move {
        while let Ok(Some(l)) = lines.next_line().await {
            if crate::live::handle_sidecar_line(&hub_for_lines, &l) {
                continue;
            }
            match purge_line(&l) {
                Some(purge) => {
                    isr_for_lines.purge(purge);
                }
                None => crate::obs::sidecar_line(&l),
            }
        }
    });

    let front = crate::front::load(&root.join("dist/server/routing.json"))?;
    let manifest_text = std::fs::read_to_string(client_dir.join("manifest.json"))?;
    let mut manifest: Manifest = serde_json::from_str(&manifest_text).unwrap_or_default();
    manifest.asset_base = match &front {
        Some(f) => format!("{}/_nowaki/", f.base_path()),
        None => "/_nowaki/".to_string(),
    };

    let assets = load_assets(&client_dir);
    let public = load_public(&client_dir.with_file_name("public"));
    let state = Arc::new(ProdState {
        assets,
        public,
        client_dir,
        sidecar_port,
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        manifest,
        live_hub,
        isr,
        front: front.clone(),
        health: Mutex::new(None),
    });

    let warm_state = state.clone();
    let base = front.clone().filter(|f| f.has_base());
    let mut app = Router::new()
        .route("/__nowaki/live", get(live_ws))
        .route(HEALTH_PATH, get(health))
        .fallback(any(handle))
        .with_state(state);
    // Inside the security-headers layer, so a rule's header wins over a default one.
    if let Some(front) = front.filter(|f| f.has_response_layer()) {
        app = app.layer(axum::middleware::from_fn_with_state(
            front,
            crate::front::headers_layer,
        ));
    }
    let app = app
        .layer(axum::middleware::from_fn(crate::csp::layer))
        .layer(axum::middleware::map_response(crate::security_headers::add));
    let actual = local.port();
    // The bound port (also with `--port 0`). prerender, the e2e scripts and the benchmarks wait
    // for this line; keep its format.
    println!("NOWAKI_START_READY {actual}");
    if obs.json {
        crate::obs::log(
            "info",
            "listening",
            &[
                ("host", local.ip().to_string().into()),
                ("port", actual.into()),
                ("ready_ms", (started.elapsed().as_millis() as u64).into()),
            ],
        );
    } else {
        crate::ui::server_banner(
            "Nowaki (production)",
            env!("CARGO_PKG_VERSION"),
            actual,
            started.elapsed().as_millis(),
            &["Rust front", "Node renderer"],
            local.ip(),
            None,
        );
    }
    if isr_warm_enabled() {
        tokio::spawn(warm_isr(warm_state, format!("127.0.0.1:{actual}")));
    }
    // The sidecar lives outside the shared state (request tasks hold that), so it is stopped here
    // on shutdown.
    tokio::select! {
        r = serve(listener, app, base) => r?,
        _ = crate::shutdown::signal() => {}
    }
    // SIGTERM first: the sidecar writes Jetstream rooms to disk before it exits.
    crate::shutdown::stop_child(&mut child, std::time::Duration::from_secs(3)).await;
    crate::obs::flush(Duration::from_secs(2)).await;
    Ok(())
}

/// Serves `app`, behind the basePath layer when there is a basePath (none otherwise: the common
/// case keeps the plain router).
async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    base: Option<Arc<crate::front::Front>>,
) -> std::io::Result<()> {
    use tower_layer::Layer;
    match base {
        None => axum::serve(listener, app).await,
        Some(front) => {
            let app =
                axum::middleware::from_fn_with_state(front, crate::front::base_layer).layer(app);
            axum::serve(
                listener,
                axum::ServiceExt::<Request>::into_make_service(app),
            )
            .await
        }
    }
}

async fn live_ws(
    ws: WebSocketUpgrade,
    headers: axum::http::HeaderMap,
    State(state): State<Arc<ProdState>>,
) -> Response {
    if !prod_ws_origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    let http = state.http.clone();
    let port = state.sidecar_port;
    let hub = state.live_hub.clone();
    let request = crate::live::context_headers(&headers);
    ws.on_upgrade(move |socket| {
        crate::live::handle(socket, hub, http, port, "prod".to_string(), request)
    })
}

/// The CSWSH guard for the Jetstream upgrade: production is assumed public, so a browser's
/// `Origin` must name the request's public host (`forward::public_host`, which honors
/// `NOWAKI_TRUST_PROXY`). A request without `Origin` (not a browser) passes.
fn prod_ws_origin_ok(headers: &axum::http::HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let Some(origin_host) = origin.split("://").nth(1).map(|h| h.trim_end_matches('/')) else {
        return false;
    };
    match crate::forward::public_host(headers, crate::forward::trust_proxy()) {
        Some(host) => origin_host == host,
        None => false,
    }
}

const HEALTH_PATH: &str = "/__nowaki/health";

/// `GET /__nowaki/health`: 200 while the sidecar answers its own health path within a second, 503
/// otherwise. The result is reused for a second, so a flood of probes costs one ping per second.
/// No data in it, never cached.
async fn health(State(state): State<Arc<ProdState>>) -> Response {
    let cached = *state.health.lock().unwrap();
    let ok = match cached {
        Some((at, ok)) if at.elapsed() < Duration::from_secs(1) => ok,
        _ => {
            let url = format!("http://127.0.0.1:{}{HEALTH_PATH}", state.sidecar_port);
            let ok = matches!(
                state.http.get(&url).timeout(Duration::from_secs(1)).send().await,
                Ok(r) if r.status().is_success()
            );
            *state.health.lock().unwrap() = Some((Instant::now(), ok));
            ok
        }
    };
    let (status, body) = if ok {
        (StatusCode::OK, r#"{"status":"ok"}"#)
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"status":"unavailable"}"#,
        )
    };
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn handle(State(state): State<Arc<ProdState>>, req: Request) -> Response {
    let obs = crate::obs::get();
    if !obs.active() {
        return route(state, req).await;
    }
    observed(obs, state, req).await
}

const SERVER_TIMING: &str = "server-timing";

/// The route pattern the sidecar matched (`x-nowaki-route`), from `proxy` to `observed`.
#[derive(Clone)]
struct RouteName(String);

/// The request's SERVER span, from `observed` to `proxy` (the parent of its CLIENT span).
#[derive(Clone)]
struct ServerSpan(crate::obs::Span);

/// Handles a request with Server-Timing, JSON logs or tracing on: a SERVER span around it (an
/// incoming `traceparent` is its parent), `isr` and `total` appended to Server-Timing, and an
/// access log line.
async fn observed(
    obs: &'static crate::obs::Obs,
    state: Arc<ProdState>,
    mut req: Request,
) -> Response {
    use crate::obs::{Attr, Kind};
    let started = Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let span = obs.otel().map(|o| {
        let parent = req
            .headers()
            .get("traceparent")
            .and_then(|v| v.to_str().ok())
            .and_then(crate::obs::parse_traceparent);
        o.root(method.as_str().to_string(), Kind::Server, parent)
    });
    if let Some(s) = &span {
        req.extensions_mut().insert(ServerSpan(s.clone()));
    }
    let mut resp = route(state, req).await;
    let isr = match resp.headers().get("x-nowaki-cache").map(|v| v.as_bytes()) {
        Some(b"HIT") => Some("HIT"),
        Some(b"STALE") => Some("STALE"),
        Some(b"MISS") => Some("MISS"),
        _ => None,
    };
    if obs.timing {
        let value = crate::obs::server_timing(
            resp.headers()
                .get(SERVER_TIMING)
                .and_then(|v| v.to_str().ok()),
            isr,
            started.elapsed(),
        );
        if let Ok(v) = header::HeaderValue::from_str(&value) {
            resp.headers_mut().insert(SERVER_TIMING, v);
        }
    }
    let route = resp.extensions_mut().remove::<RouteName>();
    let status = resp.status().as_u16();
    let span = span.map(|mut s| {
        if let Some(r) = &route {
            s.name = format!("{method} {}", r.0);
        }
        s.attr("http.request.method", Attr::Str(method.to_string()));
        s.attr("url.path", Attr::Str(path.clone()));
        if let Some(r) = route {
            s.attr("http.route", Attr::Str(r.0));
        }
        s.attr("http.response.status_code", Attr::Int(i64::from(status)));
        if let Some(i) = isr {
            s.attr("nowaki.isr", Attr::Str(i.to_string()));
        }
        s.error = status >= 500;
        s
    });
    if obs.json {
        crate::obs::access_log(
            method.as_str(),
            &path,
            status,
            started.elapsed(),
            isr,
            span.as_ref(),
        );
    }
    if let (Some(o), Some(s)) = (obs.otel(), span) {
        o.end(s);
    }
    resp
}

/// Routes a request: internal paths get a 404, then the routing config, `/_nowaki/*` assets,
/// `public/` files, the ISR cache, and the sidecar.
async fn route(state: Arc<ProdState>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    if crate::forward::is_internal_path(&path) {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    // basePath, trailingSlash, redirects, rewrites: a response, or the path to route by.
    let route_path = match &state.front {
        None => None,
        Some(front) => match front.apply(req.method(), req.uri()) {
            crate::front::Step::Respond(resp) => return resp,
            crate::front::Step::Continue(route_path) => route_path,
        },
    };
    let lookup = route_path.as_deref().unwrap_or(&path);
    // Build assets are served from memory, without the sidecar. HEAD is handled as GET here and
    // below; axum drops the body.
    if matches!(*req.method(), Method::GET | Method::HEAD) && lookup.starts_with("/_nowaki/") {
        return serve_static(&state, lookup, req.headers()).await;
    }
    // public/ files win over routes at the same path (a file is an exact match).
    if matches!(*req.method(), Method::GET | Method::HEAD) {
        if let Some(file) = state.public.get(lookup) {
            return serve_public(file, req.headers()).await;
        }
    }
    if isr_eligible(req.method(), req.headers()) {
        let pathname = isr_path(&path, route_path.as_deref());
        let query = req.uri().query().map(|q| q.to_string());
        let spec = state
            .isr
            .specs
            .lock()
            .unwrap()
            .get(pathname.as_ref())
            .cloned()
            .unwrap_or_default();
        if !spec.no_cache {
            if let Some(key) = isr_key(&pathname, query.as_deref(), req.headers(), &spec) {
                if let Some(resp) = isr_lookup(&state, &key, req.headers()) {
                    return resp;
                }
            }
        }
        return proxy(state, req, true, route_path).await;
    }
    proxy(state, req, false, route_path).await
}

/// Sends the request to the sidecar. A page is assembled into HTML (and stored when `cacheable`
/// and the render opts into ISR); anything else streams through.
async fn proxy(
    state: Arc<ProdState>,
    req: Request,
    cacheable: bool,
    route_path: Option<String>,
) -> Response {
    let pathname = req.uri().path().to_string();
    let query = req.uri().query().map(|q| q.to_string());
    let path_q = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    let url = format!("http://127.0.0.1:{}{}", state.sidecar_port, path_q);
    let method = req.method().clone();
    let headers = req.headers().clone();

    if let Some(rejected) = crate::form_body::reject_before_read(&headers) {
        return rejected.into_response();
    }

    // Only set by `observed` (tracing on): the CLIENT span of the sidecar hop goes under it.
    let client_span = req.extensions().get::<ServerSpan>().and_then(|s| {
        let otel = crate::obs::get().otel()?;
        let mut c = otel.child(&s.0, method.as_str().to_string(), crate::obs::Kind::Client);
        c.attr(
            "server.port",
            crate::obs::Attr::Int(i64::from(state.sidecar_port)),
        );
        Some((otel, c))
    });
    let proxy_limit = crate::form_body::proxy_body_limit();
    let body = match axum::body::to_bytes(req.into_body(), proxy_limit).await {
        Ok(b) => b,
        Err(err) => {
            let (status, body) = crate::form_body::proxy_body_to_bytes_error(&err);
            return (status, body).into_response();
        }
    };

    let mut builder = state.http.request(method, &url).body(body.to_vec());
    builder = crate::forward::apply_traced(
        builder,
        &headers,
        crate::forward::trust_proxy(),
        client_span.as_ref().map(|(_, c)| c.traceparent()),
    );
    // Set after forward::apply, which drops a client's own value of this header.
    if let Some(r) = &route_path {
        builder = builder.header(crate::front::ROUTE_PATH_HEADER, r);
    }
    // Before the render starts: a purge that lands while it runs keeps its result out of the cache.
    let epoch = if cacheable { state.isr.epoch() } else { 0 };

    let sent = builder.send().await;
    if let Some((otel, mut c)) = client_span {
        match &sent {
            Ok(r) => {
                let status = r.status().as_u16();
                c.attr(
                    "http.response.status_code",
                    crate::obs::Attr::Int(i64::from(status)),
                );
                c.error = status >= 500;
            }
            Err(_) => c.error = true,
        }
        otel.end(c);
    }
    let resp = match sent {
        Ok(r) => r,
        Err(err) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("failed to connect to prod-sidecar: {err}"),
            )
                .into_response()
        }
    };

    let status = resp.status();
    let is_page = resp.headers().get("x-nowaki-page").is_some();
    let resp_headers = resp.headers().clone();
    // A revalidate call during this request (an action, API route, server function): purged
    // before the response goes out, so whatever the browser asks for next renders fresh.
    purge_from(&state.isr, &resp_headers);
    // Sent only while tracing (prod-sidecar.mjs); `observed` names the SERVER span with it.
    let route_name = route_of(&resp_headers).map(|r| RouteName(r.into()));

    if !is_page {
        // Pass through as the sidecar writes it (API, redirect, file stream, streaming SSR,
        // built-in 404/500): the first bytes go out before the last are rendered.
        let mut builder = Response::builder().status(status.as_u16());
        for (name, value) in resp_headers.iter() {
            if name != header::TRANSFER_ENCODING
                && name != header::CONTENT_LENGTH
                && !is_internal_response_header(name.as_str())
            {
                builder = builder.header(name, value);
            }
        }
        let mut out = builder
            .body(Body::from_stream(resp.bytes_stream()))
            .unwrap_or_else(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response());
        if let Some(r) = route_name {
            out.extensions_mut().insert(r);
        }
        return out;
    }
    // Pages come back as JSON (body + meta) for Rust to assemble, so they are read whole.
    let bytes = resp.bytes().await.unwrap_or_default();

    {
        let marker = csp_marker_of(&resp_headers);
        let html = match serde_json::from_slice::<PageMeta>(&bytes) {
            Ok(meta) => assemble(&state.manifest, &meta, marker.as_deref()),
            Err(_) => String::from_utf8_lossy(&bytes).to_string(),
        };
        let isr_secs = if cacheable && status == StatusCode::OK {
            isr_secs_of(&resp_headers)
        } else {
            None
        };
        let mut builder = Response::builder()
            .status(status.as_u16())
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8");
        if isr_secs.is_some() {
            builder = builder.header("x-nowaki-cache", "MISS");
        }
        for (name, value) in resp_headers.iter() {
            let n = name.as_str();
            if n.starts_with("x-nowaki-")
                || name == header::CONTENT_TYPE
                || name == header::CONTENT_LENGTH
                || name == header::TRANSFER_ENCODING
            {
                continue;
            }
            builder = builder.header(name, value);
        }
        // For the CSP layer, which removes it.
        if let Some(m) = &marker {
            builder = builder.header(crate::csp::MARKER_HEADER, m.as_ref());
        }
        // Per-user responses (with Set-Cookie) never go into the shared cache.
        if let Some(secs) = isr_secs {
            if !resp_headers.contains_key(header::SET_COOKIE) {
                maybe_store(
                    &state,
                    &pathname,
                    route_path.as_deref(),
                    query.as_deref(),
                    &headers,
                    &resp_headers,
                    secs,
                    status.as_u16(),
                    &html,
                    epoch,
                );
            }
        }
        let mut out = builder
            .body(Body::from(html))
            .unwrap_or_else(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response());
        if let Some(r) = route_name {
            out.extensions_mut().insert(r);
        }
        out
    }
}

/// The page document, as `document.mjs` `prodDocument` builds it on the adapters. Islands are
/// picked from `<nowaki-island name="...">` in the body.
/// `marker`: the render's CSP marker (`x-nowaki-csp-marker`), written on the scripts added here so
/// the CSP layer gives them the response's nonce, as the renderer did for its own tags.
fn assemble(manifest: &Manifest, meta: &PageMeta, marker: Option<&str>) -> String {
    let base = &manifest.asset_base;
    let nonce = marker
        .map(|m| format!(" nonce=\"{m}\""))
        .unwrap_or_default();
    let island_names = scan_island_names(&meta.body);
    let has_islands = (!island_names.is_empty() || meta.router) && manifest.runtime.is_some();

    let mut preload_files: Vec<String> = Vec::new();
    if has_islands {
        let runtime = manifest.runtime.clone().unwrap();
        let mut entry_chunks = vec![runtime];
        for n in &island_names {
            if let Some(f) = manifest.islands.get(n) {
                entry_chunks.push(f.clone());
            }
        }
        let mut seen = HashSet::new();
        for chunk in entry_chunks {
            if seen.insert(chunk.clone()) {
                preload_files.push(chunk.clone());
            }
            if let Some(deps) = manifest.preload.get(&chunk) {
                for dep in deps {
                    if seen.insert(dep.clone()) {
                        preload_files.push(dep.clone());
                    }
                }
            }
        }
    }
    let preload = preload_files
        .iter()
        .map(|f| format!("<link rel=\"modulepreload\" href=\"{base}{f}\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let runtime_script = if has_islands {
        // The lazy router chunk's URL goes in data-router (islands.js imports it when idle).
        let data_router = match &manifest.router_runtime {
            Some(r) => format!(" data-router=\"{base}{r}\""),
            None => String::new(),
        };
        format!(
            "<script{nonce} id=\"nowaki-runtime\" type=\"module\" src=\"{base}{}\"{data_router}></script>",
            manifest.runtime.as_ref().unwrap()
        )
    } else {
        String::new()
    };
    let live_script = if meta.body.contains("<nowaki-live") {
        match &manifest.live_runtime {
            Some(f) => {
                format!(
                    "<script{nonce} id=\"nowaki-live\" type=\"module\" src=\"{base}{f}\"></script>"
                )
            }
            None => String::new(),
        }
    } else {
        String::new()
    };

    format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\"{html_attrs}>\n<head>\n<meta charset=\"utf-8\" />\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n<title>{title}</title>\n<meta name=\"nowaki-head\" content=\"start\" />\n{preload}\n{head}\n<meta name=\"nowaki-head\" content=\"end\" />\n</head>\n<body{body_attrs}>\n{body}\n{runtime_script}\n{live_script}\n</body>\n</html>",
        lang = escape_html(&meta.lang),
        html_attrs = meta.html_attrs,
        body_attrs = meta.body_attrs,
        title = escape_html(&meta.title),
        head = meta.head,
        body = meta.body,
    )
}

fn scan_island_names(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let needle = "<nowaki-island name=\"";
    let mut rest = body;
    while let Some(i) = rest.find(needle) {
        let after = &rest[i + needle.len()..];
        if let Some(end) = after.find('"') {
            out.push(after[..end].to_string());
            rest = &after[end..];
        } else {
            break;
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembled_scripts_carry_the_render_marker_only() {
        let manifest = Manifest {
            runtime: Some("islands-1.js".into()),
            live_runtime: Some("live-1.js".into()),
            asset_base: "/_nowaki/".into(),
            ..Default::default()
        };
        let meta = PageMeta {
            body: r#"<nowaki-island name="C"></nowaki-island><nowaki-live></nowaki-live><script>raw()</script>"#.into(),
            title: "t".into(),
            head: r#"<style>raw{}</style>"#.into(),
            lang: "en".into(),
            html_attrs: String::new(),
            body_attrs: String::new(),
            router: false,
        };
        let m = "0123456789abcdef0123456789abcdef";
        let html = assemble(&manifest, &meta, Some(m));
        assert!(html.contains(&format!(
            r#"<script nonce="{m}" id="nowaki-runtime" type="module" src="/_nowaki/islands-1.js">"#
        )));
        assert!(html.contains(&format!(
            r#"<script nonce="{m}" id="nowaki-live" type="module" src="/_nowaki/live-1.js">"#
        )));
        assert!(html.contains("<script>raw()</script>") && html.contains("<style>raw{}</style>"));
        assert_eq!(html.matches("nonce=").count(), 2);
        let plain = assemble(&manifest, &meta, None);
        assert!(!plain.contains("nonce="));
    }

    #[test]
    fn internal_response_headers_never_pass_through() {
        assert!(is_internal_response_header("x-nowaki-purge"));
        assert!(is_internal_response_header("x-nowaki-tags"));
        assert!(is_internal_response_header("x-nowaki-route"));
        // The client router reads this one from an intercepted fragment.
        assert!(!is_internal_response_header("x-nowaki-slot"));
        assert!(!is_internal_response_header("cache-control"));
    }

    /// The live.js tag of an assembled page matches what prodDocument writes for `nowaki start`
    /// (the fixture is shared with scripts/router-test.mjs).
    #[test]
    fn assembled_live_script_matches_the_shared_fixture() {
        let fx: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/live-script-cases.json")).unwrap();
        let manifest = Manifest {
            runtime: fx["manifest"]["runtime"].as_str().map(str::to_string),
            live_runtime: fx["manifest"]["liveRuntime"].as_str().map(str::to_string),
            asset_base: fx["assetBase"].as_str().unwrap().to_string(),
            ..Default::default()
        };
        let mut n = 0;
        for c in fx["cases"].as_array().unwrap() {
            if c["target"] != "start" {
                continue;
            }
            n += 1;
            let meta = PageMeta {
                body: c["body"].as_str().unwrap().to_string(),
                title: "t".into(),
                head: String::new(),
                lang: "en".into(),
                html_attrs: String::new(),
                body_attrs: String::new(),
                router: false,
            };
            let html = assemble(&manifest, &meta, None);
            match c["script"].as_str() {
                Some(tag) => {
                    assert!(html.contains(tag), "{tag} in {html}");
                    assert_eq!(html.matches("id=\"nowaki-live\"").count(), 1);
                }
                None => assert!(!html.contains("id=\"nowaki-live\""), "{html}"),
            }
        }
        assert!(n >= 2);
    }
}
