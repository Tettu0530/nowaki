// Cache headers of a rendered page: ISR (`revalidate`), route `tags` for the `nowaki start`
// cache and an adapter's CDN, and the rule that a response setting a cookie is never shared.

import { encodeEntries, encodeTags, TAGS_HEADER } from "./revalidate.mjs";
import { logError } from "./log.mjs";

export { TAGS_HEADER };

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

// `export const tags`: a static array is validated and encoded once per module; a function of
// `{ params, data }` runs on each render. Only ISR renders of pages with tags get here.
const staticTags = new WeakMap();
export function routeTags(mod, file, ctx, data) {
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
export function cacheTags(env, mod, file, ctx, data, headers) {
  const tags = mod.tags !== undefined ? routeTags(mod, file, ctx, data) : null;
  const entries = tags ? tags.list.map((t) => `t:${t}`) : [];
  entries.push(`p:${ctx.url.pathname}`);
  const extra = env.cacheTagHeader(entries);
  if (extra) Object.assign(headers, extra);
}

export function isrSeconds(mod) {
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
