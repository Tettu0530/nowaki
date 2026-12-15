// Unit checks for server/handler.mjs with an in-memory env: layout wrapping (plain and
// `streaming = "early"`), early redirects, the routePath seam and ctx.routePath, the finalize
// commit seam, parallel-route slots, the cross-site (CSRF) rule for actions and API / file routes,
// the aliases removed in 0.20.0, OPTIONS never running an action, and the endpoint body caps.
// No server needed. Usage: node scripts/handler-test.mjs
import { createRequire } from "node:module";
import { handleRequest } from "../packages/nowaki-runtime/server/handler.mjs";

const { h } = createRequire(new URL("../packages/nowaki-runtime/server/handler.mjs", import.meta.url))("preact");

let failures = 0;
const check = (name, ok) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
  if (!ok) failures++;
};

const order = [];
const seenUrls = [];
const modules = {
  "routes/_layout.tsx": {
    loader: () => (order.push("root"), "R"),
    default: ({ data, children }) => h("div", { id: "root", "data-d": data }, children),
  },
  "routes/blog/_layout.tsx": {
    loader: () => (order.push("blog"), "B"),
    default: ({ data, children }) => h("section", { id: "blog", "data-d": data }, children),
  },
  "routes/blog/notalayout/_layout.tsx": { loader: () => order.push("skipped") },
  "routes/blog/[slug].tsx": {
    loader: (ctx) => (order.push("page"), ctx.params.slug),
    default: ({ data, url }) => (seenUrls.push(url.pathname), h("p", null, `post ${data}`)),
  },
  "routes/blog/early.tsx": {
    streaming: "early",
    loader: () => (order.push("page"), "E"),
    default: ({ data }) => h("p", null, `early ${data}`),
  },
  // An app-level open redirect after an early shell (`?next=` straight into ctx.redirect).
  "routes/blog/go.tsx": {
    streaming: "early",
    loader: (ctx) => ctx.redirect(ctx.url.searchParams.get("next")),
    default: () => h("p", null, "go"),
  },
  "routes/blog/act.tsx": {
    action: () => (order.push("action"), new Response(null, { status: 303, headers: { location: "/" } })),
    default: () => h("p", null, "act"),
  },
  "routes/_middleware.ts": { default: (ctx) => void seenUrls.push(`mw ${ctx.url.pathname}`) },
  "routes/admin/_middleware.ts": { default: () => new Response("blocked", { status: 401 }) },
};
const table = {
  routes: [
    { file: "routes/blog/early.tsx", segments: [{ lit: "blog" }, { lit: "early" }], dir: "/blog", isApi: false },
    { file: "routes/blog/go.tsx", segments: [{ lit: "blog" }, { lit: "go" }], dir: "/blog", isApi: false },
    { file: "routes/blog/act.tsx", segments: [{ lit: "blog" }, { lit: "act" }], dir: "/blog", isApi: false },
    { file: "routes/blog/[slug].tsx", segments: [{ lit: "blog" }, { param: "slug" }], dir: "/blog", isApi: false },
  ],
  layouts: [
    { prefix: "", file: "routes/_layout.tsx" },
    { prefix: "/blog", file: "routes/blog/_layout.tsx" },
    { prefix: "/blog/notalayout", file: "routes/blog/notalayout/_layout.tsx" },
  ],
  middleware: [
    { prefix: "", file: "routes/_middleware.ts" },
    { prefix: "/admin", file: "routes/admin/_middleware.ts" },
  ],
};
const env = {
  routeTable: async () => table,
  importModule: async (file) => modules[file],
  ensureIslands: async () => {},
  renderDocument: ({ body }) => body,
  renderShell: () => ({ head: "<head>", tail: "</tail>" }),
  renderError: (err) => ({ status: 500, headers: {}, body: String(err) }),
  onError: () => {},
};
const req = (path, extra = {}) =>
  handleRequest(env, { method: "GET", url: new URL(`http://x.test${path}`), headers: {}, version: 1, ...extra });
const text = async (res) => res.body ?? (await new Response(res.stream).text());

{
  order.length = 0;
  const res = await req("/blog/hello");
  check("page is wrapped root → leaf", (await text(res)) === '<div id="root" data-d="R"><section id="blog" data-d="B"><p>post hello</p></section></div>');
  check("loaders run page, then layouts leaf → root", order.join(",") === "page,blog,root");
  check("a layout without a default export is skipped", !order.includes("skipped"));
}

