// Lookups on the route table, cached per table and file: a route's layout chain, its group
// middleware, its pattern, and the URLs a route group's boundary is for.

import { routeUnderPrefix } from "./router.mjs";

// Which URLs a route group's boundary (in directory `prefix`) is for, as the client router reads
// it (router-core.js matchBoundary): the URL patterns of the routes inside the group, and, marked
// "!", those of routes outside it that can serve some of the same URLs, in matching order. The
// first pattern a URL matches decides. Routes that never compete with the group's aren't listed.
export function groupRoutes(table, prefix) {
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
export function segmentsPattern(segments) {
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

// Returns in root→leaf order. A page asks for it several times per request (layouts, SEO, page
// scripts, document attributes), so it is computed once per route table and file. A rescan in dev
// makes a new table, which starts a new cache.
const chains = new WeakMap();
export function layoutChain(table, file) {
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
export function groupMiddleware(table, file) {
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
export function routeName(table, file) {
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

export function routeOf(table, file) {
  return file === undefined ? undefined : (table.routes ?? []).find((x) => x.file === file);
}
