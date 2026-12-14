//! The ISR cache of `nowaki start`: entries keyed by path and learned `Vary` inputs,
//! stale-while-revalidate refetches, startup warming, and purges by path and tag
//! (`revalidatePath` / `revalidateTag`) from the sidecar.

use super::*;

/// The in-memory ISR cache for routes with `export const revalidate = <seconds>`
/// (stale-while-revalidate). One per process.
pub(super) struct IsrCache {
    entries: Mutex<HashMap<String, Arc<CacheEntry>>>,
    inflight: Mutex<HashSet<String>>, // keys being revalidated (single-flight)
    pub(super) specs: Mutex<HashMap<String, VarySpec>>, // learned Vary spec per ISR path
    max: usize,                       // entry cap (`NOWAKI_ISR_MAX`, default 1024)
    /// Bumped by every purge. A render records it before asking the sidecar, so a purge that
    /// happens while the render runs keeps its result out of the cache (see `IsrCache::insert`).
    epoch: AtomicU64,
    /// The last purges, newest last, for that check.
    purges: Mutex<VecDeque<Purge>>,
}

/// How many purges `IsrCache::purges` remembers. A render that started before the oldest one is
/// not stored (it can't be checked), which only costs a re-render.
const PURGE_LOG: usize = 64;

/// One `revalidatePath` / `revalidateTag` batch: browser paths and tags (server/revalidate.mjs).
#[derive(Default, Debug, PartialEq)]
pub(super) struct Purge {
    epoch: u64,
    paths: Vec<String>,
    tags: Vec<String>,
}

impl Purge {
    fn matches(&self, path: &str, tags: &[Box<str>]) -> bool {
        self.paths.iter().any(|p| p == path)
            || tags.iter().any(|t| self.tags.iter().any(|x| **x == **t))
    }

    fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.tags.is_empty()
    }
}

/// Percent-decodes one item of an `x-nowaki-purge` / `x-nowaki-tags` list (server/revalidate.mjs
/// `encodeEntries`); None when it isn't valid UTF-8 or has a broken escape.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The items of an encoded list, decoded; broken ones are dropped.
fn decode_list(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .split(',')
        .filter(|s| !s.is_empty())
        .filter_map(percent_decode)
}

/// `t:<tag>` / `p:<browser path>` entries into a purge (epoch unset).
fn decode_purge(value: &str) -> Purge {
    let mut out = Purge::default();
    for e in decode_list(value) {
        if let Some(t) = e.strip_prefix("t:") {
            if !t.is_empty() {
                out.tags.push(t.to_string());
            }
        } else if let Some(p) = e.strip_prefix("p:") {
            if p.starts_with('/') {
                out.paths.push(p.to_string());
            }
        }
    }
    out
}

/// `NOWAKI_PURGE <token> <entries>`: a revalidate call made outside a request. None for any other
/// line, including one with the wrong token (app log output can't purge).
pub(super) fn purge_line(line: &str) -> Option<Purge> {
    let (token, entries) = line.strip_prefix("NOWAKI_PURGE ")?.split_once(' ')?;
    (token == crate::live::publish_token()).then(|| decode_purge(entries.trim()))
}

/// The inputs a route's render depends on (Vary), learned from `x-nowaki-vary` /
/// `x-nowaki-vary-query` and folded into the cache key, so a page that reads a header can't leak
/// across users and unread queries can't flood the cache.
#[derive(Default, Clone)]
pub(super) struct VarySpec {
    query: bool,                                 // reads the query string
    headers: std::collections::BTreeSet<String>, // header names read (lowercase, sorted)
    pub(super) no_cache: bool,                   // varies on "*": never cached
}