{
  order.length = 0;
  const res = await req("/blog/early");
  const body = await text(res);
  check("early streaming wraps the same layouts", body === '<head><div id="root" data-d="R"><section id="blog" data-d="B"><p>early E</p></section></div></tail>');
  check("early streaming runs loaders page, then layouts leaf → root", order.join(",") === "page,blog,root");
}

{
  // After an early shell a redirect is `location.replace(...)`: only http(s) targets.
  const go = async (next) => text(await req(`/blog/go?next=${encodeURIComponent(next)}`));
  check("early redirect follows a path", (await go("/about")).includes('location.replace("/about")'));
  check("early redirect follows an https URL", (await go("https://ok.test/x")).includes('location.replace("https://ok.test/x")'));
  for (const bad of ["javascript:alert(1)", "JavaScript:alert(1)", " javascript:alert(1)", "data:text/html,<script>alert(1)</script>"]) {
    const body = await go(bad);
    check(`early redirect refuses ${JSON.stringify(bad)} (goes to /)`, body.includes('location.replace("/")') && !/javascript:|data:/i.test(body));
  }
}

{
  seenUrls.length = 0;
  const res = await req("/p/hello", { routePath: "/blog/hello" });
  check("routePath picks the route", res.status === 200 && (await text(res)).includes("<p>post hello</p>"));
  check("ctx.url stays the browser URL", seenUrls.includes("/p/hello") && seenUrls.includes("mw /p/hello"));
}

{
  const res = await req("/blog/x", { routePath: "/admin/x" });
  check("middleware runs by routePath", res.status === 401);
  const miss = await req("/blog/hello", { routePath: "/nope" });
  check("404 by routePath", miss.status === 404);
}

{
  const res = await req("/blog/hello");
  check("without a commit hook the result has no set-cookie", res.headers["set-cookie"] === undefined);
}

{
  // Sessions set ctx.__commit (session.mjs); the cookie it sets must reach the response.
  const commits = [];
  const commitEnv = {
    ...env,
    importModule: async (file) =>
      file === "routes/_middleware.ts"
        ? {
            default: (ctx) => {
              ctx.__commit = async (result) => {
                await new Promise((r) => setTimeout(r, 1));
                commits.push(result.status);
                ctx.setCookie("sid", "abc");
              };
            },
          }
        : modules[file],
  };
  const res = await handleRequest(commitEnv, { method: "GET", url: new URL("http://x.test/blog/hello"), headers: {}, version: 1 });
  check("commit hook runs once before the headers are built", commits.length === 1 && commits[0] === 200);
  check("a cookie set in the commit hook is sent", String(res.headers["set-cookie"] ?? "").startsWith("sid=abc"));
  check("a response that sets a cookie stays 200 with its body", res.status === 200 && (await text(res)).includes("post hello"));
}

