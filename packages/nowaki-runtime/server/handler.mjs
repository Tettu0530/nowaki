// Request handler shared by dev / prod / edge. Environment differences are injected via env.

import { Readable } from "node:stream";
import { h } from "preact";
import { renderToStringAsync } from "preact-render-to-string";
import { renderToReadableStream } from "preact-render-to-string/stream";

import { matchRoute, underPrefix } from "./router.mjs";
import { robotsTxt, sitemapXml } from "./seo.mjs";
import { browserPathFor, localeGroups, splitLocale } from "./i18n.mjs";
import { runWithLocale } from "./i18n-context.mjs";
import { sitemapUrls } from "./isr-urls.mjs";
import { makeContext } from "./context.mjs";
import { requestBodyResult } from "./request-body.mjs";
import { dispatchServerFn, runWithContext, SERVER_FN_PATH } from "./functions.mjs";
import { corsPreflight, withCorsOnResult } from "./cors.mjs";
import { isCrossSite } from "./origin.mjs";
import { dispatchLiveEvent, LIVE_EVENT_PATH } from "./live-event.mjs";
import { flushPurge, REVALIDATE_PATH, revalidateEndpoint, revalidateEndpointEnabled } from "./revalidate.mjs";
import { logError } from "./log.mjs";
import { cspOn, withCspMarker } from "./nonce.mjs";
import { groupMiddleware, layoutChain, routeName } from "./route-lookup.mjs";
import { documentMeta } from "./document-meta.mjs";
import { localizedEnv } from "./locale-meta.mjs";
import { cacheTags, isrSeconds, privateIfSetsCookie, routeTags, sharedCacheHeaders, TAGS_HEADER } from "./cache-headers.mjs";
import { handleApi, toResult } from "./api-route.mjs";
import { interceptIndex, renderIntercept, renderSlots, renderedSlotFiles, resolveSlots, varyIntercept } from "./slots.mjs";
import { earlyDocument, streamedDocument } from "./document-stream.mjs";
import { earlyError, render404, render500, renderBoundaries } from "./error-pages.mjs";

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
    if (short) return finalize(ctx, await notFoundPage(env, table, ctx, version, short, match?.isApi), env, table, version);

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
      return finalize(ctx, await notFoundPage(env, table, ctx, version, res, true), env, table, version);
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
      if (res) return finalize(ctx, await notFoundPage(env, table, ctx, version, res, false), env, table, version);
      ctx.actionData = out; // data → re-render the page
    }

    const page = await notFoundPage(env, table, ctx, version, await renderRoute(env, table, match, mod, ctx, version, path), false);
    return finalize(ctx, intercepts ? varyIntercept(intercepts, path, page) : page, env, table, version);
  } catch (err) {
    if (ctx._redirect) return finalize(ctx, ctx._redirect, env, table, version); // throw path of ctx.redirect()
    // Throw path of ctx.notFound().
    if (ctx._notFound) return finalize(ctx, await notFoundPage(env, table, ctx, version, ctx._notFound, match?.isApi), env, table, version);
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

const FORBIDDEN = { status: 403, headers: { "content-type": "text/plain; charset=utf-8" }, body: "Forbidden" };
const NOT_FOUND_TEXT = { status: 404, headers: { "content-type": "text/plain; charset=utf-8" }, body: "Not Found" };

// `ctx.notFound()` from a page loader, an action or a middleware renders the 404 page, as for a
// URL no route matches; from an API or file route (`api`) it answers plain text. Any other
// result passes through.
async function notFoundPage(env, table, ctx, version, res, api) {
  if (!res?.__notFound) return res;
  return api ? NOT_FOUND_TEXT : render404(env, table, ctx, version);
}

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
          if (ctx._notFound) throw ctx._notFound; // `return ctx.notFound()`: earlyError renders _404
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
