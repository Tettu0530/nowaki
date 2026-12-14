// Request handler shared by dev / prod / edge. Environment differences are injected via env.

import { Readable } from "node:stream";
import { h } from "preact";
import { renderToStringAsync } from "preact-render-to-string";
import { renderToReadableStream } from "preact-render-to-string/stream";

import { matchIntercept, matchRoute, matchSlot, pathParts, prefixDepth, routeUnderPrefix, underPrefix } from "./router.mjs";
import { basePath } from "./base-path.mjs";
import { mergeAttrs } from "./document.mjs";
import { hreflangTags, mergeMeta, robotsTxt, seoTags, sitemapXml } from "./seo.mjs";
import { browserPathFor, clientI18n, localeAlternates, localeGroups, splitLocale } from "./i18n.mjs";
import { localeState, runWithLocale } from "./i18n-context.mjs";
import { sitemapUrls } from "./isr-urls.mjs";
import { makeContext } from "./context.mjs";
import { requestBodyResult } from "./request-body.mjs";
import { dispatchServerFn, runWithContext, SERVER_FN_PATH } from "./functions.mjs";
import { corsPreflight, withCorsOnResult } from "./cors.mjs";
import { isCrossSite } from "./origin.mjs";
import { dispatchLiveEvent, LIVE_EVENT_PATH } from "./live-event.mjs";
import { encodeEntries, encodeTags, flushPurge, REVALIDATE_PATH, revalidateEndpoint, revalidateEndpointEnabled, TAGS_HEADER } from "./revalidate.mjs";
import { logError } from "./log.mjs";
import { cspOn, nonce, nonceAttr, withCspMarker } from "./nonce.mjs";

// Internal path the client router fetches loading/error boundary HTML from, once.
export const BOUNDARIES_PATH = "/__nowaki/boundaries";

export async function sendResult(res, result) {
  res.writeHead(result.status ?? 200, result.headers ?? {});
  if (result.stream) {
    Readable.fromWeb(result.stream).pipe(res);
    return;
  }
  res.end(result.body ?? "");
}

const HTML = { "content-type": "text/html; charset=utf-8" };
const JSON_CT = { "content-type": "application/json; charset=utf-8" };

/// env provides:
///   routeTable(version) -> { routes, layouts, middleware, slots, notFound, errorRoute,
///     loadingBoundaries, errorBoundaries }
///   importModule(file, version) -> module
///   ensureIslands(version) -> prepares the island registry (call before rendering)
///   renderDocument({ mod, body, meta }) -> final HTML string
///   renderShell({ mod, meta }) (optional) -> { head, tail } for streamed pages
///   renderError(err) -> { status, headers, body } (500 page differs between dev/prod)
///   onError(err, ctx) (optional) -> called for every error that becomes a 500 page
///   routeCss(file, version) / routeScripts(file, mod, version) (optional) -> a route's
///     stylesheet URLs / page scripts (see withRouteCss / withScripts)
///   fonts (optional) -> { css, preload } of the self-hosted fonts
///   site, trailingSlash, staticOutput, i18n, dev (optional) -> the app's settings
///   serverFunctions (optional) -> the server function registry for SERVER_FN_PATH
///   live (optional) -> { lookup(name, version), render } for POST /__nowaki/live-event
///   isrStore (optional) -> true on `nowaki start`: ISR responses carry `x-nowaki-tags`, and
///     revalidate*() calls ride on the response as `x-nowaki-purge` (server/revalidate.mjs)
///   purge(entries, ctx) (optional) -> an adapter's CDN purge, awaited before the response returns
///     (`ctx`: the request's context, absent for a call made outside a request)
///   cacheTagHeader(entries) (optional) -> { [header]: value } an adapter's CDN keys a page by;
///     `entries` are the page's `t:<tag>` plus `p:<browser path>` (the form `purge` receives)
///   trace (optional) -> server/trace.mjs `createTrace`: Server-Timing phases and spans. Null when
///     both are off, so a request pays one check per phase.
// Not async itself: the request's promise is routeRequest's, so an app without i18n (and without
// NOWAKI_CSP) pays these checks and no extra async frame. Under a CSP the request renders with a
export function handleRequest(env, info) {
  const pre = corsPreflight(env.cors, {
    method: info.method,
    origin: rawHeader(info)("origin"),
    pathname: info.url.pathname,
    requestMethod: rawHeader(info)("access-control-request-method"),
    requestHeaders: rawHeader(info)("access-control-request-headers"),
  });
  if (pre) return Promise.resolve(pre);
  if (cspOn()) return withCspMarker(() => (env.i18n ? localizedRequest(env, info) : routeRequest(env, info)));
  return env.i18n ? localizedRequest(env, info) : routeRequest(env, info);
}