{
  // Parallel-route slots: CSS / scripts of the rendered slot file, early streaming, and the
  // per-table cache of which layouts own slots.
  const slotModules = {
    "routes/_layout.tsx": { default: ({ children, slots }) => h("div", null, children, slots.modal) },
    "routes/g/[id].tsx": { default: ({ params }) => h("p", null, `page ${params.id}`) },
    "routes/g/early.tsx": { streaming: "early", default: () => h("p", null, "early") },
    "routes/plain.tsx": { default: () => h("p", null, "plain") },
    "routes/@modal/g/[id].tsx": {
      scripts: ["./m.ts"],
      loader: (ctx) => `L${ctx.params.id}`,
      default: ({ data }) => h("b", null, data),
    },
    "routes/@modal/default.tsx": { default: () => h("i", null, "none") },
  };
  const slotTable = {
    routes: [
      { file: "routes/g/early.tsx", segments: [{ lit: "g" }, { lit: "early" }], dir: "/g", isApi: false },
      { file: "routes/g/[id].tsx", segments: [{ lit: "g" }, { param: "id" }], dir: "/g", isApi: false },
      { file: "routes/plain.tsx", segments: [{ lit: "plain" }], dir: "", isApi: false },
    ],
    layouts: [{ prefix: "", file: "routes/_layout.tsx" }],
    middleware: [],
    slots: [
      {
        ownerDir: "",
        name: "modal",
        routes: [{ file: "routes/@modal/g/[id].tsx", segments: [{ lit: "g" }, { param: "id" }] }],
        default: "routes/@modal/default.tsx",
        intercepts: [],
      },
    ],
  };
  const cssCalls = [];
  const slotEnv = {
    ...env,
    routeTable: async () => slotTable,
    importModule: async (file) => slotModules[file],
    renderDocument: ({ body, meta }) => `${meta?.head ?? ""}|${body}`,
    routeCss: async (file) => (cssCalls.push(file), file.includes("@modal/g") ? ["/site.css", "/modal.css"] : ["/site.css"]),
    routeScripts: async (file, mod) => (mod?.scripts ?? []).map((s) => ({ src: `/${file}/${s}` })),
  };
  const get = (path) => handleRequest(slotEnv, { method: "GET", url: new URL(`http://x.test${path}`), headers: {}, version: 1 });
  const body = await text(await get("/g/5"));
  check("a slot renders inside <nowaki-slot>", body.endsWith('|<div><p>page 5</p><nowaki-slot name="modal" style="display:contents"><b>L5</b></nowaki-slot></div>'));
  check(
    "the rendered slot file's CSS follows the page's, deduped",
    body.startsWith('<link rel="stylesheet" href="/site.css" />\n<link rel="stylesheet" href="/modal.css" />'),
  );
  check("the rendered slot file's page scripts are included", body.includes('src="/routes/@modal/g/[id].tsx/./m.ts"'));
  const plain = await text(await get("/plain"));
  check("the default renders where no slot route matches", plain.endsWith('<div><p>plain</p><nowaki-slot name="modal" style="display:contents"><i>none</i></nowaki-slot></div>'));
  check("a default's CSS is asked for", cssCalls.includes("routes/@modal/default.tsx"));
  const early = await text(await get("/g/early"));
  check("early streaming renders slots too", early.includes('<p>early</p><nowaki-slot name="modal" style="display:contents"><b>Learly</b></nowaki-slot>'));
  // The owners of a file's chain are computed once per table: a filter on table.slots that runs
  // again would see the replaced array.
  const saved = slotTable.slots;
  slotTable.slots = [{ ...saved[0], name: "other" }];
  check("slot owners are cached per table and file", (await text(await get("/g/6"))).includes('<nowaki-slot name="modal"'));
  slotTable.slots = saved;
  const noSlots = { ...slotTable, slots: [] };
  const res = await handleRequest({ ...slotEnv, routeTable: async () => noSlots }, { method: "GET", url: new URL("http://x.test/g/5"), headers: {}, version: 1 });
  check("without slots a layout gets an empty slots object", (await text(res)).endsWith("|<div><p>page 5</p></div>"));
}

