// The 404 and 500 pages, an error inside an early-streamed page, and the loading / error
// boundaries the client router fetches once.

import { h } from "preact";
import { renderToStringAsync } from "preact-render-to-string";

import { prefixDepth, routeUnderPrefix, underPrefix } from "./router.mjs";
import { basePath } from "./base-path.mjs";
import { logError } from "./log.mjs";
import { nonce, nonceAttr } from "./nonce.mjs";
import { documentMeta } from "./document-meta.mjs";
import { groupRoutes, routeOf } from "./route-lookup.mjs";

const HTML = { "content-type": "text/html; charset=utf-8" };
const JSON_CT = { "content-type": "application/json; charset=utf-8" };

// The client router fetches this once at startup. Error boundaries receive the message and reset
// through the data-nowaki-error / data-nowaki-reset slots.
export async function renderBoundaries(env, table, version) {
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

// After an early shell, a redirect becomes a client-side `location.replace`, and an error renders
// the nearest error boundary (`error.tsx`) in place of the page. The message is shown only in dev.
export async function earlyError(env, table, ctx, version, err, file) {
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
  // `ctx.notFound()`: the status is already sent, so the 404 page's component renders in place.
  if (ctx._notFound) {
    try {
      const mod = table.notFound ? await env.importModule(table.notFound, version) : null;
      if (typeof mod?.default === "function") return await renderToStringAsync(h(mod.default, { url: ctx.url }));
    } catch (e) {
      logError("", e, { trace: ctx.__trace });
    }
    return "<h1>404 Not Found</h1>";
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

export async function render404(env, table, ctx, version) {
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

export async function render500(env, table, ctx, version, err) {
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