struct CacheEntry {
    status: u16,
    /// The page, pre-compressed once when stored. With CSP on, every response gets a fresh nonce,
    /// so only `plain` is kept and no ETag is sent (see `isr_store`).
    body: crate::encoding::Variants,
    with_etag: bool,
    headers: Vec<(String, String)>, // response headers to restore (see `kept_headers`)
    stored_at: Instant,
    revalidate: Duration,
    /// The path (with the query when the route reads it) a background revalidation sends to the
    /// sidecar to render the same variant.
    refetch_path: String,
    /// The headers that revalidation sends with it: the varied values, the public origin and the
    /// route path.
    refetch_headers: Vec<(String, String)>,
    /// The browser path of the key (before `\u{1d}`): what `revalidatePath` matches.
    path: Box<str>,
    /// `export const tags` of the render (`x-nowaki-tags`): what `revalidateTag` matches.
    tags: Box<[Box<str>]>,
    /// The route pattern (`x-nowaki-route`, sent only while tracing), for a hit's span name.
    route: Option<Box<str>>,
    /// The render's CSP marker, on the tags Nowaki emitted. Stays on the server: every response
    /// names it to the CSP layer, which turns it into that response's nonce.
    csp_marker: Option<Box<str>>,
}

impl IsrCache {
    pub(super) fn new() -> Self {
        let max = std::env::var("NOWAKI_ISR_MAX")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(1024);
        Self::with_max(max)
    }

    fn with_max(max: usize) -> Self {
        IsrCache {
            entries: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashSet::new()),
            specs: Mutex::new(HashMap::new()),
            max,
            epoch: AtomicU64::new(0),
            purges: Mutex::new(VecDeque::new()),
        }
    }

    /// The epoch to pass to `insert` for a render that starts now.
    pub(super) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Deletes every entry whose path or tags `purge` names (one scan: purges are rare and the
    /// map holds at most `NOWAKI_ISR_MAX` entries, so nothing is indexed on store). The next
    /// request for them is a MISS that renders fresh. Returns how many were removed.
    pub(super) fn purge(&self, mut purge: Purge) -> usize {
        if purge.is_empty() {
            return 0;
        }
        // The entries lock is held across the epoch bump and the scan, and `insert` checks the log
        // under the same lock, so a render can't slip its stale result in between.
        let mut map = self.entries.lock().unwrap();
        purge.epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let before = map.len();
        map.retain(|_, e| !purge.matches(&e.path, &e.tags));
        let removed = before - map.len();
        let mut log = self.purges.lock().unwrap();
        if log.len() >= PURGE_LOG {
            log.pop_front();
        }
        log.push_back(purge);
        removed
    }

    /// Whether a purge after `epoch` names this path or one of these tags (or may have: it fell
    /// out of the log). Called with the entries lock held.
    fn purged_since(&self, epoch: u64, path: &str, tags: &[Box<str>]) -> bool {
        if self.epoch.load(Ordering::Acquire) == epoch {
            return false;
        }
        let log = self.purges.lock().unwrap();
        if log.front().is_none_or(|p| p.epoch > epoch + 1) {
            return true;
        }
        log.iter().any(|p| p.epoch > epoch && p.matches(path, tags))
    }

    /// Stores a render that started at `epoch` (`IsrCache::epoch`), unless a purge since then
    /// covers it. When over the cap, the oldest entry of the same pathname goes first (a
    /// query/header flood doesn't evict other routes).
    fn insert(&self, key: &str, entry: CacheEntry, epoch: u64) {
        let mut map = self.entries.lock().unwrap();
        if self.purged_since(epoch, &entry.path, &entry.tags) {
            return;
        }
        if map.len() >= self.max && !map.contains_key(key) {
            let path = key.split(['?', '\u{1e}', '\u{1f}']).next().unwrap_or(key);
            let victim = map
                .iter()
                .filter(|(k, _)| k.split(['?', '\u{1e}', '\u{1f}']).next() == Some(path))
                .min_by_key(|(_, e)| e.stored_at)
                .map(|(k, _)| k.clone())
                .or_else(|| {
                    map.iter()
                        .min_by_key(|(_, e)| e.stored_at)
                        .map(|(k, _)| k.clone())
                });
            if let Some(v) = victim {
                map.remove(&v);
            }
        }
        map.insert(key.to_string(), Arc::new(entry));
    }
}

/// The page's tags from `x-nowaki-tags` (none without the header).
fn tags_of(h: &reqwest::header::HeaderMap) -> Box<[Box<str>]> {
    h.get(TAGS_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|v| decode_list(v).map(String::into_boxed_str).collect())
        .unwrap_or_default()
}