// CSRF: unsafe-method cross-site requests to API and file routes get the same 403 as page
// actions (after middleware), unless the route exports `csrf = false`. GET / HEAD / OPTIONS pass.
{
  let mwRuns = 0;
  const csrfModules = {
    "routes/_middleware.ts": { default: () => void mwRuns++ },
    "routes/api/plain.ts": { GET: () => ({ ok: "get" }), POST: () => ({ ok: "post" }), PUT: () => ({}), PATCH: () => ({}), DELETE: () => ({}), OPTIONS: () => ({ ok: "options" }) },
    "routes/api/strict.ts": { csrf: true, POST: () => ({ ok: "post" }) },
    "routes/api/hook.ts": { csrf: false, POST: () => ({ ok: "hook" }) },
    "routes/feed.xml.ts": { default: () => ({ headers: { "content-type": "application/xml" }, body: "<rss/>" }) },
    "routes/todos.tsx": { action: () => ({ ok: true }), default: () => h("p", null, "todos") },
  };
  const api = (file, lit, fileExt) => ({ file, segments: lit.split("/").filter(Boolean).map((l) => ({ lit: l })), dir: "/", isApi: true, fileExt });
  const csrfTable = {
    routes: [
      api("routes/api/plain.ts", "/api/plain"),
      api("routes/api/strict.ts", "/api/strict"),
      api("routes/api/hook.ts", "/api/hook"),
      api("routes/feed.xml.ts", "/feed.xml", "xml"),
      { file: "routes/todos.tsx", segments: [{ lit: "todos" }], dir: "/", isApi: false },
    ],
    layouts: [],
    middleware: [{ prefix: "", file: "routes/_middleware.ts" }],
  };
  const csrfEnv = { ...env, routeTable: async () => csrfTable, importModule: async (file) => csrfModules[file] };
  const send = (method, path, headers = {}) =>
    handleRequest(csrfEnv, {
      method,
      url: new URL(`http://app.test${path}`),
      headers: { host: "app.test", ...headers },
      readBody: async () => new Uint8Array(),
      version: 1,
    });
  const evil = { origin: "https://evil.test" };
  const action = await send("POST", "/todos", evil);
  const rejected = await send("POST", "/api/plain", evil);
  check("csrf: cross-site API POST is rejected (403)", rejected.status === 403);
  check(
    "csrf: the API rejection is the page action's response (status, headers, body)",
    action.status === 403 && JSON.stringify([rejected.status, rejected.headers, rejected.body]) === JSON.stringify([action.status, action.headers, action.body]),
  );
  for (const m of ["PUT", "PATCH", "DELETE"]) check(`csrf: cross-site API ${m} is rejected (403)`, (await send(m, "/api/plain", evil)).status === 403);
  check("csrf: Origin null is rejected (403)", (await send("POST", "/api/plain", { origin: "null" })).status === 403);
  check("csrf: Sec-Fetch-Site cross-site without Origin is rejected (403)", (await send("POST", "/api/plain", { "sec-fetch-site": "cross-site" })).status === 403);
  check("csrf: same-origin API POST is allowed", (await send("POST", "/api/plain", { origin: "http://app.test" })).status === 200);
  check("csrf: Sec-Fetch-Site same-origin without Origin is allowed", (await send("POST", "/api/plain", { "sec-fetch-site": "same-origin" })).status === 200);
  check("csrf: POST without Origin or Sec-Fetch-Site (curl, server) is allowed", (await send("POST", "/api/plain")).status === 200);
  check("csrf: cross-site GET is unaffected", (await send("GET", "/api/plain", evil)).status === 200);
  check("csrf: cross-site OPTIONS is unaffected", (await send("OPTIONS", "/api/plain", evil)).status === 200);
  check("csrf: `csrf = true` still rejects (403)", (await send("POST", "/api/strict", evil)).status === 403);
  check("csrf: `csrf = false` accepts a cross-site POST", (await send("POST", "/api/hook", evil)).status === 200);
  check("csrf: a file route rejects a cross-site POST (403)", (await send("POST", "/feed.xml", evil)).status === 403);
  check("csrf: a file route still answers a cross-site GET", (await send("GET", "/feed.xml", evil)).status === 200);
  mwRuns = 0;
  await send("POST", "/api/plain", evil);
  check("csrf: middleware runs before the check, as for actions", mwRuns === 1);
}

// ctx.routePath, and the aliases removed in 0.20.0 (`export const middleware`, lowercase API
// method exports): each is an error naming the new form, not a silent change.
{
  const seen = [];
  const mods = {
    "routes/photo/[id].tsx": { default: () => h("p", null, "photo") },
    "routes/api/r.ts": { GET: (ctx) => ctx.json({ routePath: ctx.routePath }) },
    "routes/api/lower.ts": { get: () => ({ ok: true }), POST: () => ({ ok: true }) },
    "routes/old/_middleware.ts": { middleware: () => new Response("old", { status: 401 }) },
    "routes/_middleware.ts": { default: (ctx) => void seen.push(ctx.routePath) },
  };
  const t = {
    routes: [
      { file: "routes/photo/[id].tsx", segments: [{ lit: "photo" }, { param: "id" }], dir: "/photo", isApi: false },
      { file: "routes/api/r.ts", segments: [{ lit: "api" }, { lit: "r" }], dir: "/api", isApi: true },
      { file: "routes/api/lower.ts", segments: [{ lit: "api" }, { lit: "lower" }], dir: "/api", isApi: true },
    ],
    layouts: [],
    middleware: [
      { prefix: "", file: "routes/_middleware.ts" },
      { prefix: "/old", file: "routes/old/_middleware.ts" },
    ],
  };
  const errors = [];
  const e = {
    ...env,
    routeTable: async () => t,
    importModule: async (file) => mods[file],
    renderError: (err) => (errors.push(String(err?.message ?? err)), { status: 500, headers: {}, body: "error" }),
  };
  const go = (path, extra = {}) => handleRequest(e, { method: "GET", url: new URL(`http://x.test${path}`), headers: {}, version: 1, ...extra });

  const r = await go("/app/api/r", { routePath: "/api/r" });
  check("ctx.routePath is the routed path, without basePath", JSON.parse(r.body).routePath === "/api/r");
  seen.length = 0;
  await go("/photo/1");
  check("ctx.routePath without a front is url.pathname", seen[0] === "/photo/1");

  const { compileI18n } = await import("../packages/nowaki-runtime/server/i18n.mjs");
  const i18nEnv = { ...e, i18n: compileI18n({ i18n: { locales: ["en", "ja"], defaultLocale: "en" }, basePath: "/app" }) };
  seen.length = 0;
  const ja = await handleRequest(i18nEnv, { method: "GET", url: new URL("http://x.test/app/ja/photo/1"), routePath: "/ja/photo/1", headers: {}, version: 1 });
  check("ctx.routePath drops the locale prefix too", ja.status === 200 && seen[0] === "/photo/1");

  errors.length = 0;
  const old = await go("/old/x");
  check("`export const middleware` is refused with an error", old.status === 500 && /export const middleware.*removed in 0\.20\.0.*export default/.test(errors.join(" ")));

  errors.length = 0;
  const lowerGet = await go("/api/lower");
  const lowerPost = await go("/api/lower", { method: "POST" });
  check(
    "a lowercase API method export is refused for every method",
    lowerGet.status === 500 && lowerPost.status === 500 && errors.length === 2 && errors.every((m) => /exports `get`.*uppercase \(`GET`\)/.test(m)),
  );
}