// `localized` (the localeState() of the request) comes from localizedRequest, which has split the
// locale off the route path.
async function routeRequest(env, info, localized) {
  const { method, url, version } = info;
  const table = await env.routeTable(version);
  // What routing, middleware and the 404 see; ctx.url stays the URL the browser asked for.
  const path = localized ? localized.path : resolveRequestPath(env, info, url);
  let match = matchRoute(table.routes, path);
  // With prefixDefaultLocale, an unprefixed page is a 404 (API and file routes still answer).
  if (match && localized && !localized.prefixed && localized.i18n.prefixDefault && !match.isApi) match = null;
  // `ctx.routePath` is the path routing used: no basePath, no locale prefix.
  const ctx = makeContext({ ...info, params: match?.params ?? {}, routePath: path });
  if (env.trace) {
    const tr = (ctx.__trace = env.trace.start(method, rawHeader(info), url.pathname));
    if (match) tr.setRoute(routeName(table, match.file));
  }
  // The site's URL (NOWAKI_SITE / nowaki.config `site`), for absolute links in feeds and the like.
  // Parsed on first read: most requests never look at it.
  let site;
  Object.defineProperty(ctx, "site", {
    get: () => (env.site ? (site ??= new URL(env.site)) : undefined),
    configurable: true,
    enumerable: true,
  });

  // Framework endpoints answer before routing and middleware.
  if (env.serverFunctions && url.pathname === SERVER_FN_PATH) {
    ctx.__purgeClosed = false;
    return finalize(ctx, await dispatchServerFn(ctx, info, env.serverFunctions, { dev: env.dev === true }));
  }
  if (env.live && url.pathname === LIVE_EVENT_PATH) {
    // The event runs with this request as getContext() (handlers and live.authorize see its cookies).
    return finalize(ctx, await inRequest(ctx, () => dispatchLiveEvent(ctx, info, env.live)));
  }

  if (method === "GET" && url.pathname === BOUNDARIES_PATH) {
    return finalize(ctx, await renderBoundaries(env, table, version));
  }
  // Off (a 404 like any unknown path) unless NOWAKI_REVALIDATE_SECRET is set.
  if (url.pathname === REVALIDATE_PATH && revalidateEndpointEnabled()) {
    return finalize(ctx, await inRequest(ctx, () => revalidateEndpoint(ctx)));
  }

  try {
    const unsafe = method !== "GET" && method !== "HEAD" && method !== "OPTIONS";
    const crossOrigin = unsafe && isCrossSite(rawHeader(info));
    // A cross-site write sees an empty, read-only session from the first middleware on; the
    // route's `csrf = false` lifts that below (for a session nothing has read yet).
    if (crossOrigin) ctx.__sessionMode = "crossSite";

    // Middleware runs before the 404 check and short-circuits if it returns a Response.
    const short = await runMiddleware(env, table, ctx, version, path, match);
    if (short) return finalize(ctx, short, env, table, version);

    // Intercepting routes: the client router asks for a slot's fragment with x-nowaki-intercept.
    // An app without slots pays the length check.
    const intercepts = table.slots?.length ? interceptIndex(table) : null;
    if (intercepts && method === "GET") {
      const id = rawHeader(info)("x-nowaki-intercept");
      const frag = id ? await renderIntercept(env, intercepts.get(id), ctx, version, path) : null;
      if (frag) return finalize(ctx, frag, env, table, version);
    }

    if (!match) {
      // With a site URL, sitemap.xml and robots.txt are generated unless a route or a public/
      // file (served before this) provides them.
      if (env.site && (method === "GET" || method === "HEAD")) {
        if (path === "/sitemap.xml") {
          const i18n = env.i18n;
          const alternates = i18n ? (paths) => localeGroups(i18n, paths) : undefined;
          const body = sitemapXml(env.site, await sitemapUrls(env, version), { trailingSlash: env.trailingSlash, staticOutput: env.staticOutput === true, alternates });
          return finalize(ctx, { status: 200, headers: { "content-type": "application/xml; charset=utf-8" }, body }, env, table, version);
        }
        if (path === "/robots.txt") {
          return finalize(ctx, { status: 200, headers: { "content-type": "text/plain; charset=utf-8" }, body: robotsTxt(env.site) }, env, table, version);
        }
      }
      return finalize(ctx, await render404(env, table, ctx, version), env, table, version);
    }

    const mod = await env.importModule(match.file, version);

    // Cross-site writes to page actions and API / file routes are rejected (403) after middleware,
    // unless the route opts out with `export const csrf = false`.
    const crossSite = crossOrigin && mod.csrf !== false;
    if (crossOrigin && !crossSite) ctx.__sessionMode = undefined;

    if (match.isApi) {
      if (crossSite) return finalize(ctx, FORBIDDEN, env, table, version);
      // Inside the request's context, so getContext() and revalidate*() work there.
      const tok = ctx.__trace?.begin(null, "api");
      let res;
      try {
        res = await inRequest(ctx, () => handleApi(mod, ctx, match.fileExt));
      } finally {
        ctx.__trace?.end(tok);
      }
      return finalize(ctx, res, env, table, version);
    }

    if (crossSite && typeof mod.action === "function") return finalize(ctx, FORBIDDEN, env, table, version);

    // OPTIONS (a CORS preflight any site can send) never runs the action; it renders the page.
    if (method !== "GET" && method !== "HEAD" && method !== "OPTIONS" && typeof mod.action === "function") {
      const tok = ctx.__trace?.begin("action", "action");
      let out;
      try {
        out = await inRequest(ctx, () => mod.action(ctx));
      } finally {
        ctx.__trace?.end(tok);
      }
      const res = toResult(out);
      if (res) return finalize(ctx, res, env, table, version);
      ctx.actionData = out; // data → re-render the page
    }

    const page = await renderRoute(env, table, match, mod, ctx, version, path);
    return finalize(ctx, intercepts ? varyIntercept(intercepts, path, page) : page, env, table, version);
  } catch (err) {
    if (ctx._redirect) return finalize(ctx, ctx._redirect, env, table, version); // throw path of ctx.redirect()
    const bodyErr = requestBodyResult(err, { dev: env.dev === true, json: Boolean(match?.isApi) });
    if (bodyErr) return finalize(ctx, bodyErr, env, table, version);
    return finalize(ctx, await render500(env, table, ctx, version, err), env, table, version);
  }
}

// The path the request is routed by: the browser's path, or `info.routePath` when a front already
// resolved it (basePath removed, a rewrite).
function resolveRequestPath(env, info, url) {
  return info.routePath ?? url.pathname;
}

// i18n (nowaki.config `i18n`): the locale prefix comes off the route path, and the rest of the
// request runs with the locale as getLocale() (i18n-context.mjs) and `ctx.locale`. A default-locale
// prefix (`/en/about` without `prefixDefaultLocale`) redirects (308) to the unprefixed URL; with
// `prefixDefaultLocale`, an unprefixed page is a 404 (API and file routes still answer) and `/`
// redirects (307) to the default locale's root.
// Not async, like handleRequest: routeRequest's promise is the request's.
function localizedRequest(env, info) {
  const { url } = info;
  const routed = resolveRequestPath(env, info, url);
  // Framework endpoints (RPC, live events, boundaries) have no locale.
  if (routed.startsWith("/__nowaki/")) return routeRequest(env, info);
  const i18n = env.i18n;
  const s = splitLocale(i18n, routed);
  // sitemap.xml / robots.txt exist once, at the root.
  if (s.prefixed && (s.path === "/sitemap.xml" || s.path === "/robots.txt")) return routeRequest(env, info);
  // The browser path's part in front of the route path (basePath), or null when a rewrite changed
  // the path: no redirect then, and no alternates (they would name the internal path).
  // The base's root is `/app`, or `/app/` under trailingSlash "always".
  const prefix = routed === url.pathname ? "" : i18n.base && (url.pathname === i18n.base + routed || (routed === "/" && url.pathname === i18n.base)) ? i18n.base : null;
  if (prefix !== null && s.prefixed && s.locale === i18n.defaultLocale && !i18n.prefixDefault) {
    // The base back in front and the trailing-slash policy applied (the bare base for `/`, or
    // `<base>/` under "always"), so the redirect lands on the canonical URL in one hop.
    const loc = browserPathFor(prefix === i18n.base ? i18n : { ...i18n, base: prefix }, s.path) + url.search;
    // `/en//evil.com` must not become a protocol-relative redirect.
    if (!/^\/[/\\]/.test(loc)) return Promise.resolve({ status: 308, headers: { location: loc } });
  }
  if (prefix !== null && !s.prefixed && i18n.prefixDefault && s.path === "/") {
    return Promise.resolve({ status: 307, headers: { location: browserPathFor(prefix === i18n.base ? i18n : { ...i18n, base: prefix }, `/${i18n.defaultLocale}`) + url.search } });
  }
  const state = { locale: s.locale, i18n, path: s.path, prefixed: s.prefixed, prefix };
  // The caller's own object: one property instead of a copy of it per request.
  info.locale = s.locale;
  return runWithLocale(state, () => routeRequest(localizedEnv(env), info, state));
}

// The env of a localized request: documents get `<html lang>` from the locale (unless the page set
// one), the client's i18n settings (`data-nowaki-i18n`, for localePath / getLocale in islands) and
// hreflang alternates. One per env, made on its first localized request.
const localized = new WeakMap();
function localizedEnv(env) {
  let out = localized.get(env);
  if (!out) {
    out = Object.create(env);
    out.renderDocument = (args) => env.renderDocument({ ...args, meta: localeMeta(env, args.mod, args.meta) });
    if (typeof env.renderShell === "function") {
      out.renderShell = (args) => env.renderShell({ ...args, meta: localeMeta(env, args.mod, args.meta) });
    }
    localized.set(env, out);
  }
  return out;
}

const isObj = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const hasKeys = (o) => {
  for (const _ in o) return true;
  return false;
};

// Built once per process instead of per request: the `<html data-nowaki-i18n>` attributes per
// i18n config and locale, and the hreflang tags per env and route path (bounded, since paths come
// from requests).
const i18nAttrs = new WeakMap();
const hreflangCache = new WeakMap();
const HREFLANG_MAX = 2048;

function localeAttrs(i18n, locale) {
  let byLocale = i18nAttrs.get(i18n);
  if (!byLocale) i18nAttrs.set(i18n, (byLocale = new Map()));
  let attrs = byLocale.get(locale);
  if (!attrs) byLocale.set(locale, (attrs = Object.freeze({ "data-nowaki-i18n": clientI18n(i18n, locale) })));
  return attrs;
}