/// The route pattern from `x-nowaki-route` (sent only while tracing).
pub(super) fn route_of(h: &reqwest::header::HeaderMap) -> Option<Box<str>> {
    h.get(ROUTE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(Box::from)
}

/// Purges what a sidecar response names in `x-nowaki-purge` (a revalidate call during the request).
pub(super) fn purge_from(isr: &IsrCache, h: &reqwest::header::HeaderMap) {
    if let Some(v) = h.get(PURGE_HEADER).and_then(|v| v.to_str().ok()) {
        isr.purge(decode_purge(v));
    }
}

/// Sent by the client router for an intercepting route's fragment (slots.mjs `renderIntercept`).
const INTERCEPT_HEADER: &str = "x-nowaki-intercept";

/// Whether the ISR cache may answer (and store) a request: GETs, except the client router asking
/// for an intercepting slot's fragment. The ISR key is the path, so a cached full page must not
/// answer that request, and the fragment must not be stored.
pub(super) fn isr_eligible(method: &Method, headers: &axum::http::HeaderMap) -> bool {
    *method == Method::GET && !headers.contains_key(INTERCEPT_HEADER)
}

/// The ISR cache's path for a request: the browser's path, plus the route path when a rewrite or
/// basePath made them differ (a cached render belongs to the route it was rendered from).
pub(super) fn isr_path<'a>(
    pathname: &'a str,
    route_path: Option<&str>,
) -> std::borrow::Cow<'a, str> {
    match route_path {
        None => std::borrow::Cow::Borrowed(pathname),
        Some(r) => std::borrow::Cow::Owned(format!("{pathname}\u{1d}{r}")),
    }
}

/// The ISR key: the ISR path, the query when the route reads it, the public origin, and the
/// varied headers in the spec's sorted order. `None` means the request bypasses the cache (no
/// lookup, no store): a varied header that repeats, or whose value isn't visible ASCII (plus
/// SP/HTAB), can't be keyed faithfully. The sidecar sees every value (Node joins repeats and
/// keeps obs-text bytes), so keying on a lossy view of them would store one visitor's render
/// under another visitor's key. An absent header and an empty one get different keys, since a
/// loader can tell them apart.
pub(super) fn isr_key(
    pathname: &str,
    query: Option<&str>,
    headers: &axum::http::HeaderMap,
    spec: &VarySpec,
) -> Option<String> {
    let mut k = String::from(pathname);
    if spec.query {
        if let Some(q) = query {
            k.push('?');
            k.push_str(q);
        }
    }
    // `ctx.url.origin` (and canonical / og:url without a `site`) comes from the public host, so a
    // render for one host must not be served to another.
    let trust = crate::forward::trust_proxy();
    if let Some(host) = crate::forward::public_host(headers, trust) {
        if !host.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        k.push('\u{1e}');
        k.push_str(crate::forward::public_proto(headers, trust));
        k.push_str("://");
        k.push_str(&host);
    }
    for name in &spec.headers {
        k.push('\u{1f}'); // header boundary (to_str() rejects control characters in values)
        k.push_str(name);
        let mut values = headers.get_all(name.as_str()).iter();
        let Some(first) = values.next() else {
            continue; // absent: name only, no '='
        };
        if values.next().is_some() {
            return None;
        }
        k.push('=');
        k.push_str(first.to_str().ok()?);
    }
    Some(k)
}

pub(super) fn isr_lookup(
    state: &Arc<ProdState>,
    key: &str,
    req: &axum::http::HeaderMap,
) -> Option<Response> {
    let entry = state.isr.entries.lock().unwrap().get(key).cloned()?;
    let stale = entry.stored_at.elapsed() >= entry.revalidate;
    if stale {
        spawn_revalidate(state.clone(), key.to_string());
    }
    Some(cached_response(
        &entry,
        if stale { "STALE" } else { "HIT" },
        req,
    ))
}