{
  // A CORS preflight (OPTIONS, from any site, unchecked for CSRF) never runs a page action.
  order.length = 0;
  const pre = await req("/blog/act", { method: "OPTIONS", headers: { origin: "http://evil.test", host: "x.test" } });
  check("OPTIONS does not run the action", !order.includes("action") && pre.status !== 303);
  const post = await req("/blog/act", { method: "POST", headers: { origin: "http://x.test", host: "x.test" } });
  check("same-origin POST still runs the action", order.includes("action") && post.status === 303);
}

{
  // Endpoint body caps hold for a streamed body with no Content-Length (a chunked POST on the
  // node adapter), not only against the header: server functions 1 MiB, live events and the
  // revalidate endpoint 64 KiB (the general 10 MiB form cap would otherwise apply).
  const { Readable } = await import("node:stream");
  let pulled = 0;
  const stream = (bytes) => {
    pulled = 0;
    const chunk = Buffer.alloc(16 * 1024, 0x61);
    let left = bytes;
    return Readable.from((function* () {
      while (left > 0) {
        left -= chunk.length;
        pulled += chunk.length;
        yield chunk;
      }
    })());
  };
  const json = { "content-type": "application/json", "x-nowaki-rpc": "1", "x-nowaki-live": "1", authorization: "Bearer s3cret-for-handler-test" };
  const post = (path, bytes, extraEnv = {}) =>
    handleRequest({ ...env, ...extraEnv }, { method: "POST", url: new URL(`http://x.test${path}`), headers: { ...json, host: "x.test" }, req: stream(bytes), version: 1 });
  const fn = await post("/__nowaki/fn", 3 * 1024 * 1024, { serverFunctions: { lookup: async () => null, importModule: async () => ({}) } });
  check(`server function: a streamed 3 MiB body is refused at 1 MiB (413, read ${pulled >> 10} KiB)`, fn.status === 413 && pulled <= 1024 * 1024 + 64 * 1024);
  const live = await post("/__nowaki/live-event", 1024 * 1024, { live: { lookup: async () => null } });
  check(`live-event: a streamed 1 MiB body is refused at 64 KiB (413, read ${pulled >> 10} KiB)`, live.status === 413 && pulled <= 128 * 1024);
  process.env.NOWAKI_REVALIDATE_SECRET = "s3cret-for-handler-test  ";
  const rv = await post("/__nowaki/revalidate", 1024 * 1024);
  check(`revalidate: a streamed 1 MiB body is refused at 64 KiB (413; secret with trailing spaces still matches)`, rv.status === 413 && pulled <= 128 * 1024);
  process.env.NOWAKI_REVALIDATE_SECRET = "   ";
  check("revalidate: a blank secret leaves the endpoint off (404)", (await post("/__nowaki/revalidate", 10)).status === 404);
  delete process.env.NOWAKI_REVALIDATE_SECRET;
}