function hreflangFor(env, st) {
  let byPath = hreflangCache.get(env);
  if (!byPath) hreflangCache.set(env, (byPath = new Map()));
  let tags = byPath.get(st.path);
  if (tags === undefined) {
    tags = hreflangTags(localeAlternates(st.i18n, st.path), st.i18n.defaultLocale, {
      site: env.site,
      trailingSlash: env.trailingSlash,
      staticOutput: env.staticOutput === true,
    });
    if (byPath.size >= HREFLANG_MAX) byPath.clear();
    byPath.set(st.path, tags);
  }
  return tags;
}

function localeMeta(env, mod, meta) {
  const st = localeState();
  if (!st) return meta;
  const next = { ...meta };
  if (typeof next.lang !== "string" && typeof mod?.lang !== "string") next.lang = st.locale;
  const html = isObj(next.htmlAttrs) ? next.htmlAttrs : isObj(mod?.htmlAttrs) ? mod.htmlAttrs : null;
  const attrs = localeAttrs(st.i18n, st.locale);
  // Pages without htmlAttrs (most) get the shared frozen object, whose string document.mjs caches.
  next.htmlAttrs = html && hasKeys(html) ? { ...html, ...attrs } : attrs;
  // hreflang needs absolute URLs, so only with a site URL: one built from the request's Host
  // could end up in a shared (ISR, CDN) copy of the page.
  if (st.prefix !== null && env.site) {
    const tags = hreflangFor(env, st);
    const head = typeof next.head === "string" ? next.head : typeof mod?.head === "string" ? mod.head : "";
    next.head = head ? `${head}\n${tags}` : tags;
  }
  return next;
}

const FORBIDDEN = { status: 403, headers: { "content-type": "text/plain; charset=utf-8" }, body: "Forbidden" };

// Read request headers without going through ctx.get, which records Vary inputs for ISR.
function rawHeader(info) {
  const h = info.headers ?? info.req?.headers ?? {};
  return typeof h.get === "function" ? (n) => h.get(n) ?? undefined : (n) => h[n];
}

// `ctx.__commit(result)` (sessions) runs before the response headers are built, so a cookie it sets
// goes out. Without one the result is built synchronously: the common path adds no await. A commit
// that fails (a store error, a cookie over 4 KB) is handled here, since the promise returned from
// the handler's try block would escape its catch: the 500 page when the route table is given,
// else a plain 500. revalidate*() calls collected on the request (`ctx.__purge`) are handed over
// here too, before the response returns (server/revalidate.mjs `flushPurge`).
function finalize(ctx, result, env, table, version) {
  if (!ctx.__commit && !ctx.__purge) {
    if (ctx.__purgeClosed === false) ctx.__purgeClosed = true;
    return withCorsOnResult(env, ctx, finalizeResult(ctx, result));
  }
  return commitAndFinalize(ctx, result, env, table, version);
}

async function commitAndFinalize(ctx, result, env, table, version) {
  const commit = ctx.__commit;
  ctx.__commit = undefined;
  let out;
  if (commit) {
    try {
      await commit(result);
      out = finalizeResult(ctx, result);
    } catch (err) {
      out = finalizeResult(ctx, table ? await render500(env, table, ctx, version, err) : plainError(err, ctx));
    }
  } else {
    out = finalizeResult(ctx, result);
  }
  if (ctx.__purge) await flushPurge(ctx, out.headers);
  else if (ctx.__purgeClosed === false) ctx.__purgeClosed = true;
  return withCorsOnResult(env, ctx, out);
}

// Runs request code (an action, API route, live event) as getContext(). `__purgeClosed` is false
// until the response is built; a revalidate*() call after that (a timer the code started) takes
// the detached channel instead of a Set nobody reads. GET page renders never get here, so they
// carry neither field.
function inRequest(ctx, fn) {
  ctx.__purgeClosed = false;
  return runWithContext(ctx, fn);
}

function plainError(err, ctx) {
  logError("", err, { trace: ctx.__trace });
  return { status: 500, headers: { "content-type": "text/plain; charset=utf-8" }, body: "Internal Server Error" };
}

function finalizeResult(ctx, result) {
  if (!result) return { status: 500, headers: HTML, body: "Internal Error" };
  // The headers are fixed now while code still runs (an early-streamed loader): a session write
  // from there throws instead of being lost.
  if (result.stream) ctx.__sent = true;
  const headers = { ...(result.headers ?? {}) };
  for (const [k, v] of ctx.resHeaders) {
    if (k.toLowerCase() === "set-cookie") continue;
    if (headers[k] === undefined) headers[k] = v;
  }
  const cookies = ctx.collectSetCookies();
  if (cookies.length) headers["set-cookie"] = cookies.length === 1 ? cookies[0] : cookies;
  privateIfSetsCookie(headers);
  let status = result.status ?? ctx.resStatus ?? 200;
  if (ctx.resStatus && (result.status === undefined || result.status === 200)) {
    status = ctx.resStatus;
  }
  if (ctx.__trace) ctx.__trace.finish(headers, status);
  return { status, headers, body: result.body, stream: result.stream };
}

// A response that sets a cookie is per-user: a shared cache (CDN, an adapter host's edge) must not
// store it and replay the cookie to other visitors, whatever Cache-Control the render asked for.
export function privateIfSetsCookie(headers) {
  const keys = Object.keys(headers);
  if (!keys.some((k) => k.toLowerCase() === "set-cookie")) return headers;
  const cc = keys.find((k) => k.toLowerCase() === "cache-control");
  if (cc !== undefined && /\b(public|s-maxage)\b/i.test(String(headers[cc]))) {
    delete headers[cc];
    headers["cache-control"] = "private, no-cache";
  }
  return headers;
}

// table.middleware is in root→leaf order. A middleware runs for every request whose URL is under
// its directory, whichever route (if any) serves it: routes/admin/_middleware.ts guards
// /admin/x even when routes/[...slug].tsx is the route that matched, and the 404 under /admin.
// A route group's middleware (`group`) has no URL to match, so it runs only for the routes whose
// files are inside the group's directory, and not for 404s.
async function runMiddleware(env, table, ctx, version, path, match) {
  for (const entry of table.middleware ?? []) {
    if (entry.group ? !(match && groupMiddleware(table, match.file).has(entry)) : !underPrefix(path, entry.prefix)) continue;
    const mod = await env.importModule(entry.file, version);
    const fn = mod.default;
    if (typeof fn !== "function") {
      // The old alias, removed in 0.20.0: an error, not a middleware that silently stops running.
      if (mod.middleware !== undefined) {
        throw new Error(`${entry.file}: \`export const middleware\` is no longer read (removed in 0.20.0). Use \`export default\`.`);
      }
      continue;
    }
    const tok = ctx.__trace?.begin("mw", `middleware ${entry.prefix || "/"}`);
    let out;
    try {
      out = await fn(ctx);
    } finally {
      ctx.__trace?.end(tok);
    }
    const res = toResult(out);
    if (res) return res;
  }
  return null;
}

