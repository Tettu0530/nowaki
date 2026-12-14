// A page's document metadata from its layouts and its own exports: title, head (route CSS, SEO
// tags, page scripts, fonts), lang and the <html> / <body> attributes.

import { mergeAttrs } from "./document.mjs";
import { mergeMeta, seoTags } from "./seo.mjs";
import { logError } from "./log.mjs";
import { nonceAttr } from "./nonce.mjs";
import { layoutChain } from "./route-lookup.mjs";

export const isObj = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

// A page's document metadata (title, head, lang, <html> / <body> attributes) from its layouts and
// its own exports, the same on every server. `data` is the page loader's, `layoutData[i]` the
// loader data of the i-th layout in the chain (both undefined for `streaming = "early"` and the
// 404 / 500 pages, whose meta resolves before any loader runs). Steps, in order: meta (layouts,
// then the page), route CSS, SEO tags, page scripts, fonts, document attributes.
export async function documentMeta(env, table, file, mod, version, ctx, data, layoutData, slotFiles) {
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