// Layout metadata (`title`, `lang`, `head`, `htmlAttrs` / `bodyAttrs`, `meta` objects and meta()
// functions): layouts root → leaf, then the page; the nearest module that sets `title` / `lang`
// wins, and within a module `meta.*` beats the plain export.
{
  const { pageMeta } = await import("../packages/nowaki-runtime/server/document.mjs");
  const metaCalls = [];
  const lm = {
    "routes/_layout.tsx": {
      title: "Root",
      lang: "en",
      head: '<link rel="icon" href="/r.ico" />',
      meta: { description: "site", openGraph: { siteName: "Site" } },
      htmlAttrs: { class: "root", lang: "xx" },
      loader: () => "RD",
      default: ({ children }) => h("div", null, children),
    },
    "routes/docs/_layout.tsx": {
      title: "Docs export",
      loader: (ctx) => `docs:${ctx.params.slug ?? "-"}`,
      meta: ({ data, params, url }) => (metaCalls.push({ data, params, path: url.pathname }), { title: `Docs ${data}`, lang: "fr", htmlAttrs: { class: "docs" }, bodyAttrs: { "data-l": "docs" }, openGraph: { type: "article" } }),
      default: ({ children }) => h("section", null, children),
    },
    "routes/broken/_layout.tsx": {
      meta: () => {
        throw new Error("layout meta failed");
      },
      default: ({ children }) => h("main", null, children),
    },
    "routes/index.tsx": { default: () => h("p", null, "home") },
    "routes/docs/[slug].tsx": { default: () => h("p", null, "doc") },
    "routes/docs/own.tsx": { title: "Own", lang: "de", htmlAttrs: { class: "page" }, meta: () => ({ description: "page" }), default: () => h("p", null, "own") },
    "routes/docs/early.tsx": { streaming: "early", default: () => h("p", null, "early") },
    "routes/broken/x.tsx": { default: () => h("p", null, "x") },
    "routes/_404.tsx": { title: "Missing", default: () => h("p", null, "404") },
  };
  const lt = {
    routes: [
      { file: "routes/index.tsx", segments: [], dir: "", isApi: false },
      { file: "routes/docs/own.tsx", segments: [{ lit: "docs" }, { lit: "own" }], dir: "/docs", isApi: false },
      { file: "routes/docs/early.tsx", segments: [{ lit: "docs" }, { lit: "early" }], dir: "/docs", isApi: false },
      { file: "routes/docs/[slug].tsx", segments: [{ lit: "docs" }, { param: "slug" }], dir: "/docs", isApi: false },
      { file: "routes/broken/x.tsx", segments: [{ lit: "broken" }, { lit: "x" }], dir: "/broken", isApi: false },
    ],
    layouts: [
      { prefix: "", file: "routes/_layout.tsx" },
      { prefix: "/docs", file: "routes/docs/_layout.tsx" },
      { prefix: "/broken", file: "routes/broken/_layout.tsx" },
    ],
    middleware: [],
    notFound: "routes/_404.tsx",
  };
  const doc = ({ mod, body, meta }) => JSON.stringify({ ...pageMeta(meta, mod), body });
  const menv = {
    ...env,
    routeTable: async () => lt,
    importModule: async (file) => lm[file],
    renderDocument: doc,
    renderShell: ({ mod, meta }) => ({ head: `${doc({ mod, body: "", meta })}\n`, tail: "" }),
    onError: () => {},
  };
  const get = async (path) => {
    const res = await handleRequest(menv, { method: "GET", url: new URL(`http://x.test${path}`), headers: {}, version: 1 });
    const body = await text(res);
    return { status: res.status, ...JSON.parse(body.split("\n")[0]) };
  };
  const home = await get("/");
  check("layout meta: the root layout's title export is the fallback title", home.title === "Root");
  check("layout meta: the root layout's lang export beats its htmlAttrs.lang", home.lang === "en" && !home.htmlAttrs.includes("lang="));
  check("layout meta: a layout's head and meta object reach the page", home.head.includes('rel="icon"') && home.head.includes('<meta name="description" content="site" />'));

  const d = await get("/docs/intro");
  check("layout meta: a layout's meta() gets its loader's data, params and url", metaCalls.at(-1)?.data === "docs:intro" && metaCalls.at(-1)?.params.slug === "intro" && metaCalls.at(-1)?.path === "/docs/intro");
  check("layout meta: the nearest layout's meta().title wins over its title export and the root's", d.title === "Docs docs:intro");
  check("layout meta: the nearest layout's meta().lang wins", d.lang === "fr");
  check("layout meta: meta() htmlAttrs / bodyAttrs merge after the layouts' exports", d.htmlAttrs.includes('class="root docs"') && d.bodyAttrs.includes('data-l="docs"'));
  check("layout meta: meta() SEO fields merge over the root's (openGraph one level deep)", d.head.includes('og:type" content="article"') && d.head.includes('og:site_name" content="Site"') && d.head.includes('og:title" content="Docs docs:intro"'));

  const own = await get("/docs/own");
  check("layout meta: the page's title and lang win over every layout", own.title === "Own" && own.lang === "de");
  check("layout meta: the page's htmlAttrs merge last", own.htmlAttrs.includes('class="root docs page"'));
  check("layout meta: the page's meta() fields win over the layouts'", own.head.includes('content="page"') && !own.head.includes('content="site"'));

  metaCalls.length = 0;
  const early = await get("/docs/early");
  check("layout meta: early streaming calls a layout's meta() before any loader (data undefined)", early.title === "Docs undefined" && metaCalls.length === 1 && metaCalls[0].data === undefined);

  const broken = await get("/broken/x");
  check("layout meta: a layout meta() that throws is skipped; the page renders", broken.status === 200 && broken.title === "Root" && broken.body.includes("<p>x</p>"));

  const missing = await get("/nope");
  check("layout meta: the 404 page's own title wins over the layouts'", missing.status === 404 && missing.title === "Missing" && missing.lang === "en");
}