async function handleApi(mod, ctx, fileExt) {
  const fn = pickMethodHandler(mod, ctx.method);
  if (!fn) {
    return { status: 405, headers: JSON_CT, body: JSON.stringify({ error: "Method Not Allowed" }) };
  }
  const out = await fn(ctx);
  const res = toResult(out);
  if (res) return res;
  // File routes (feed.xml.ts, og/[card].png.ts): a string or bytes is the file itself, typed by
  // the route's extension. Objects are still JSON.
  if (fileExt && (typeof out === "string" || out instanceof Uint8Array || out instanceof ArrayBuffer)) {
    return {
      status: 200,
      headers: { "content-type": contentTypeForExt(fileExt) },
      body: out instanceof ArrayBuffer ? new Uint8Array(out) : out,
    };
  }
  // A plain `{ status, headers, body }` object: a string body is sent as-is, anything else as JSON.
  if (out && typeof out === "object" && ("body" in out || "status" in out)) {
    return {
      status: out.status ?? 200,
      headers: { ...JSON_CT, ...(out.headers ?? {}) },
      body: typeof out.body === "string" ? out.body : JSON.stringify(out.body ?? null),
    };
  }
  return { status: 200, headers: JSON_CT, body: JSON.stringify(out ?? null) };
}

// Kept in step with nowaki-core `public::content_type` (the same types a file in public/ gets).
const EXT_TYPES = {
  html: "text/html; charset=utf-8", htm: "text/html; charset=utf-8", css: "text/css; charset=utf-8",
  js: "text/javascript; charset=utf-8", mjs: "text/javascript; charset=utf-8", json: "application/json",
  map: "application/json", webmanifest: "application/manifest+json", txt: "text/plain; charset=utf-8",
  xml: "application/xml", rss: "application/rss+xml", atom: "application/atom+xml", csv: "text/csv; charset=utf-8",
  md: "text/markdown; charset=utf-8", svg: "image/svg+xml", png: "image/png", jpg: "image/jpeg",
  jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", avif: "image/avif", ico: "image/x-icon",
  pdf: "application/pdf", wasm: "application/wasm", ics: "text/calendar; charset=utf-8",
};
function contentTypeForExt(ext) {
  return EXT_TYPES[ext.slice(1).toLowerCase()] ?? "application/octet-stream";
}

// The request's method export (`GET`, `POST`, ...), else the default export. Lowercase method
// exports (`export function get`) were an undocumented alias, removed in 0.20.0: a module with one
// fails every request with an error naming the export, instead of answering 405 or falling
// through to `default`. Checked once per module.
const API_METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const checkedApiModules = new WeakSet();
function pickMethodHandler(mod, method) {
  if (!checkedApiModules.has(mod)) {
    const lower = API_METHODS.find((m) => typeof mod[m.toLowerCase()] === "function");
    if (lower) {
      throw new Error(`API route exports \`${lower.toLowerCase()}\`: method exports are uppercase (\`${lower}\`). The lowercase alias was removed in 0.20.0.`);
    }
    checkedApiModules.add(mod);
  }
  const named = mod[method];
  if (typeof named === "function") return named;
  if (typeof mod.default === "function") return mod.default;
  return null;
}

async function renderRoute(env, table, match, mod, ctx, version, path) {
  await env.ensureIslands(version);
  const Page = mod.default;
  if (typeof Page !== "function") {
    throw new Error(`Route does not default-export a component: ${ctx.url.pathname}`);
  }
  const slots = resolveSlots(table, match.file, path);
  const slotFiles = slots ? renderedSlotFiles(slots) : undefined;
  // `streaming = "early"`: the shell goes out before any loader runs (TTFB doesn't wait for data).
  // The trade-off: once it's sent, the status and headers are fixed, so `meta` only sees the static
  // exports, and a loader redirect or error is handled inside the stream (see earlyDocument).
  if (mod.streaming === "early" && typeof env.renderShell === "function") {
    const meta = await documentMeta(env, table, match.file, mod, version, ctx, undefined, undefined, slotFiles);
    const { head, tail } = env.renderShell({ mod, meta });
    const revalidate = isrSeconds(mod);
    return {
      status: 200,
      // The loaders run after the headers are sent, so what the page reads from the request is
      // unknown here: never mark it shareable (a CDN could serve one visitor's page to another).
      headers: revalidate ? { ...HTML, "cache-control": "private, no-cache" } : HTML,
      stream: earlyDocument(head, tail, {
        node: async () => {
          const n = await routeNode(env, table, match, mod, ctx, version, slots);
          if (ctx._redirect) throw ctx._redirect; // `return ctx.redirect(…)` from a loader
          return n;
        },
        onError: (err) => earlyError(env, table, ctx, version, err, match.file),
      }),
    };
  }
  const tr = ctx.__trace;
  let data;
  if (mod.loader) {
    const tok = tr?.begin("loader", "loader");
    try {
      data = await mod.loader(ctx);
    } finally {
      tr?.end(tok);
    }
    // `return ctx.redirect(…)` / json() / html() / text() or a Response answers the request
    // instead of the page; it never reaches the page as `data` (PageProps leaves it out).
    const res = toResult(data);
    if (res) return res;
  }
  const tok = tr?.begin("render", "render");
  // try / finally adds no frame, so an untraced render pays nothing for it.
  try {
    // The layouts' loaders run first (the node is built, not rendered yet), so a layout's meta()
    // gets its loader's data.
    const layoutData = [];
    const node = await wrapLayouts(env, table, match.file, h(Page, { data, actionData: ctx.actionData, params: ctx.params, url: ctx.url }), ctx, version, slots, layoutData);
    const meta = await documentMeta(env, table, match.file, mod, version, ctx, data, layoutData, slotFiles);

    // With a shared Cache-Control, CDNs do ISR as-is. The `nowaki start` Rust front
    // reads x-nowaki-revalidate and caches in memory.
    const revalidate = isrSeconds(mod);

    // `streaming = true`: the shell goes out once the loaders have run, then the body streams
    // (only in envs with env.renderShell).
    if (mod.streaming === true && typeof env.renderShell === "function") {
      const { head, tail } = env.renderShell({ mod, meta });
      const bodyStream = await renderToReadableStream(node);
      // The loaders have run (above), so the request inputs they read are known.
      const headers = revalidate ? { ...HTML, ...sharedCacheHeaders(revalidate, ctx.__vary()) } : HTML;
      // `nowaki start` doesn't store a streamed page (no x-nowaki-revalidate), but a CDN does.
      if (revalidate && env.cacheTagHeader) cacheTags(env, mod, match.file, ctx, data, headers);
      return {
        status: 200,
        headers,
        stream: streamedDocument(head, bodyStream, tail),
      };
    }

    const body = await renderToStringAsync(node);
    let headers = HTML;
    if (revalidate) {
      // start.rs folds Vary into the cache key, preventing cross-user leaks and query floods.
      const vary = ctx.__vary();
      headers = {
        ...HTML,
        ...sharedCacheHeaders(revalidate, vary),
        "x-nowaki-revalidate": String(revalidate),
        "x-nowaki-vary": vary.headers.join(","),
        "x-nowaki-vary-query": vary.query ? "1" : "0",
      };
      if (mod.tags !== undefined && env.isrStore) {
        const tags = routeTags(mod, match.file, ctx, data);
        if (tags) headers[TAGS_HEADER] = tags.encoded;
      }
      if (env.cacheTagHeader) cacheTags(env, mod, match.file, ctx, data, headers);
    }
    // A slot that intercepts URLs needs the client router: the page ships the runtime without islands.
    const doc = slots && slots.some((l) => l?.some((s) => s.slot.intercepts?.some((i) => i.segments))) ? { ...meta, router: true } : meta;
    return { status: 200, headers, body: env.renderDocument({ mod, body, meta: doc }) };
  } finally {
    tr?.end(tok);
  }
}

