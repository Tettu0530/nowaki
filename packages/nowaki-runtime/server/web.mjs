// Web-standard fetch handler factory for the Cloudflare Workers adapter (the worker entry
// edge-build.mjs generates calls it). Uses neither node:http nor runtime file imports: routes,
// islands and the manifest arrive as maps statically imported at build time.

import { resolveSite } from "./seo.mjs";
import { compileI18n } from "./i18n.mjs";
import { h, options } from "preact";
import { handleRequest } from "./handler.mjs";
import { wrapIsland } from "./island-directive.mjs";
import { prodDocument, prodShell } from "./document.mjs";
import { withSecurityHeaders } from "./security-headers.mjs";
import { applyCsp } from "./csp.mjs";
import { setContent, validateContent } from "./content-store.mjs";
import { initServerEnv } from "./env-schema.mjs";
import { setServerEnv } from "./env-store.mjs";
import { configureSessions, sessionConfigOf } from "./session.mjs";
import { setBasePath } from "./base-path.mjs";
import { readBodyWithLimit } from "./body-read.mjs";
import { traceFromEnv } from "./trace.mjs";
import { HEALTH_BODY, HEALTH_HEADERS, isHealth } from "./health.mjs";
import { setRevalidateEnv } from "./revalidate.mjs";
import { cloudflareCdn, stripInternal, zoneCredentials } from "./purge-cloudflare.mjs";

/// `defaults`: [name, value] pairs (nowaki.config `headers`) set when the result doesn't set them,
/// before the security headers, so they win over those.
export function resultToResponse(result, defaults) {
  const headers = new Headers();
  for (const [k, v] of Object.entries(result.headers ?? {})) {
    if (Array.isArray(v)) {
      for (const item of v) headers.append(k, String(item));
    } else if (v !== undefined && v !== null) {
      headers.set(k, String(v));
    }
  }
  if (defaults) for (const [k, v] of defaults) if (!headers.has(k)) headers.set(k, v);
  const body = result.stream ?? result.body ?? "";
  return withSecurityHeaders(new Response(body, { status: result.status ?? 200, headers }));
}

// live.mjs liveInitialState without rooms, for when `live` has no `initial`.
function initialState(mod, props) {
  const init = mod.live?.state;
  if (typeof init === "function") return init(props ?? {});
  if (init && typeof init === "object") return init;
  return {};
}

let liveCounter = 0;

function envSource(bindings) {
  const source = { ...(globalThis.process?.env ?? {}) };
  for (const [k, v] of Object.entries(bindings ?? {})) if (typeof v === "string") source[k] = v;
  return source;
}

function installIslandHook(registry, liveRegistry, live) {
  const prev = options.vnode;
  options.vnode = (vnode) => {
    if (typeof vnode.type === "function" && liveRegistry.has(vnode.type) && !vnode.props.__nowakiLiveInner) {
      const { name, mod } = liveRegistry.get(vnode.type);
      const Original = vnode.type;
      vnode.type = (props) => {
        const { state: propState, ...rest } = props;
        const state = propState ?? (live?.initial ?? initialState)(mod, rest);
        const inner = h(Original, { state: live?.view ? live.view(mod, state) : state, __nowakiLiveInner: true });
        // Without `live` (the signing helpers) the island stays on its initial SSR.
        return live ? h("nowaki-live", live.props(name, `L${liveCounter++}`, state), inner) : inner;
      };
    } else if (
      typeof vnode.type === "function" &&
      registry.has(vnode.type) &&
      !vnode.props.__nowakiInner
    ) {
      const island = registry.get(vnode.type);
      const Original = vnode.type;
      vnode.type = (props) => wrapIsland(island, props, Original);
    }
    if (prev) prev(vnode);
  };
}

