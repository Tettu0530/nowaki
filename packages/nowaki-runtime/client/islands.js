// Islands hydration runtime (the client's eager entry). Dynamically imports only island modules,
// using the strategy from the `client` attribute (client:* directive). Pages themselves ship no JS.

import { h, hydrate, render } from "preact";

// nowaki.config basePath for navigation helpers in islands (<Link>, server/base-path.mjs). The
// build inlines BASE_URL, so an app without a base keeps none of this.
if (import.meta.env.BASE_URL !== "/" && typeof window !== "undefined") {
  window.__nowakiBase = import.meta.env.BASE_URL.slice(0, -1);
}

// Nowaki's own runtime tag: the last <script id="nowaki-runtime"> that loads this module. It comes
// after the page's HTML, so markup injected there can't stand in for it.
const own = [...document.querySelectorAll("script#nowaki-runtime")].filter((s) => s.src === import.meta.url).pop();

// The CSP nonce of the initial response (NOWAKI_CSP), from that tag. The router and CSS shims
// stamp it on what they insert; read once because client navigation may replace the tag.
if (own?.nonce) window.__nowakiNonce = own.nonce;

// Modules are imported only from where this runtime is served (the build's client files; in dev
// also the dev server's /islands/), so an injected <nowaki-island src> can't load another script.
const DIR = new URL(".", import.meta.url).href;
function ours(src) {
  try {
    const url = new URL(src, location.href).href;
    return url.startsWith(DIR) || (DIR.includes("/node_modules/") && url.startsWith(location.origin + "/islands/"));
  } catch {
    return false;
  }
}

export function hydrateIslands(root = document) {
  for (const el of root.querySelectorAll("nowaki-island")) {
    if (el.__nowakiHydrated) continue; // prevent double hydration (on SPA navigation)
    el.__nowakiHydrated = true;
    schedule(el, el.getAttribute("client") || "load");
  }
}

function schedule(el, strategy) {
  const go = () => mount(el, strategy === "only");
  if (strategy === "idle") {
    "requestIdleCallback" in window ? requestIdleCallback(go, { timeout: 2000 }) : setTimeout(go, 1);
  } else if (strategy === "visible") {
    whenVisible(el, go);
  } else if (strategy === "media") {
    whenMedia(el.getAttribute("client-media") || "", go);
  } else {
    go(); // load / only / unknown run immediately
  }
}

// Set once the router loader below is installed. An island that renders <a data-nowaki-prefetch>
// after this module's first scan (client:only, a later render) still has to load the router.
let seePrefetch = () => {};

function mount(el, clientOnly) {
  const src = el.getAttribute("src");
  if (!ours(src)) return console.error(`[nowaki] not an island module: ${src}`);
  const props = JSON.parse(el.getAttribute("props") || "{}");
  import(src).then(
    (mod) => {
      (clientOnly ? render : hydrate)(h(mod.default, props), el);
      seePrefetch(el);
    },
    (err) => console.error(`[nowaki] failed to load island ${src}:`, err),
  );
}

// Runs once when the element becomes visible via IntersectionObserver (immediately if unsupported).
// <nowaki-island> is display:contents with no box, so observe its SSR'd children.
function whenVisible(el, go) {
  if (!("IntersectionObserver" in window)) return go();
  const target = el.firstElementChild || el;
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (e.isIntersecting) {
        io.disconnect();
        go();
        return;
      }
    }
  });
  io.observe(target);
}

function whenMedia(query, go) {
  if (!query || !window.matchMedia) return go();
  const mql = window.matchMedia(query);
  if (mql.matches) return go();
  const on = () => {
    if (mql.matches) {
      mql.removeEventListener("change", on);
      go();
    }
  };
  mql.addEventListener("change", on);
}

// Intercepts `<form action={serverFn}>`. Preact puts the server fn's toString ("__nowaki_action:<id>")
// in the action attribute; the submit is caught here and the form's fields go to the server fn as
// one plain object (no navigation).
// The result is dispatched on the form as a `nowaki:action` event (detail: { id, ok, result, error }).
const ACTION_PREFIX = "__nowaki_action:";
document.addEventListener("submit", async (ev) => {
  const form = ev.target;
  if (!(form instanceof HTMLFormElement)) return;
  const action = form.getAttribute("action") || "";
  if (!action.startsWith(ACTION_PREFIX)) return;
  ev.preventDefault();
  const id = action.slice(ACTION_PREFIX.length);
  const fields = Object.fromEntries(new FormData(form));
  let ok = false;
  let result;
  let error;
  try {
    const res = await fetch(import.meta.env.BASE_URL + "__nowaki/fn", {
      method: "POST",
      // x-nowaki-rpc is required by the server's CSRF gate (functions.mjs).
      headers: { "content-type": "application/json", "x-nowaki-rpc": "1" },
      body: JSON.stringify({ id, args: [fields] }),
    });
    let data = null;
    try {
      data = await res.json();
    } catch {}
    ok = res.ok;
    result = ok ? (data ? data.result : null) : undefined;
    error = data && data.error;
  } catch (e) {
    error = String(e);
  }
  form.dispatchEvent(new CustomEvent("nowaki:action", { bubbles: true, detail: { id, ok, result, error } }));
});