// `export const tags`: a static array is validated and encoded once per module; a function of
// `{ params, data }` runs on each render. Only ISR renders of pages with tags get here.
const staticTags = new WeakMap();
function routeTags(mod, file, ctx, data) {
  const t = mod.tags;
  if (typeof t === "function") {
    let list;
    try {
      list = t({ params: ctx.params, data });
    } catch (err) {
      logError(`${file}: tags() failed:`, err, { trace: ctx.__trace });
      return null;
    }
    const ok = encodeTags(list, file);
    return ok && { list: ok, encoded: encodeEntries(ok) };
  }
  let v = staticTags.get(mod);
  if (v === undefined) {
    const ok = encodeTags(t, file);
    staticTags.set(mod, (v = ok && { list: ok, encoded: encodeEntries(ok) }));
  }
  return v;
}

// The adapter's CDN tag header (env.cacheTagHeader): the route's tags plus the page's own browser
// path, so revalidatePath() can map to a purge by tag.
function cacheTags(env, mod, file, ctx, data, headers) {
  const tags = mod.tags !== undefined ? routeTags(mod, file, ctx, data) : null;
  const entries = tags ? tags.list.map((t) => `t:${t}`) : [];
  entries.push(`p:${ctx.url.pathname}`);
  const extra = env.cacheTagHeader(entries);
  if (extra) Object.assign(headers, extra);
}

function isrSeconds(mod) {
  const r = Number(mod?.revalidate);
  return Number.isFinite(r) && r > 0 ? Math.floor(r) : null;
}

function swr(seconds) {
  return `public, s-maxage=${seconds}, stale-while-revalidate`;
}

// Cache headers an ISR page sends to browsers and CDNs. `vary` is what the render read from the
// request (ctx.__vary()). x-nowaki-vary only reaches the `nowaki start` cache, so a CDN in front
// (or the edge of an adapter's host) needs the standard headers:
// - cookie / authorization / the whole request ("*"): the page is per-user. `private`, never
//   shared; some CDNs ignore `Vary: Cookie`, so Vary alone isn't enough.
// - other headers (accept-language, …): shareable, with `Vary` naming them.
// - the query string needs nothing: it is part of the URL every cache keys by.
const PER_USER = new Set(["*", "cookie", "authorization"]);
export function sharedCacheHeaders(revalidate, vary) {
  const read = vary?.headers ?? [];
  if (read.some((h) => PER_USER.has(h))) return { "cache-control": "private, no-cache" };
  const out = { "cache-control": swr(revalidate) };
  if (read.length) out.vary = read.join(", ");
  return out;
}

// The client router fetches this once at startup. Error boundaries receive the message and reset
// through the data-nowaki-error / data-nowaki-reset slots.
async function renderBoundaries(env, table, version) {
  await env.ensureIslands(version);
  const renderOne = async (entry, props) => {
    try {
      const mod = await env.importModule(entry.file, version);
      if (typeof mod.default !== "function") return null;
      const html = await renderToStringAsync(h(mod.default, props));
      // The client matches boundaries by URL, so route groups are left out of the prefix.
      if (entry.urlPrefix === undefined || entry.urlPrefix === entry.prefix) return { prefix: entry.prefix, html };
      return { prefix: entry.urlPrefix, html, routes: groupRoutes(table, entry.prefix) };
    } catch {
      return null; // a failing boundary must not break everything
    }
  };
  const loading = (
    await Promise.all((table.loadingBoundaries ?? []).map((e) => renderOne(e, {})))
  ).filter(Boolean);
  const error = (
    await Promise.all(
      (table.errorBoundaries ?? []).map((e) =>
        renderOne(e, { error: { message: "" }, reset: () => {} }),
      ),
    )
  ).filter(Boolean);
  // Under NOWAKI_CSP the router shows this HTML in its own document, so the render's marker goes
  // along: the router gives the tags carrying it (nonce() in a boundary) that document's nonce.
  // It only names this response's tags; no other render ever uses it.
  const marker = nonce();
  return { status: 200, headers: JSON_CT, body: JSON.stringify(marker ? { loading, error, nonce: marker } : { loading, error }) };
}

// Which URLs a route group's boundary (in directory `prefix`) is for, as the client router reads
// it (router-core.js matchBoundary): the URL patterns of the routes inside the group, and, marked
// "!", those of routes outside it that can serve some of the same URLs, in matching order. The
// first pattern a URL matches decides. Routes that never compete with the group's aren't listed.
function groupRoutes(table, prefix) {
  const routes = table.routes ?? [];
  const mine = routes.filter((r) => routeUnderPrefix(r, prefix));
  const out = [];
  for (const r of routes) {
    if (mine.includes(r)) out.push(segmentsPattern(r.segments));
    else if (mine.some((m) => segmentsOverlap(m.segments, r.segments))) out.push("!" + segmentsPattern(r.segments));
  }
  return out;
}

// A route's URL pattern as written ("/blog/[slug]", "/files/[...path]").
function segmentsPattern(segments) {
  return "/" + segments.map((s) => (s.lit !== undefined ? s.lit : s.rest ? `[...${s.param}]` : `[${s.param}]${s.suffix ?? ""}`)).join("/");
}

// Can one URL match both segment lists?
function segmentsOverlap(a, b) {
  for (let i = 0; ; i++) {
    const x = a[i];
    const y = b[i];
    // A catch-all needs one segment or more, so one list ending first means no common URL.
    if (!x || !y) return !x && !y;
    if (x.rest || y.rest) return true;
    if (x.lit !== undefined && y.lit !== undefined) {
      if (x.lit !== y.lit) return false;
    } else if (x.lit !== undefined || y.lit !== undefined) {
      const lit = x.lit ?? y.lit;
      const suffix = (x.lit !== undefined ? y : x).suffix;
      if (suffix && (lit.length <= suffix.length || !lit.endsWith(suffix))) return false;
    } else if (x.suffix && y.suffix && !x.suffix.endsWith(y.suffix) && !y.suffix.endsWith(x.suffix)) {
      return false;
    }
  }
}

// A page's document metadata (title, head, lang, <html> / <body> attributes) from its layouts and
// its own exports, the same on every server. `data` is the page loader's, `layoutData[i]` the
// loader data of the i-th layout in the chain (both undefined for `streaming = "early"` and the
// 404 / 500 pages, whose meta resolves before any loader runs). Steps, in order: meta (layouts,
// then the page), route CSS, SEO tags, page scripts, fonts, document attributes.
async function documentMeta(env, table, file, mod, version, ctx, data, layoutData, slotFiles) {
  const layers = await layoutLayers(env, table, file, version, ctx, layoutData);
  const page = await pageLayer(mod, { data, params: ctx.params, url: ctx.url }, file);
  const meta = await withRouteCss(env, file, mod, version, withLayouts(page, layers), slotFiles);
  const seo = withSeo(env, ctx, mod, meta, page, layers);
  return withDocAttrs(withFonts(env, await withScripts(env, table, file, mod, version, seo, slotFiles)), page, layers);
}

// One module's metadata (a page's or a layout's): `meta` (the object, or what meta() returned)
// and the static exports. Within a module `meta.title` / `head` / `lang` win over the `title` /
// `head` / `lang` exports; for `htmlAttrs` / `bodyAttrs` the export merges first, then meta's.
function layer(mod, dyn) {
  const str = (v) => (typeof v === "string" ? v : undefined);
  const m = isObj(dyn) ? dyn : undefined;
  return {
    seo: m,
    title: str(m?.title) ?? str(mod.title),
    head: str(m?.head) ?? str(mod.head),
    lang: str(m?.lang) ?? str(mod.lang),
    htmlAttrs: [mod.htmlAttrs, m?.htmlAttrs],
    bodyAttrs: [mod.bodyAttrs, m?.bodyAttrs],
  };
}