/// Creates the Worker's fetch handler.
///   manifest         : client manifest (islands/runtime/preload)
///   modules          : route table file key → statically imported module namespace
///   islandComponents : island name → component (default export)
///   liveIslands      : live island name → module namespace (default export + `live`)
///   routeTable       : scanRoutes equivalent (file is a key of modules)
///   serverFunctions  : functions.json (server function id → { module, ... }), keys into modules
///   live             : { render, props, initial, view } (live.mjs / live-sign.mjs) when there are
///                      live islands. Passed in by the worker entry so this module never imports
///                      node:crypto itself.
///   content          : { raw, config }: content/index.json and the content/config module
///   site             : nowaki.config `site` (NOWAKI_SITE wins)
///   fonts            : dist/server/fonts.json, when the app uses `fonts`
///   envModule        : the compiled env.ts (dist/server/env.js) when the app has one
///   envPublic        : the public values the build inlined (dist/server/env-public.json)
///   sessionModule    : the compiled session.ts (dist/server/session.js) when the app has one
///   trailingSlash    : nowaki.config `trailingSlash` when it isn't "ignore" (canonical / sitemap URLs)
///   basePath         : nowaki.config `basePath` ("/app"), when set
///   routing          : the routing config (dist/server/routing.json), for i18n
///   cdn              : options for purge-cloudflare.mjs `cloudflareCdn` (tests); `false` turns the
///                      ISR cache and the purge off
/// Returns `(request, bindings?, front?, exec?) => Promise<Response>`; `bindings` (the Worker's `env`)
/// adds its string vars and secrets to process.env for validating env.ts. `front` comes from the
/// worker's nowaki.config routing (front.mjs): `{ routePath, headers }`, the path to route by and
/// the config headers for the response. `exec` is the Worker's execution context: with OTLP export
/// on, the spans go out in `exec.waitUntil` after the response.
export function createFetchHandler({
  manifest,
  modules,
  islandComponents,
  liveIslands,
  routeTable,
  serverFunctions: serverFnTable,
  live,
  content,
  site,
  fonts,
  envModule,
  envPublic,
  sessionModule,
  trailingSlash,
  basePath,
  routing,
  cors,
  cdn: cdnOptions,
}) {
  setBasePath(basePath);
  const assetBase = `${basePath ?? ""}/_nowaki/`;
  const registry = new Map();
  for (const [name, comp] of Object.entries(islandComponents ?? {})) {
    if (typeof comp === "function") {
      registry.set(comp, { name, src: `${assetBase}${manifest.islands?.[name] ?? ""}` });
    }
  }
  const liveRegistry = new Map();
  const liveByName = new Map();
  for (const [name, mod] of Object.entries(liveIslands ?? {})) {
    if (typeof mod?.default === "function") {
      liveRegistry.set(mod.default, { name, mod });
      liveByName.set(name, mod);
    }
  }
  installIslandHook(registry, liveRegistry, live);
  // NOWAKI_SESSION_SECRET from the Worker's bindings (the latest request's), else process.env.
  let sessionSecret;
  configureSessions({
    config: sessionModule ? sessionConfigOf(sessionModule) : null,
    secret: () => sessionSecret ?? globalThis.process?.env?.NOWAKI_SESSION_SECRET,
  });

  const serverFunctions =
    serverFnTable && Object.keys(serverFnTable).length
      ? {
          lookup: (id) => (Object.hasOwn(serverFnTable, id) ? serverFnTable[id] : null),
          importModule: (key) => modules[key],
        }
      : null;

  const env = {
    dev: false,
    cors: cors ?? null,
    // NOWAKI_SITE (a Worker var) or nowaki.config `site`, embedded by edge-build.mjs.
    site: resolveSite(site),
    trailingSlash,
    fonts: fonts ?? null,
    // i18n from the routing config (null without it; handler.mjs checks it once per request).
    i18n: compileI18n(routing),
    routeTable: () => routeTable,
    importModule: (key) => modules[key],
    ensureIslands: () => {},
    serverFunctions,
    live:
      live && liveByName.size
        ? // Isolates come and go, each with its own random key: refuse events without the secret.
          { lookup: (name) => liveByName.get(name) ?? null, render: live.render, requireSecret: true }
        : null,
    renderDocument: (args) => prodDocument(manifest, args, { assetBase }),
    renderShell: ({ mod, meta }) => prodShell(manifest, mod, meta, { assetBase }),
    routeCss: (key) => (manifest.routeCss?.[key] ?? []).map((f) => `${assetBase}${f}`),
    routeScripts: (key) =>
      (manifest.routeScripts?.[key] ?? []).map((f) => ({
        src: `${assetBase}${f}`,
        preload: (manifest.scriptPreload?.[f] ?? []).map((d) => `${assetBase}${d}`),
      })),
    // render500 has already logged it.
    renderError: () => {
      return {
        status: 500,
        headers: { "content-type": "text/plain; charset=utf-8" },
        body: "Internal Server Error",
      };
    },
  };

  // Server-Timing (NOWAKI_SERVER_TIMING=1) and OpenTelemetry (OTEL_*): null when both are off.
  env.trace = traceFromEnv(globalThis.process?.env, { runtime: "workerd" });

  // The ISR cache (Cache API) and its purge, only when some page exports `revalidate`: an app
  // without ISR pages never touches the Cache API. Zone credentials come from the latest request's
  // bindings (CLOUDFLARE_ZONE_ID / CLOUDFLARE_API_TOKEN), else process.env.
  let latestBindings;
  const cdn =
    cdnOptions !== false && hasIsrPages(routeTable, modules)
      ? cloudflareCdn({ credentials: () => zoneCredentials(latestBindings), ...(cdnOptions ?? {}) })
      : null;
  const isr = cdn?.cache ?? null;
  if (cdn) {
    env.purge = cdn.purge;
    env.cacheTagHeader = cdn.cacheTagHeader;
  }
  setRevalidateEnv(env);

  // Content collections, inlined by the edge build: validated once, before the first request.
  const contentReady = content
    ? validateContent(content.raw, content.config, (e) => modules[e.module]).then(({ collections, errors }) => {
        if (errors.length) throw new Error(`[nowaki] content collections:\n  ${errors.join("\n  ")}`);
        setContent({ collections, errors });
      })
    : null;

  // env.ts is validated on the first request, when the Worker's bindings are known; an invalid
  // environment answers every request with a generic 500 (the problems go to the log once).
  let envPending = !!envModule;
  let envReady = null;
  if (!envPending) setServerEnv(null);

  return async (request, bindings, front, exec) => {
    // Before env.ts and content: a liveness answer needs neither.
    const url = new URL(request.url);
    if (isHealth(request.method, url.pathname)) {
      return withSecurityHeaders(new Response(request.method === "HEAD" ? null : HEALTH_BODY, { headers: HEALTH_HEADERS }));
    }
    if (typeof bindings?.NOWAKI_SESSION_SECRET === "string") sessionSecret = bindings.NOWAKI_SESSION_SECRET;
    // The live key (live-sign.mjs) and the refusal without it (live-event.mjs) read process.env:
    // a NOWAKI_LIVE_SECRET binding counts too, also without populate_process_env.
    const liveSecret = bindings?.NOWAKI_LIVE_SECRET;
    if (typeof liveSecret === "string" && liveSecret && globalThis.process?.env && !globalThis.process.env.NOWAKI_LIVE_SECRET) {
      globalThis.process.env.NOWAKI_LIVE_SECRET = liveSecret;
    }
    if (cdn) latestBindings = bindings;
    if (envPending) {
      envReady ??= initServerEnv(envModule, envSource(bindings), envPublic).catch((err) => {
        console.error(err?.message ?? err);
        throw err;
      });
      try {
        await envReady;
        envPending = false;
      } catch {
        return resultToResponse({ status: 500, headers: { "content-type": "text/plain; charset=utf-8" }, body: "Internal Server Error" });
      }
    }
    if (contentReady) await contentReady;
    const headers = {};
    for (const [k, v] of request.headers) headers[k.toLowerCase()] = v;
    // Web Requests may omit Host; the same-origin checks (actions, RPC) need it, and the URL has it.
    if (!headers.host) headers.host = url.host;
    const info = {
      method: request.method,
      url,
      version: "prod",
      headers,
      readBody: (limit) => readBodyWithLimit(request, headers, limit),
      routePath: front?.routePath,
    };
    if (isr && isr.eligible(request.method, url.pathname, headers)) return cached(info, front, exec);
    const result = await handleRequest(env, info);
    // The ISR headers of a page rendered for a POST (an action's re-render) stay internal too.
    if (isr && result?.headers?.["x-nowaki-revalidate"] !== undefined) stripInternal(result.headers);
    if (env.trace?.exporter && typeof exec?.waitUntil === "function") exec.waitUntil(env.trace.flush());
    // A zone purge the 2 s cap let go of keeps running after the response.
    const late = cdn?.takePending();
    if (late && typeof exec?.waitUntil === "function") exec.waitUntil(late);
    return resultToResponse(applyCsp(result), front?.headers);
  };

  // A GET / HEAD through the ISR cache: a fresh entry is served as is, a stale one too while one
  // background render (ctx.waitUntil) replaces it, and a miss renders and stores a shareable
  // result. The cache holds the render before the CSP, so every response gets its own nonce.
  async function cached(info, front, exec) {
    const waitUntil = typeof exec?.waitUntil === "function" ? (p) => exec.waitUntil(p) : null;
    const found = await isr.lookup(info.url, info.headers);
    // Without an execution context nothing could render in the background: a stale entry is a miss.
    if (found?.hit && (!found.stale || waitUntil)) {
      if (found.stale) {
        const again = isr.revalidate(found.key, async () => {
          const epoch = isr.epoch();
          const fresh = await handleRequest(env, { ...info, method: "GET" });
          isr.settle(info.url, info.headers, fresh, { stub: found.stub, key: found.key }, epoch, waitUntil);
        });
        if (again) waitUntil(again);
      }
      const hit = info.method === "HEAD" ? { ...found.hit, body: null } : found.hit;
      return resultToResponse(applyCsp(hit), front?.headers);
    }
    const epoch = isr.epoch();
    const rendered = await handleRequest(env, info);
    const miss = found?.miss ?? (found?.hit ? { stub: found.stub, key: found.key } : null);
    const result = isr.settle(info.url, info.headers, rendered, miss, epoch, waitUntil);
    if (env.trace?.exporter && waitUntil) waitUntil(env.trace.flush());
    // A GET API route can call revalidate*() too.
    const late = cdn.takePending();
    if (late && waitUntil) waitUntil(late);
    return resultToResponse(applyCsp(result), front?.headers);
  }
}

// Whether any page route exports `revalidate` (a positive number of seconds).
function hasIsrPages(routeTable, modules) {
  for (const r of routeTable?.routes ?? []) {
    if (r.isApi) continue;
    const v = Number(modules?.[r.file]?.revalidate);
    if (Number.isFinite(v) && v > 0) return true;
  }
  return false;
}