// The SPA router calls hydrate via window (kept separate so islands.js isn't bundled twice).
if (typeof window !== "undefined") window.__nowakiHydrateIslands = hydrateIslands;

hydrateIslands();

// The SPA router (data-router) loads on intent, not on every page: when a same-origin link is
// hovered, focused, or touched, which is usually well before the click, or when an
// <a data-nowaki-prefetch> (<Link prefetch>) is in the viewport. A click that comes first
// (keyboard, script) waits for the router and is replayed as a client navigation. Visitors who
// never follow a link, and whose page has no such link in view, never download it.
if (typeof document !== "undefined") {
  const routerSrc = own?.getAttribute("data-router");
  if (routerSrc && ours(routerSrc)) {
    let loading = null;
    const load = () => (loading ??= import(routerSrc).catch(() => {}));
    // navigate() (the navigation module) loads the router through this.
    window.__nowakiLoadRouter = load;
    // A reload of an entry the router made (or keyed): back / forward to the router's other
    // entries only change the URL, so the router has to be there to load them.
    if (history.state?.nowaki) load();
    // Same rules as the router's own link check (router.js internalAnchor).
    const link = (target) => {
      const a = target?.closest?.("a");
      const href = a?.getAttribute("href");
      if (!href || href.startsWith("#") || (a.target && a.target !== "_self")) return null;
      if (a.hasAttribute("download") || a.hasAttribute("data-no-router")) return null;
      try {
        return new URL(a.href, location.href).origin === location.origin ? a : null;
      } catch {
        return null;
      }
    };
    const intent = (e) => {
      if (link(e.target)) load();
    };
    for (const type of ["mouseover", "focusin", "touchstart"]) {
      document.addEventListener(type, intent, { passive: true });
    }
    document.addEventListener("click", (e) => {
      if (window.__nowakiRouter || e.defaultPrevented || e.button !== 0) return;
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const a = link(e.target);
      if (!a) return;
      const url = new URL(a.href, location.href);
      if (url.pathname === location.pathname && url.search === location.search) return;
      e.preventDefault();
      load().then(() => (window.__nowakiRouter ? a.click() : location.assign(url.href)));
    });

    // Viewport prefetch only loads the router. router.js fetches the page, and only for anchors
    // it would navigate (internalAnchor). Pages with none of these anchors pay for one query.
    // Save-Data and 2g skip it; hover and touch above are unchanged.
    const held = () => {
      const c = navigator.connection;
      return !!(c && (c.saveData || /2g/.test(c.effectiveType || "")));
    };
    let io = null;
    seePrefetch = (root) => {
      if (typeof IntersectionObserver != "function" || held()) return;
      const found = [];
      if (root?.nodeType === 1 && root.matches?.("a[data-nowaki-prefetch]")) found.push(root);
      if (root?.querySelectorAll) for (const a of root.querySelectorAll("a[data-nowaki-prefetch]")) found.push(a);
      const list = found.filter((a) => {
        if (!link(a)) return false;
        let url;
        try {
          url = new URL(a.href, location.href);
        } catch {
          return false;
        }
        if (url.pathname === location.pathname && url.search === location.search) return false;
        // A path ending in a file name is not a page (router.js internalAnchor).
        if (/\.[A-Za-z0-9]+$/.test(url.pathname.split("/").pop())) return false;
        // Outside basePath is another app. The comparison folds away when there is no base.
        if (import.meta.env.BASE_URL !== "/") {
          const base = import.meta.env.BASE_URL.slice(0, -1);
          if (url.pathname !== base && !url.pathname.startsWith(base + "/")) return false;
        }
        return true;
      });
      if (!list.length) return;
      // The router fetches. It may already be loaded (a hover, or a previous navigation).
      window.__nowakiObservePrefetch?.(root);
      io ??= new IntersectionObserver((entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          io.unobserve(e.target);
          load();
        }
      });
      for (const a of list) io.observe(a);
    };
    seePrefetch(document);
  }
}