// titleTemplate: the nearest layout's frames a title set below it; `false` (a deeper layout or the
// page) turns it off; the template's own layout's title is used as written; Open Graph keeps the
// unframed title; `meta.titleTemplate` beats the export; the 404 page gets the root's.
{
  const { pageMeta } = await import("../packages/nowaki-runtime/server/document.mjs");
  const tm = {
    "routes/_layout.tsx": { title: "Acme", titleTemplate: "%s — Acme", meta: { openGraph: { siteName: "Acme" } }, default: ({ children }) => h("div", null, children) },
    "routes/blog/_layout.tsx": { meta: { titleTemplate: "%s | Blog" }, titleTemplate: "ignored %s", default: ({ children }) => h("div", null, children) },
    "routes/plain/_layout.tsx": { titleTemplate: false, default: ({ children }) => h("div", null, children) },
    "routes/sect/_layout.tsx": { title: "Section", default: ({ children }) => h("div", null, children) },
    "routes/index.tsx": { default: () => h("p", null, "home") },
    "routes/about.tsx": { title: "About", default: () => h("p", null, "about") },
    "routes/dollar.tsx": { title: "Cost $& $1", default: () => h("p", null, "d") },
    "routes/landing.tsx": { meta: { title: "Acme — the fast one", titleTemplate: false }, default: () => h("p", null, "l") },
    "routes/blog/post.tsx": { meta: () => ({ title: "Hello", description: "d" }), default: () => h("p", null, "post") },
    "routes/plain/x.tsx": { title: "Plain", default: () => h("p", null, "x") },
    "routes/sect/x.tsx": { default: () => h("p", null, "s") },
    "routes/_404.tsx": { title: "Not found", default: () => h("p", null, "404") },
  };
  const lit = (...parts) => parts.map((l) => ({ lit: l }));
  const tt = {
    routes: [
      { file: "routes/index.tsx", segments: [], dir: "", isApi: false },
      { file: "routes/about.tsx", segments: lit("about"), dir: "", isApi: false },
      { file: "routes/dollar.tsx", segments: lit("dollar"), dir: "", isApi: false },
      { file: "routes/landing.tsx", segments: lit("landing"), dir: "", isApi: false },
      { file: "routes/blog/post.tsx", segments: lit("blog", "post"), dir: "/blog", isApi: false },
      { file: "routes/plain/x.tsx", segments: lit("plain", "x"), dir: "/plain", isApi: false },
      { file: "routes/sect/x.tsx", segments: lit("sect", "x"), dir: "/sect", isApi: false },
    ],
    layouts: [
      { prefix: "", file: "routes/_layout.tsx" },
      { prefix: "/blog", file: "routes/blog/_layout.tsx" },
      { prefix: "/plain", file: "routes/plain/_layout.tsx" },
      { prefix: "/sect", file: "routes/sect/_layout.tsx" },
    ],
    middleware: [],
    notFound: "routes/_404.tsx",
  };
  const tenv = {
    ...env,
    routeTable: async () => tt,
    importModule: async (file) => tm[file],
    renderDocument: ({ mod, body, meta }) => JSON.stringify({ ...pageMeta(meta, mod), body }),
  };
  const title = async (path) => {
    const res = await handleRequest(tenv, { method: "GET", url: new URL(`http://x.test${path}`), headers: {}, version: 1 });
    return JSON.parse(res.body);
  };
  check("titleTemplate: frames a page's title", (await title("/about")).title === "About — Acme");
  check("titleTemplate: the template's own layout's title is used as written", (await title("/")).title === "Acme");
  check("titleTemplate: `$` in a title is kept as written", (await title("/dollar")).title === "Cost $& $1 — Acme");
  check("titleTemplate: a page's `false` turns it off", (await title("/landing")).title === "Acme — the fast one");
  const post = await title("/blog/post");
  check("titleTemplate: the nearest layout's wins, meta.titleTemplate over the export", post.title === "Hello | Blog");
  check("titleTemplate: Open Graph keeps the unframed title", post.head.includes('og:title" content="Hello"'));
  check("titleTemplate: a deeper layout's `false` turns it off", (await title("/plain/x")).title === "Plain");
  check("titleTemplate: a deeper layout's own title is framed by the root's", (await title("/sect/x")).title === "Section — Acme");
  check("titleTemplate: the 404 page gets the root's", (await title("/nope")).title === "Not found — Acme");
}

