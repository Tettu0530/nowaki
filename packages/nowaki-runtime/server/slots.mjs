// Parallel routes (`@slot` directories) and intercepting routes: what each layout's slots render
// for a path, and the fragment the client router asks for with x-nowaki-intercept.

import { h } from "preact";
import { renderToStringAsync } from "preact-render-to-string";

import { matchIntercept, matchSlot, pathParts } from "./router.mjs";
import { basePath } from "./base-path.mjs";
import { localeState } from "./i18n-context.mjs";
import { nonceAttr } from "./nonce.mjs";
import { layoutChain } from "./route-lookup.mjs";

const HTML = { "content-type": "text/html; charset=utf-8" };

// One layout's slots: name → its node wrapped in <nowaki-slot name>, or null when the slot has
// nothing to render (no matching file and no default). Loaders of sibling slots run together.
// A slot with intercepting files always gets its wrapper (empty when it renders nothing): the
// client router swaps fragments into it, and its attributes tell the router which URLs to ask for.
export async function renderSlots(env, resolved, ctx, version) {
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
export function interceptIndex(table) {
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
export function varyIntercept(index, path, result) {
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
export async function renderIntercept(env, slot, ctx, version, path) {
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
export function resolveSlots(table, file, path) {
  if (!table.slots?.length) return null;
  const owners = slotOwners(table, file);
  if (!owners) return null;
  const parts = pathParts(path);
  return owners.map((slots) => slots && slots.map((slot) => ({ slot, hit: matchSlot(slot, parts) })));
}

export function renderedSlotFiles(slots) {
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