fn cached_response(
    entry: &CacheEntry,
    cache_status: &str,
    req: &axum::http::HeaderMap,
) -> Response {
    let mut builder = Response::builder()
        .status(entry.status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header("x-nowaki-cache", cache_status);
    for (n, v) in &entry.headers {
        builder = builder.header(n.as_str(), v.as_str());
    }
    if let Some(m) = &entry.csp_marker {
        builder = builder.header(crate::csp::MARKER_HEADER, m.as_ref());
    }
    let mut resp = if entry.with_etag {
        entry.body.respond(req, builder, entry.status)
    } else {
        builder
            .body(Body::from(entry.body.plain.clone()))
            .unwrap_or_else(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
    };
    if let Some(r) = &entry.route {
        resp.extensions_mut().insert(RouteName(r.to_string()));
    }
    resp
}

pub(super) fn isr_warm_enabled() -> bool {
    !matches!(
        std::env::var("NOWAKI_ISR_WARM")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("0" | "off" | "false" | "no")
    )
}

/// Renders every ISR page once in the background right after startup (`NOWAKI_ISR_WARM=0` turns
/// it off), so the first visitor already gets a cached page from Rust. Each page goes through the
/// normal request path with no cookies, so it is stored exactly as an anonymous visit would be:
/// pages that vary on a header are keyed by that header's absence (an anonymous visitor), never
/// serving someone who sends it. Two at a time, to leave the renderer free for real traffic.
pub(super) async fn warm_isr(state: Arc<ProdState>, host: String) {
    use futures_util::StreamExt;
    let started = Instant::now();
    let url = format!(
        "http://127.0.0.1:{}/__nowaki/isr-urls?max={}",
        state.sidecar_port, state.isr.max
    );
    let urls: Vec<String> = match state.http.get(&url).send().await {
        Ok(r) if r.status().is_success() => r
            .bytes()
            .await
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default(),
        _ => return,
    };
    if urls.is_empty() {
        return;
    }
    let total = urls.len();
    let warmed = futures_util::stream::iter(urls)
        .map(|path| {
            let state = state.clone();
            let host = host.clone();
            async move {
                // The URLs are route paths; warm the URL a browser asks for (basePath,
                // trailing slash).
                let uri = match &state.front {
                    Some(front) => front.browser_path(&path),
                    None => path,
                };
                let Ok(req) = Request::builder()
                    .method(Method::GET)
                    .uri(&uri)
                    .header(header::HOST, host)
                    .body(Body::empty())
                else {
                    return false;
                };
                let route_path = match &state.front {
                    None => None,
                    Some(front) => match front.apply(req.method(), req.uri()) {
                        crate::front::Step::Respond(_) => return false,
                        crate::front::Step::Continue(route_path) => route_path,
                    },
                };
                let resp = proxy(state, req, true, route_path).await;
                // MISS = rendered and stored (a Set-Cookie response is served but never stored).
                resp.headers().get("x-nowaki-cache").is_some()
                    && !resp.headers().contains_key(header::SET_COOKIE)
            }
        })
        .buffer_unordered(2)
        .filter(|ok| std::future::ready(*ok))
        .count()
        .await;
    println!(
        "[nowaki] ISR warm-up: {warmed} of {total} pages cached in {} ms",
        started.elapsed().as_millis()
    );
}

/// Revalidates `key` in the background, unless a revalidation of it is already running.
fn spawn_revalidate(state: Arc<ProdState>, key: String) {
    {
        let mut inflight = state.isr.inflight.lock().unwrap();
        if !inflight.insert(key.clone()) {
            return;
        }
    }
    tokio::spawn(async move {
        let _ = revalidate_entry(&state, &key).await;
        state.isr.inflight.lock().unwrap().remove(&key);
    });
}

/// Replays the stored variant (path+query and Vary header values), not a clean GET.
async fn revalidate_entry(state: &Arc<ProdState>, key: &str) -> Option<()> {
    let epoch = state.isr.epoch();
    let (refetch_path, refetch_headers, path) = {
        let e = state.isr.entries.lock().unwrap().get(key).cloned()?;
        (
            e.refetch_path.clone(),
            e.refetch_headers.clone(),
            e.path.clone(),
        )
    };
    let url = format!("http://127.0.0.1:{}{}", state.sidecar_port, refetch_path);
    let mut req = state.http.get(&url);
    for (n, v) in &refetch_headers {
        req = req.header(n, v);
    }
    let resp = req.send().await.ok()?;
    let entry = page_to_entry(state, resp, refetch_path, refetch_headers, path).await?;
    isr_store(state, key, entry, epoch);
    Some(())
}

/// A revalidation's response as a cache entry: only a 200 page (`x-nowaki-page`) with
/// `x-nowaki-revalidate` > 0 and no Set-Cookie (a per-user response).
async fn page_to_entry(
    state: &ProdState,
    resp: reqwest::Response,
    refetch_path: String,
    refetch_headers: Vec<(String, String)>,
    path: Box<str>,
) -> Option<CacheEntry> {
    if resp.status() != StatusCode::OK {
        return None;
    }
    let h = resp.headers();
    if !h.contains_key("x-nowaki-page") || h.contains_key(header::SET_COOKIE) {
        return None;
    }
    let secs = isr_secs_of(h)?;
    let kept = kept_headers(h);
    let tags = tags_of(h);
    let route = route_of(h);
    let csp_marker = csp_marker_of(h);
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await.ok()?;
    let meta: PageMeta = serde_json::from_slice(&bytes).ok()?;
    let html = assemble(&state.manifest, &meta, csp_marker.as_deref());
    Some(CacheEntry {
        status,
        body: crate::encoding::Variants::new(html.into(), None, None),
        with_etag: false,
        headers: kept,
        stored_at: Instant::now(),
        revalidate: Duration::from_secs(secs),
        refetch_path,
        refetch_headers,
        path,
        tags,
        route,
        csp_marker,
    })
}

/// The render's CSP marker (`server/nonce.mjs`), when it named a valid one.
pub(super) fn csp_marker_of(h: &reqwest::header::HeaderMap) -> Option<Box<str>> {
    h.get(crate::csp::MARKER_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|m| crate::csp::valid_marker(m))
        .map(Into::into)
}

pub(super) fn isr_secs_of(h: &reqwest::header::HeaderMap) -> Option<u64> {
    h.get("x-nowaki-revalidate")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
}

/// The response headers a cache entry restores: all but `x-nowaki-*`, Content-Type,
/// Content-Length, Transfer-Encoding and Set-Cookie (never served from the shared cache). The render's Server-Timing is
/// dropped too (a hit gets its own, from `observed`).
fn kept_headers(h: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (name, value) in h.iter() {
        let n = name.as_str();
        if n.starts_with("x-nowaki-")
            || n == SERVER_TIMING
            || name == header::CONTENT_TYPE
            || name == header::CONTENT_LENGTH
            || name == header::TRANSFER_ENCODING
            || name == header::SET_COOKIE
        {
            continue;
        }
        if let Ok(v) = value.to_str() {
            out.push((n.to_string(), v.to_string()));
        }
    }
    out
}

/// Merges the render's `x-nowaki-vary` / `x-nowaki-vary-query` into the ISR path's spec, then
/// stores the render under the resulting key. A `"*"` marks the path uncacheable.
#[allow(clippy::too_many_arguments)]
pub(super) fn maybe_store(
    state: &Arc<ProdState>,
    pathname: &str,
    route_path: Option<&str>,
    query: Option<&str>,
    req_headers: &axum::http::HeaderMap,
    resp_headers: &reqwest::header::HeaderMap,
    secs: u64,
    status: u16,
    html: &str,
    epoch: u64,
) {
    let vary_raw = resp_headers
        .get("x-nowaki-vary")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let vary_query = resp_headers
        .get("x-nowaki-vary-query")
        .and_then(|v| v.to_str().ok())
        == Some("1");
    let names: Vec<String> = vary_raw
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let key_path = isr_path(pathname, route_path);
    let spec = {
        let mut specs = state.isr.specs.lock().unwrap();
        let spec = specs.entry(key_path.to_string()).or_default();
        if names.iter().any(|n| n == "*") {
            spec.no_cache = true;
            return;
        }
        spec.query |= vary_query;
        for n in names {
            spec.headers.insert(n);
        }
        spec.clone()
    };

    // A varied header that repeats or isn't visible ASCII: the render can't be keyed or stored.
    let Some(key) = isr_key(&key_path, query, req_headers, &spec) else {
        return;
    };
    let refetch_path = if spec.query {
        match query {
            Some(q) => format!("{pathname}?{q}"),
            None => pathname.to_string(),
        }
    } else {
        pathname.to_string()
    };
    // isr_key returned Some, so each varied header is absent or a single visible-ASCII value:
    // replaying these reproduces exactly the request the key describes.
    let mut refetch_headers: Vec<(String, String)> = spec
        .headers
        .iter()
        .filter_map(|n| {
            req_headers
                .get(n.as_str())
                .and_then(|v| v.to_str().ok())
                .map(|v| (n.clone(), v.to_string()))
        })
        .collect();
    refetch_headers.extend(public_origin_headers(req_headers));
    if let Some(r) = route_path {
        refetch_headers.push((crate::front::ROUTE_PATH_HEADER.to_string(), r.to_string()));
    }

    isr_store(
        state,
        &key,
        CacheEntry {
            status,
            body: crate::encoding::Variants::new(html.to_string().into(), None, None),
            with_etag: false,
            headers: kept_headers(resp_headers),
            stored_at: Instant::now(),
            revalidate: Duration::from_secs(secs),
            refetch_path,
            refetch_headers,
            path: pathname.into(),
            tags: tags_of(resp_headers),
            route: route_of(resp_headers),
            csp_marker: csp_marker_of(resp_headers),
        },
        epoch,
    );
}

/// The canonical `x-forwarded-host` / `-proto` that `forward::apply` sends, for an ISR refetch to
/// render with the same public origin as the request it replays.
fn public_origin_headers(headers: &axum::http::HeaderMap) -> Vec<(String, String)> {
    let trust = crate::forward::trust_proxy();
    let mut out = Vec::new();
    if let Some(host) = crate::forward::public_host(headers, trust) {
        out.push(("x-forwarded-host".to_string(), host));
    }
    out.push((
        "x-forwarded-proto".to_string(),
        crate::forward::public_proto(headers, trust).to_string(),
    ));
    out
}

/// Stores a render that started at `epoch` (see `IsrCache::insert`).
fn isr_store(state: &ProdState, key: &str, mut entry: CacheEntry, epoch: u64) {
    // Compress and tag once here, outside the lock. Not with CSP: the CSP layer rewrites each
    // HTML response with a new nonce, so a compressed body or a 304 would carry a stale one.
    if crate::csp::mode() == crate::csp::Mode::Off {
        entry.body = crate::encoding::Variants::compressed(entry.body.plain.clone());
        entry.with_etag = true;
    }
    state.isr.insert(key, entry, epoch);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vary_on(names: &[&str]) -> VarySpec {
        VarySpec {
            headers: names.iter().map(|n| n.to_string()).collect(),
            ..VarySpec::default()
        }
    }

    fn header_map(pairs: &[(&str, &[u8])]) -> axum::http::HeaderMap {
        let mut h = axum::http::HeaderMap::new();
        for (n, v) in pairs {
            h.append(
                axum::http::HeaderName::from_bytes(n.as_bytes()).unwrap(),
                axum::http::HeaderValue::from_bytes(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn isr_key_bypasses_repeated_varied_headers() {
        let spec = vary_on(&["accept-language", "cookie"]);
        let anon = isr_key("/p", None, &header_map(&[]), &spec);
        assert!(anon.is_some());
        // `Cookie:` + `Cookie: user=attacker` renders for user=attacker; it used to share the
        // key of an anonymous visitor. It must not be cached at all.
        let dup = header_map(&[("cookie", b""), ("cookie", b"user=attacker")]);
        assert_eq!(isr_key("/p", None, &dup, &spec), None);
        let dup_lang = header_map(&[("accept-language", b""), ("accept-language", b"xx-EVIL")]);
        assert_eq!(isr_key("/p", None, &dup_lang, &spec), None);
        // A repeated header the page does not vary on doesn't matter.
        let other = header_map(&[("x-a", b"1"), ("x-a", b"2")]);
        assert_eq!(isr_key("/p", None, &other, &spec), anon);
    }

    #[test]
    fn isr_key_bypasses_non_visible_ascii_values() {
        let spec = vary_on(&["cookie"]);
        let obs = header_map(&[("cookie", b"user=obs\xff\xfe")]);
        assert_eq!(isr_key("/p", None, &obs, &spec), None);
        let anon = isr_key("/p", None, &header_map(&[]), &spec);
        assert!(anon.is_some());
        // Absent and empty differ (a loader can tell `undefined` from `""`).
        let empty = header_map(&[("cookie", b"")]);
        assert_ne!(isr_key("/p", None, &empty, &spec), anon);
    }

    #[test]
    fn isr_key_keeps_users_apart() {
        let spec = vary_on(&["cookie"]);
        let a = isr_key("/p", None, &header_map(&[("cookie", b"user=a")]), &spec);
        let b = isr_key("/p", None, &header_map(&[("cookie", b"user=b")]), &spec);
        let anon = isr_key("/p", None, &header_map(&[]), &spec);
        assert!(a.is_some() && b.is_some());
        assert_ne!(a, b);
        assert_ne!(a, anon);
        assert_eq!(
            isr_key("/p", None, &header_map(&[("cookie", b"user=a")]), &spec),
            a
        );
    }

    #[test]
    fn isr_key_keeps_hosts_apart() {
        // ctx.url.origin is the public host, so one host's render must not reach another.
        let spec = VarySpec::default();
        let a = isr_key("/p", None, &header_map(&[("host", b"a.example")]), &spec);
        let b = isr_key("/p", None, &header_map(&[("host", b"b.example")]), &spec);
        assert!(a.is_some() && b.is_some());
        assert_ne!(a, b);
        let refetch = public_origin_headers(&header_map(&[("host", b"a.example")]));
        assert!(refetch.contains(&("x-forwarded-host".into(), "a.example".into())));
        assert!(refetch.contains(&("x-forwarded-proto".into(), "http".into())));
    }
    #[test]
    fn intercept_requests_skip_the_isr_cache() {
        assert!(isr_eligible(&Method::GET, &header_map(&[])));
        assert!(!isr_eligible(&Method::POST, &header_map(&[])));
        assert!(!isr_eligible(
            &Method::GET,
            &header_map(&[("x-nowaki-intercept", b"/@modal")])
        ));
    }

    fn entry(path: &str, tags: &[&str]) -> CacheEntry {
        CacheEntry {
            status: 200,
            body: crate::encoding::Variants::new(axum::body::Bytes::from_static(b"x"), None, None),
            with_etag: false,
            headers: Vec::new(),
            stored_at: Instant::now(),
            revalidate: Duration::from_secs(60),
            refetch_path: path.to_string(),
            refetch_headers: Vec::new(),
            path: path.into(),
            tags: tags.iter().map(|t| Box::<str>::from(*t)).collect(),
            route: None,
            csp_marker: None,
        }
    }

    fn keys(cache: &IsrCache) -> Vec<String> {
        let mut k: Vec<String> = cache.entries.lock().unwrap().keys().cloned().collect();
        k.sort();
        k
    }

    fn purge_of(paths: &[&str], tags: &[&str]) -> Purge {
        Purge {
            epoch: 0,
            paths: paths.iter().map(|p| p.to_string()).collect(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn purge_fixture_matches_the_js_encoding() {
        let fx: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/purge-cases.json")).unwrap();
        let strings = |v: &serde_json::Value| -> Vec<String> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        };
        for c in fx["encode"]
            .as_array()
            .unwrap()
            .iter()
            .chain(fx["broken"].as_array().unwrap())
        {
            let header = c["header"].as_str().unwrap();
            let got: Vec<String> = decode_list(header).collect();
            assert_eq!(got, strings(&c["entries"]), "decode {header}");
        }
        for c in fx["purge"].as_array().unwrap() {
            let header = c["header"].as_str().unwrap();
            let got = decode_purge(header);
            assert_eq!(got.paths, strings(&c["paths"]), "paths of {header}");
            assert_eq!(got.tags, strings(&c["tags"]), "tags of {header}");
        }
    }

    #[test]
    fn purge_by_tag_deletes_only_tagged_entries() {
        let cache = IsrCache::with_max(16);
        cache.insert("/blog/a", entry("/blog/a", &["posts", "post:a"]), 0);
        cache.insert("/blog/b", entry("/blog/b", &["posts", "post:b"]), 0);
        cache.insert("/about", entry("/about", &[]), 0);
        assert_eq!(cache.purge(purge_of(&[], &["post:a"])), 1);
        assert_eq!(keys(&cache), ["/about", "/blog/b"]);
        assert_eq!(cache.purge(purge_of(&[], &["posts"])), 1);
        assert_eq!(keys(&cache), ["/about"]);
        assert_eq!(cache.purge(purge_of(&[], &[])), 0);
    }

    #[test]
    fn purge_by_path_covers_every_query_vary_and_route_variant() {
        let cache = IsrCache::with_max(16);
        for key in [
            "/blog",
            "/blog?page=2",
            "/blog\u{1e}http://a.test\u{1f}cookie=x",
            "/blog\u{1d}/posts",
        ] {
            cache.insert(key, entry("/blog", &[]), 0);
        }
        cache.insert("/blog/", entry("/blog/", &[]), 0);
        cache.insert("/blogroll", entry("/blogroll", &[]), 0);
        assert_eq!(cache.purge(purge_of(&["/blog"], &[])), 4);
        assert_eq!(keys(&cache), ["/blog/", "/blogroll"]);
    }

    #[test]
    fn a_render_started_before_a_purge_is_not_stored() {
        let cache = IsrCache::with_max(16);
        cache.insert("/p", entry("/p", &["t"]), cache.epoch());
        // A background revalidation (or a MISS render) starts, then the page is purged.
        let started = cache.epoch();
        assert_eq!(cache.purge(purge_of(&[], &["t"])), 1);
        cache.insert("/p", entry("/p", &["t"]), started);
        assert!(
            keys(&cache).is_empty(),
            "the stale render must not come back"
        );
        // A purge of something else doesn't block it; a render started after the purge is stored.
        let other = cache.epoch();
        cache.purge(purge_of(&["/elsewhere"], &[]));
        cache.insert("/p", entry("/p", &["t"]), other);
        assert_eq!(keys(&cache), ["/p"]);
        // A purge of a page that isn't cached yet still stops its first render.
        let first = cache.epoch();
        cache.purge(purge_of(&["/new"], &[]));
        cache.insert("/new", entry("/new", &[]), first);
        assert_eq!(keys(&cache), ["/p"]);
    }

    #[test]
    fn a_render_older_than_the_purge_log_is_not_stored() {
        let cache = IsrCache::with_max(16);
        let started = cache.epoch();
        for i in 0..=PURGE_LOG {
            cache.purge(purge_of(&[&format!("/x{i}")], &[]));
        }
        cache.insert("/p", entry("/p", &[]), started);
        assert!(keys(&cache).is_empty());
        cache.insert("/p", entry("/p", &[]), cache.epoch());
        assert_eq!(keys(&cache), ["/p"]);
    }

    #[test]
    fn purge_lines_need_the_publish_token() {
        let token = crate::live::publish_token();
        let ok = purge_line(&format!("NOWAKI_PURGE {token} t:posts,p:/blog")).unwrap();
        assert_eq!(
            ok,
            Purge {
                epoch: 0,
                paths: vec!["/blog".into()],
                tags: vec!["posts".into()]
            }
        );
        assert_eq!(purge_line("NOWAKI_PURGE wrong t:posts"), None);
        assert_eq!(purge_line("NOWAKI_PURGE t:posts"), None);
        assert_eq!(purge_line(&format!("[app] NOWAKI_PURGE {token} t:x")), None);
    }

    /// A 2000-character non-ASCII path is a ~30 KB line (its browser path's `%` escapes are
    /// escaped again): the stdout channel carries what the 8 KB header can't.
    #[test]
    fn a_long_purge_line_decodes() {
        let token = crate::live::publish_token();
        let path = format!("/{}", "%E6%97%A5".repeat(1999));
        let line = format!("NOWAKI_PURGE {token} p:{}", path.replace('%', "%25"));
        assert!(line.len() > 24 * 1024);
        let purge = purge_line(&line).unwrap();
        assert_eq!(purge.paths, vec![path]);
    }
}