// A page loader that returns a result (ctx.redirect() / json() / html() / text(), a Response)
// answers with it: the page and its meta() never run, also when the page wouldn't throw on it.
{
  const rendered = [];
  const page = (name, loader, extra = {}) => ({
    loader,
    meta: () => (rendered.push(`meta ${name}`), {}),
    default: ({ data }) => (rendered.push(name), h("p", null, String(data?.title ?? "page"))),
    ...extra,
  });
  const lm = {
    "routes/redir.tsx": page("redir", (ctx) => ctx.redirect("/login", 303)),
    "routes/json.tsx": page("json", (ctx) => ctx.json({ ok: true }, { status: 201 })),
    "routes/text.tsx": page("text", (ctx) => ctx.text("plain")),
    "routes/resp.tsx": page("resp", () => new Response("gone", { status: 410, headers: { "x-r": "1" } })),
    "routes/stream.tsx": page("stream", (ctx) => ctx.redirect("/s"), { streaming: true }),
    "routes/data.tsx": page("data", () => ({ title: "Data" })),
  };
  const lt = {
    routes: Object.keys(lm).map((file) => ({ file, segments: [{ lit: file.slice(7, -4) }], dir: "", isApi: false })),
    layouts: [],
    middleware: [],
  };
  const lenv = { ...env, routeTable: async () => lt, importModule: async (f) => lm[f] };
  const get = (p) => handleRequest(lenv, { method: "GET", url: new URL(`http://x.test${p}`), headers: {}, version: 1 });
  const redir = await get("/redir");
  check("loader result: ctx.redirect() answers with the redirect", redir.status === 303 && redir.headers.location === "/login");
  const json = await get("/json");
  check("loader result: ctx.json() answers with its body and status", json.status === 201 && json.body === '{"ok":true}' && json.headers["content-type"].startsWith("application/json"));
  const txt = await get("/text");
  check("loader result: ctx.text() answers with the text", txt.status === 200 && txt.body === "plain");
  const resp = await get("/resp");
  check("loader result: a Response answers with its status, headers and body", resp.status === 410 && resp.headers["x-r"] === "1" && (await text(resp)) === "gone");
  const streamed = await get("/stream");
  check("loader result: streaming = true redirects before the shell", streamed.status === 302 && streamed.headers.location === "/s");
  check("loader result: neither the page nor its meta() ran", rendered.length === 0);
  const data = await get("/data");
  check("loader result: plain data still renders the page", data.status === 200 && data.body.includes("<p>Data</p>") && rendered.includes("data"));
}

if (failures) {
  console.error(`${failures} failure(s)`);
  process.exit(1);
}
console.log("handler: all checks passed");