// A module whose `meta` isn't a function has the same layer on every request: built once.
const staticLayers = new WeakMap();
function staticLayer(mod) {
  let l = staticLayers.get(mod);
  if (!l) staticLayers.set(mod, (l = Object.freeze(layer(mod, isObj(mod.meta) ? mod.meta : undefined))));
  return l;
}

// A page's or layout's meta(), given `{ data, params, url }`. One that throws counts as returning
// nothing (logged): the page still renders.
async function callMeta(mod, info, file) {
  try {
    return await mod.meta(info);
  } catch (err) {
    logError(`${file ?? info.url.pathname}: meta() failed:`, err);
    return undefined;
  }
}

async function pageLayer(mod, info, file) {
  return typeof mod.meta === "function" ? layer(mod, await callMeta(mod, info, file)) : staticLayer(mod);
}

// The layers of a file's layouts, root first. A layout's meta() gets its own loader's data.
const NO_LAYERS = Object.freeze([]);
async function layoutLayers(env, table, file, version, ctx, layoutData) {
  const chain = file ? layoutChain(table, file) : NO_LAYERS;
  if (chain.length === 0) return NO_LAYERS;
  const out = [];
  for (let i = 0; i < chain.length; i++) {
    const l = await env.importModule(chain[i], version);
    if (!l) continue;
    out.push(typeof l.meta === "function" ? layer(l, await callMeta(l, { data: layoutData?.[i], params: ctx.params, url: ctx.url }, chain[i])) : staticLayer(l));
  }
  return out;
}

// The document's `title` and `lang`: the page's, else the nearest layout's that sets one (leaf →
// root). `head` and the attributes combine in withSeo / withDocAttrs.
function withLayouts(page, layers) {
  let title = page.title;
  let lang = page.lang;
  for (let i = layers.length - 1; i >= 0 && (title === undefined || lang === undefined); i--) {
    title ??= layers[i].title;
    lang ??= layers[i].lang;
  }
  return { title, head: page.head, lang };
}

// The typed meta's head tags (seo.mjs), from the layers' meta merged root first and the page's
// last (later values win; `openGraph` / `twitter` merge one level deep, so site-wide defaults like
// openGraph.siteName stay). They go after the route CSS and before the page's own `head`, followed
// by the layouts' `head` strings (root first).
function withSeo(env, ctx, mod, meta, page, layers) {
  const seos = [];
  const layoutHeads = [];
  for (const l of layers) {
    if (l.seo) seos.push(l.seo);
    if (l.head) layoutHeads.push(l.head);
  }
  if (page.seo) seos.push(page.seo);
  if (seos.length === 0 && layoutHeads.length === 0) return meta;
  const opts = { title: meta.title, pathname: ctx.url.pathname, origin: ctx.url.origin, site: env.site, trailingSlash: env.trailingSlash, staticOutput: env.staticOutput === true };
  const tags = [seos.length ? seoTags(mergeMeta(...seos), opts) : "", ...layoutHeads].filter(Boolean).join("\n");
  if (!tags) return meta;
  const head = typeof meta.head === "string" ? meta.head : "";
  const lead = head.match(/^(?:<link rel="stylesheet"[^>]*>\n?)*/)?.[0] ?? "";
  const sep = lead && !lead.endsWith("\n") ? "\n" : "";
  return { ...meta, head: `${lead}${sep}${tags}${head.length > lead.length ? `\n${head.slice(lead.length)}` : ""}` };
}

