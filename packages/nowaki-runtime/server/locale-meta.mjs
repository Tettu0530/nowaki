// The document metadata a localized request adds (i18n): <html lang>, the client's i18n settings
// (`data-nowaki-i18n`) and hreflang alternates.

import { hreflangTags } from "./seo.mjs";
import { clientI18n, localeAlternates } from "./i18n.mjs";
import { localeState } from "./i18n-context.mjs";
import { isObj } from "./document-meta.mjs";

// The env of a localized request: documents get `<html lang>` from the locale (unless the page set
// one), the client's i18n settings (`data-nowaki-i18n`, for localePath / getLocale in islands) and
// hreflang alternates. One per env, made on its first localized request.
const localized = new WeakMap();
export function localizedEnv(env) {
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