// Page scripts (`export const scripts`) of the layouts (root first) and the route, as module
// <script> tags with preloads for their chunks, at the end of the page's head region so the
// stylesheets come first and the SPA router can load them on navigation. `env.routeScripts(file,
// mod, version)` returns [{ src, preload }] (the build's manifest, or the dev server's URLs).
// `slotFiles`: the parallel-route slot files the page renders, after the page.
async function withScripts(env, table, file, mod, version, meta, slotFiles) {
  if (typeof env.routeScripts !== "function" || !file) return meta;
  const esc = (h) => String(h).replace(/[&"<>]/g, (c) => `&#${c.charCodeAt(0)};`);
  const seen = new Set();
  const tags = [];
  const files = [...layoutChain(table, file), file];
  if (slotFiles) files.push(...slotFiles);
  for (const f of files) {
    const m = f === file ? mod : await env.importModule(f, version);
    for (const s of (await env.routeScripts(f, m, version)) ?? []) {
      if (!s?.src || seen.has(s.src)) continue;
      seen.add(s.src);
      for (const p of s.preload ?? []) {
        if (seen.has(p)) continue;
        seen.add(p);
        tags.push(`<link rel="modulepreload" href="${esc(p)}" />`);
      }
      tags.push(`<script${nonceAttr()} type="module" src="${esc(s.src)}" data-nowaki-script></script>`);
    }
  }
  if (tags.length === 0) return meta;
  const own = typeof meta?.head === "string" ? meta.head : typeof mod?.head === "string" ? mod.head : "";
  return { ...(meta ?? {}), head: own ? `${own}\n${tags.join("\n")}` : tags.join("\n") };
}

// Self-hosted fonts (`fonts` in nowaki.config, built by fonts.rs): preloads for the faces marked
// for it and the stylesheet, first in every page's head. `env.fonts` is `{ css, preload }`.
function withFonts(env, meta) {
  const f = env.fonts;
  if (!f?.css) return meta;
  const esc = (h) => String(h).replace(/[&"<>]/g, (c) => `&#${c.charCodeAt(0)};`);
  const links = [
    ...(f.preload ?? []).map((p) => `<link rel="preload" href="${esc(p.href)}" as="font" type="${esc(p.type)}" crossorigin />`),
    `<link rel="stylesheet" href="${esc(f.css)}" />`,
  ].join("\n");
  const head = typeof meta?.head === "string" ? meta.head : "";
  return { ...(meta ?? {}), head: head ? `${links}\n${head}` : links };
}

// `htmlAttrs` / `bodyAttrs`, merged into one object each (document.mjs `mergeAttrs`): the layouts
// (root first), then the page; within each, the export, then meta's.
function withDocAttrs(meta, page, layers) {
  const merged = (key) => mergeAttrs(...layers.flatMap((l) => l[key]), ...page[key]);
  return { ...meta, htmlAttrs: merged("htmlAttrs"), bodyAttrs: merged("bodyAttrs") };
}

// The page wrapped in its layouts, with every loader run (route first, then layouts leaf → root).
async function routeNode(env, table, match, mod, ctx, version, slots) {
  const data = mod.loader ? await mod.loader(ctx) : undefined;
  return wrapLayouts(env, table, match.file, h(mod.default, { data, actionData: ctx.actionData, params: ctx.params, url: ctx.url }), ctx, version, slots);
}

const NO_SLOTS = Object.freeze({});

// Wraps the page node in the file's layouts, leaf → root, running each layout's loader in turn.
// `slots` (resolveSlots, aligned with the layout chain) holds what each layout's @slots render;
// a layout's slots render (their loaders run) just before its own loader.
// `layoutData`, when given, gets each layout's loader data at its index in the chain.
async function wrapLayouts(env, table, file, node, ctx, version, slots, layoutData) {
  const layouts = layoutChain(table, file);
  for (let i = layouts.length - 1; i >= 0; i--) {
    const lmod = await env.importModule(layouts[i], version);
    const Layout = lmod.default;
    if (typeof Layout !== "function") continue;
    const slotNodes = slots?.[i] ? await renderSlots(env, slots[i], ctx, version) : NO_SLOTS;
    const ldata = lmod.loader ? await lmod.loader(ctx) : undefined;
    if (layoutData) layoutData[i] = ldata;
    node = h(Layout, { data: ldata, params: ctx.params, url: ctx.url, slots: slotNodes, children: node });
  }
  return node;
}

// One layout's slots: name → its node wrapped in <nowaki-slot name>, or null when the slot has
// nothing to render (no matching file and no default). Loaders of sibling slots run together.
// A slot with intercepting files always gets its wrapper (empty when it renders nothing): the
// client router swaps fragments into it, and its attributes tell the router which URLs to ask for.
async function renderSlots(env, resolved, ctx, version) {
  const out = {};
  await Promise.all(
    resolved.map(async ({ slot, hit }) => {
      const name = slot.name;
      const attrs = slot.intercepts?.length ? interceptAttrs(slot) : null;
      out[name] = attrs ? h("nowaki-slot", attrs) : null;
      if (!hit) return;
      const smod = await env.importModule(hit.file, version);
      const Slot = smod.default;
      if (typeof Slot !== "function") return;
      // A slot route has its own params (its URL pattern); a default sees the page's.
      const sctx = hit.params ? slotContext(ctx, hit.params) : ctx;
      const data = smod.loader ? await smod.loader(sctx) : undefined;
      out[name] = h("nowaki-slot", attrs ?? { name, style: "display:contents" }, h(Slot, { data, params: sctx.params, url: ctx.url }));
    }),
  );
  return out;
}

// The opaque id the router sends back in x-nowaki-intercept: the slot's directory, ASCII-safe.
const slotId = (slot) => encodeURI(`${slot.ownerDir}/@${slot.name}`);

// The wrapper attributes of a slot with intercepting files: its id, and the URL patterns they
// take over as the browser sees them (basePath and the request's locale prefix in front), so the
// client matches location paths as they are. Once per slot and prefix.
const slotAttrs = new WeakMap();
function interceptAttrs(slot) {
  const st = localeState();
  const prefix = basePath() + (st && (st.locale !== st.i18n.defaultLocale || st.i18n.prefixDefault) ? `/${st.locale}` : "");
  let byPrefix = slotAttrs.get(slot);
  if (!byPrefix) slotAttrs.set(slot, (byPrefix = new Map()));
  let attrs = byPrefix.get(prefix);
  if (attrs === undefined) {
    const patterns = slot.intercepts.filter((i) => i.pattern).map((i) => prefix + i.pattern);
    attrs = patterns.length
      ? { name: slot.name, style: "display:contents", "data-nowaki-slot": slotId(slot), "data-nowaki-intercepts": JSON.stringify(patterns) }
      : null;
    byPrefix.set(prefix, attrs);
  }
  return attrs;
}

// Slots with a servable intercepting file by id, or null when there are none: once per table.
const intercepting = new WeakMap();
function interceptIndex(table) {
  let index = intercepting.get(table);
  if (index === undefined) {
    const slots = table.slots.filter((s) => s.intercepts?.some((i) => i.segments));
    index = slots.length ? new Map(slots.map((s) => [slotId(s), s])) : null;
    intercepting.set(table, index);
  }
  return index;
}

// A full page at a URL some slot intercepts differs from the fragment the router gets there, so
// caches keep them apart.
function varyIntercept(index, path, result) {
  const parts = pathParts(path);
  let hit = false;
  for (const slot of index.values()) if ((hit = matchIntercept(slot, parts) !== null)) break;
  if (!hit) return result;
  const headers = { ...(result.headers ?? {}) };
  const key = Object.keys(headers).find((k) => k.toLowerCase() === "vary");
  headers[key ?? "vary"] = key ? `${headers[key]}, X-Nowaki-Intercept` : "X-Nowaki-Intercept";
  return { ...result, headers };
}

// The fragment an intercepting file renders for the client router: the slot's new content after
// a <template data-nowaki-head> holding the file's stylesheets and page scripts. Never cached
// (`private, no-store`; the `nowaki start` ISR cache skips requests with x-nowaki-intercept), and
// x-nowaki-slot tells the router it got a fragment. null when nothing in the slot intercepts the
// path: the request then renders the full page.
async function renderIntercept(env, slot, ctx, version, path) {
  const hit = slot ? matchIntercept(slot, pathParts(path)) : null;
  if (!hit) return null;
  const mod = await env.importModule(hit.file, version);
  if (typeof mod.default !== "function") return null;
  await env.ensureIslands(version);
  const data = mod.loader ? await mod.loader(slotContext(ctx, hit.params)) : undefined;
  const body = await renderToStringAsync(h(mod.default, { data, params: hit.params, url: ctx.url }));
  const esc = (v) => String(v).replace(/[&"<>]/g, (c) => `&#${c.charCodeAt(0)};`);
  const tags = [];
  for (const href of (typeof env.routeCss === "function" ? await env.routeCss(hit.file, version) : null) ?? []) {
    tags.push(`<link rel="stylesheet" href="${esc(href)}" />`);
  }
  for (const s of (typeof env.routeScripts === "function" ? await env.routeScripts(hit.file, mod, version) : null) ?? []) {
    if (!s?.src) continue;
    for (const p of s.preload ?? []) tags.push(`<link rel="modulepreload" href="${esc(p)}" />`);
    tags.push(`<script${nonceAttr()} type="module" src="${esc(s.src)}" data-nowaki-script></script>`);
  }
  return {
    status: 200,
    headers: { ...HTML, "cache-control": "private, no-store", vary: "X-Nowaki-Intercept", "x-nowaki-slot": slot.name },
    body: `<template data-nowaki-head>${tags.join("")}</template>${body}`,
  };
}

// The request's context with other params. Everything else (writes included) goes to ctx itself.
function slotContext(ctx, params) {
  return new Proxy(ctx, { get: (target, prop) => (prop === "params" ? params : target[prop]) });
}

// What every @slot owned by a layout in the file's chain renders for this request path, as an
// array aligned with layoutChain (null where a layout owns no slots): [{ name, hit }] with hit
// from matchSlot. null when no layout in the chain owns a slot. An app without slots pays the one
// length check.
function resolveSlots(table, file, path) {
  if (!table.slots?.length) return null;
  const owners = slotOwners(table, file);
  if (!owners) return null;
  const parts = pathParts(path);
  return owners.map((slots) => slots && slots.map((slot) => ({ slot, hit: matchSlot(slot, parts) })));
}

function renderedSlotFiles(slots) {
  const files = [];
  for (const layout of slots) for (const s of layout ?? []) if (s.hit) files.push(s.hit.file);
  return files.length ? files : undefined;
}

// The slots of each layout in a file's chain (aligned with layoutChain, null for a layout without
// any), or null when none has slots: once per route table and file, like layoutChain. A slot
// belongs to the _layout in the directory holding its @name directory.
const slotChains = new WeakMap();
function slotOwners(table, file) {
  let byFile = slotChains.get(table);
  if (!byFile) slotChains.set(table, (byFile = new Map()));
  let owners = byFile.get(file);
  if (owners === undefined) {
    const prefixOf = new Map((table.layouts ?? []).map((l) => [l.file, l.prefix]));
    const chain = layoutChain(table, file).map((lf) => {
      const own = table.slots.filter((s) => s.ownerDir === prefixOf.get(lf));
      return own.length ? own : null;
    });
    owners = chain.some(Boolean) ? chain : null;
    byFile.set(file, owners);
  }
  return owners;
}

// After an early shell, a redirect becomes a client-side `location.replace`, and an error renders
// the nearest error boundary (`error.tsx`) in place of the page. The message is shown only in dev.
async function earlyError(env, table, ctx, version, err, file) {
  const to = ctx._redirect?.headers?.location;
  if (to) {
    // A `Location: javascript:…` header is inert, but `location.replace("javascript:…")` runs it:
    // only http(s) targets are followed (anything else goes to the site root).
    let target = `${basePath()}/`;
    try {
      if (/^https?:$/.test(new URL(String(to), ctx.url).protocol)) target = String(to);
    } catch {
      // unparsable: the root
    }
    const url = JSON.stringify(target).replace(/</g, "\\u003c");
    return `<script${nonceAttr()}>location.replace(${url})</script>`;
  }
  logError("", err, { trace: ctx.__trace });
  const route = routeOf(table, file);
  const boundary = (table.errorBoundaries ?? [])
    .filter((b) => (route ? routeUnderPrefix(route, b.prefix) : underPrefix(ctx.url.pathname, b.urlPrefix ?? b.prefix)))
    .sort((a, b) => prefixDepth(b.prefix) - prefixDepth(a.prefix))[0];
  if (boundary) {
    try {
      const bmod = await env.importModule(boundary.file, version);
      if (typeof bmod.default === "function") {
        const message = env.dev ? String(err?.message ?? err) : "";
        return await renderToStringAsync(h(bmod.default, { error: { message }, reset: () => {} }));
      }
    } catch {
      // fall through to the generic message
    }
  }
  return "<p>Something went wrong.</p>";
}

function earlyDocument(head, tail, { node, onError }) {
  const enc = new TextEncoder();
  return new ReadableStream({
    async start(controller) {
      controller.enqueue(enc.encode(head));
      try {
        const reader = (await renderToReadableStream(await node())).getReader();
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          controller.enqueue(typeof value === "string" ? enc.encode(value) : value);
        }
      } catch (err) {
        controller.enqueue(enc.encode(await onError(err)));
      }
      controller.enqueue(enc.encode(tail));
      controller.close();
    },
  });
}

function streamedDocument(head, bodyStream, tail) {
  const enc = new TextEncoder();
  const reader = bodyStream.getReader();
  return new ReadableStream({
    async start(controller) {
      controller.enqueue(enc.encode(head));
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        controller.enqueue(typeof value === "string" ? enc.encode(value) : value);
      }
      controller.enqueue(enc.encode(tail));
      controller.close();
    },
  });
}

async function render404(env, table, ctx, version) {
  ctx.resStatus = 404;
  if (table.notFound) {
    const mod = await env.importModule(table.notFound, version);
    if (typeof mod.default === "function") {
      await env.ensureIslands(version);
      const body = await renderToStringAsync(h(mod.default, { url: ctx.url }));
      const meta = await documentMeta(env, table, table.notFound, mod, version, ctx);
      return { status: 404, headers: HTML, body: env.renderDocument({ mod, body, meta }) };
    }
  }
  return { status: 404, headers: HTML, body: "<h1>404 Not Found</h1>" };
}

async function render500(env, table, ctx, version, err) {
  // Always on record: with a custom _500 page, the built-in renderError (which logs) never runs.
  if (typeof env.onError === "function") env.onError(err, ctx);
  else logError(`${ctx.method ?? "GET"} ${ctx.url?.pathname ?? ""}:`, err, { trace: ctx.__trace });
  if (table.errorRoute && !ctx._inErrorPage) {
    try {
      ctx._inErrorPage = true;
      const mod = await env.importModule(table.errorRoute, version);
      if (typeof mod.default === "function") {
        await env.ensureIslands(version);
        // Production pages get no error text: a message can name files, queries or secrets (it is
        // logged above). Dev keeps the stack.
        const message = env.dev ? String(err?.stack ?? err) : "";
        const body = await renderToStringAsync(h(mod.default, { error: { message }, url: ctx.url }));
        const meta = await documentMeta(env, table, table.errorRoute, mod, version, ctx);
        return { status: 500, headers: HTML, body: env.renderDocument({ mod, body, meta }) };
      }
    } catch {
      // if the user's 500 page itself throws, fall back to the built-in one below
    }
  }
  return env.renderError(err);
}

// Returns in root→leaf order. A page asks for it several times per request (layouts, SEO, page
// scripts, document attributes), so it is computed once per route table and file. A rescan in dev
// makes a new table, which starts a new cache.
const chains = new WeakMap();
function layoutChain(table, file) {
  let byFile = chains.get(table);
  if (!byFile) chains.set(table, (byFile = new Map()));
  let chain = byFile.get(file);
  if (!chain) {
    const route = routeOf(table, file);
    chain = [];
    for (const entry of table.layouts ?? []) {
      // A file that is not a route (the 404 page) gets only the root layouts.
      if (route ? routeUnderPrefix(route, entry.prefix) : !entry.prefix) chain.push(entry.file);
    }
    byFile.set(file, chain);
  }
  return chain;
}

// The group middleware entries whose directory contains a route file, once per route table and
// file like layoutChain. Only asked for when a group has middleware.
const groupMw = new WeakMap();
function groupMiddleware(table, file) {
  let byFile = groupMw.get(table);
  if (!byFile) groupMw.set(table, (byFile = new Map()));
  let set = byFile.get(file);
  if (!set) {
    const route = routeOf(table, file);
    set = new Set((table.middleware ?? []).filter((m) => m.group && route && routeUnderPrefix(route, m.prefix)));
    byFile.set(file, set);
  }
  return set;
}

// A route's pattern ("/blog/[slug]") by file, for its span name; once per route table and file.
const routeNames = new WeakMap();
function routeName(table, file) {
  let byFile = routeNames.get(table);
  if (!byFile) routeNames.set(table, (byFile = new Map()));
  let name = byFile.get(file);
  if (name === undefined) {
    const route = routeOf(table, file);
    name = route ? segmentsPattern(route.segments) : null;
    byFile.set(file, name);
  }
  return name;
}

function routeOf(table, file) {
  return file === undefined ? undefined : (table.routes ?? []).find((x) => x.file === file);
}

// Returning null means the value is treated as data.
function toResult(out) {
  if (out == null) return null;
  if (typeof Response !== "undefined" && out instanceof Response) {
    return responseToResult(out);
  }
  if (out && out.__nowakiResult) return out; // ctx.redirect() / json() / html() / text()
  return null;
}

function responseToResult(res) {
  const headers = {};
  for (const [k, v] of res.headers) headers[k] = v;
  return { status: res.status, headers, stream: res.body, body: undefined, _response: res };
}

// Stylesheets for the CSS the route (and its layouts) imports: `env.routeCss(file, version)`
// returns their URLs (the build's `routeCss`, or the dev server's). They go first in the page's
// head, so `head` / `meta` styles still win, and the SPA router swaps them with the head.
// `slotFiles`: the parallel-route slot files the page renders; their stylesheets follow the page's.
async function withRouteCss(env, file, mod, version, meta, slotFiles) {
  let hrefs = typeof env.routeCss === "function" && file ? await env.routeCss(file, version) : null;
  if (slotFiles && typeof env.routeCss === "function") {
    const all = Array.isArray(hrefs) ? [...hrefs] : [];
    for (const f of slotFiles) {
      for (const href of (await env.routeCss(f, version)) ?? []) if (!all.includes(href)) all.push(href);
    }
    hrefs = all;
  }
  if (!Array.isArray(hrefs) || hrefs.length === 0) return meta;
  const links = hrefs.map((h) => `<link rel="stylesheet" href="${String(h).replace(/[&"<>]/g, (c) => `&#${c.charCodeAt(0)};`)}" />`).join("\n");
  const own = typeof meta?.head === "string" ? meta.head : typeof mod?.head === "string" ? mod.head : "";
  return { ...(meta ?? {}), head: own ? `${links}\n${own}` : links };
}
