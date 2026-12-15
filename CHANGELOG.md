# Changelog

All notable changes to Nowaki are recorded here. Format follows
[Keep a Changelog](https://keepachangelog.com/); versions follow
[SemVer](https://semver.org/). Nowaki is **0.x alpha**: minor versions may carry
breaking changes (documented per entry), patch versions do not. From 1.0.0 the
policy in [docs/STABILITY.md](./docs/STABILITY.md) applies.

The npm version and the milestone codename are offset — each release bundles a
milestone's worth of work; the codename is noted per entry.


## [Unreleased]

### Added
- **`ctx.notFound()`** ([RFC 0239](./rfcs/0239-loader-not-found.md)): return or throw it from a
  page loader, an action or a middleware to answer with the app's `_404.tsx` (or the built-in
  404 page) and status 404, as for a URL no route matches. The page and its `meta` don't run.
  In an API or file route it answers a plain-text `404 Not Found`. After a `streaming = "early"`
  shell, the 404 page renders in place of the page.

### Fixed
- **A page loader that returns `ctx.redirect()`, `ctx.json()` / `html()` / `text()` or a
  `Response` answers with it.** The page used to render with the result object as its `data`
  (status 200). A redirect still happened when the page threw on that object, which hid the bug
  in most apps. This is what the data guide and `PageProps` (which leaves these results out of
  `data`) already described. `streaming = "early"` pages are unchanged: their headers are sent
  before the loader runs.

### Security
- **Updated the `serde_json` crate to 1.0.157** in `Cargo.lock` to address `RUSTSEC-2026-0649`,
  `RUSTSEC-2026-0650` and `RUSTSEC-2026-0659`.

## [1.0.0-rc.3] — 2026-11-30 · release candidate

Packages: `nowaki`, `@nowaki-dev/runtime`, `create-nowaki` / `create-nowaki-app` 1.0.0-rc.3 on
the npm `next` tag (crates.io: `nowaki` 1.0.0-rc.3); `nowaki-core` 0.20.2 (internal, pinned
exactly, unchanged); `@nowaki-dev/markdoc` 1.0.0-rc.2 on `next` (updates `@markdoc/markdoc` to
0.5.13).

Additive changes to the frozen API (`api/`: `cors` in `nowaki.config` and `<Link prefetch>`),
so this release candidate restarts the 14-day stability window before 1.0.0 (docs/STABILITY.md).

### Added
- **General CORS middleware** — opt-in `cors` in `nowaki.config` (`origins`, `methods`,
  `headers`, `credentials`, `maxAge`). Browsers get `Access-Control-*` on app routes and API
  handlers; `OPTIONS` preflight is answered when `Origin` and `Access-Control-Request-Method` are
  present. Framework paths (`/__nowaki/*`, `/_nowaki/*`) never get CORS headers. Cross-origin
  writes still pass the existing same-origin / CSRF checks.
- **`<Link prefetch>` fetches that page when the link is in the viewport.** A plain
  `<a data-nowaki-prefetch>` does the same. Links without it still prefetch only on hover or
  touch, and a page that never shows one does not download the router any sooner. Save-Data
  and 2g connections skip the viewport fetch. A page with no islands has no client router, so
  there is nothing to prefetch with.

### Security
- **Updated the `url` crate to 2.5.9** in `Cargo.lock` to address `RUSTSEC-2026-0592`.

### Documentation
- The upgrade guide and `nowaki upgrade` docs now run the target version's CLI
  (`npx nowaki@1.0.0 upgrade --to 1.0.0`, `npx nowaki@next upgrade --to next`). The installed
  CLI reports with its own, older checks; the 0.20.0 one stops on a catch-all page exporting
  `head` (fixed in 1.0.0-rc.2).

## [1.0.0-rc.2] — 2026-11-15 · release candidate

Packages: `nowaki`, `@nowaki-dev/runtime`, `create-nowaki` / `create-nowaki-app` 1.0.0-rc.2 on
the npm `next` tag (crates.io: `nowaki` 1.0.0-rc.2); `nowaki-core` 0.20.2 (internal, pinned
exactly); `@nowaki-dev/markdoc` stays 1.0.0-rc.1. No change to the frozen API (`api/`), so the
release-candidate window continues from rc.1.

Fixes found by running nowaki.dev on rc.1: `nowaki upgrade` no longer misreads a catch-all page
exporting `head` as a lowercase method export (which blocked the upgrade); static `_redirects` /
`_headers` cover both trailing-slash forms; highlighted code follows the page's color scheme.

### Fixed
- **`nowaki upgrade --check` no longer flags a catch-all page's `export const head`.** The
  readiness report took the dots of `[...slug]` (and `[[...slug]]`) for a file route's
  extension, so `routes/docs/[...slug].tsx` exporting its document head was reported as a
  lowercase `head` method to rename to `HEAD`, which stopped `nowaki upgrade --to <version>`.
  It now decides page vs. file route as the runtime does (`feed.xml.ts`, `[card].png.ts`: an
  extension after any `]`). The runtime itself already classified these files correctly.
- **Static output: config redirects, rewrites and headers match with and without a trailing
  slash.** Cloudflare Pages and Netlify match `_redirects` / `_headers` paths exactly, while the
  servers ignore the slash, so a redirect from `/docs/routing` answered 404 at `/docs/routing/`.
  Under `trailingSlash: "ignore"` (the default) a source is now written in both forms; under
  `"always"` / `"never"` the rule is written for the canonical form and the other form redirects
  to it (308), as the servers do. Sources ending in a file name (`/feed.xml`) or a splat, and
  `/`, are written once.
- **Highlighted code follows the page's color scheme.** Markdown and MDX code blocks were
  always GitHub light (a white box on a dark site). Each inline color is now followed by
  `light-dark(<light>, <dark>)` with a GitHub-dark counterpart, so a page with `color-scheme:
  dark` (or `light dark` and a dark OS) gets dark code blocks. A page without `color-scheme`, and
  a browser without `light-dark()`, renders exactly as before (the light declaration comes
  first). No new option; see docs/guides/content.md.

## [1.0.0-rc.1] — 2026-11-15 · release candidate

Packages: `nowaki`, `@nowaki-dev/runtime`, `create-nowaki` / `create-nowaki-app` and
`@nowaki-dev/markdoc` 1.0.0-rc.1 on the npm `next` tag (crates.io: `nowaki` 1.0.0-rc.1);
`nowaki-core` 0.20.1 (internal, pinned exactly). Install with `npm create nowaki@next`, or
`nowaki upgrade --to next` in an app.

The first release candidate for 1.0. The public API is the one frozen in 0.20.0 (`api/`,
docs/STABILITY.md); this release adds no breaking change. It fixes what the 1.0 docs work
found: layouts honor `title` / `lang` / `meta()` as their types say, the Vercel function and
`dist/server/package.json` carry the app's own server packages, a few type gaps, live events on
Vercel / Cloudflare require `NOWAKI_LIVE_SECRET`, and `nowaki upgrade` works for apps from
before 0.19.3 and on Windows. It also ships the documentation: `docs/reference/` (generated),
guides, deploy pages, troubleshooting, and the 0.x → 1.0, Next.js and Astro guides.
`@nowaki-dev/markdoc` moves to the 1.0 line and accepts the 1.0 release candidates of the
runtime.

1.0.0 follows after at least 14 days with no change to `api/`, real apps on the release
candidate, and the 1.0 benchmark run.

### Upgrade notes
- **Live islands on the cloudflare and vercel adapters need `NOWAKI_LIVE_SECRET`.** Without it
  `POST /__nowaki/live-event` now answers 503 (logged once per instance, naming the variable)
  instead of signing with a random key per isolate or function instance, so events worked or
  failed depending on which instance answered. Pages still render, live islands included (their
  first HTML). Set it to a long random value in the deployment (`wrangler secret put
  NOWAKI_LIVE_SECRET`, a Vercel environment variable); `nowaki build --adapter cloudflare|vercel`
  reminds you when the app has live islands. `nowaki dev`, `nowaki start` and the node / bun /
  deno adapters keep working without it (one long-lived process), with the startup warning.
- **`<form action={serverFn}>` type-checks with `"jsxImportSource": "@nowaki-dev/runtime"`** in
  tsconfig.json, which new apps get. In an existing app, change `"jsxImportSource": "preact"`
  to it; nothing else changes (Nowaki's transform always uses `preact/jsx-runtime`).

### Security
- **The cloudflare and vercel adapters refuse live events without `NOWAKI_LIVE_SECRET`** (see
  Upgrade notes). Earlier releases only warned at startup and then signed live state with a key
  of each instance's own. A Worker binding named `NOWAKI_LIVE_SECRET` counts too, also without
  `populate_process_env`. On Vercel this applies when `VERCEL=1` (createApp
  `requireLiveSecret`).

### Docs
- **API reference in `docs/reference/`, generated from the source.** `scripts/gen-reference.mjs`
  writes one page per `@nowaki-dev/runtime` subpath and `@nowaki-dev/markdoc` entry point
  (every declaration with its signature and JSDoc, cross-linked), plus route and island module
  exports, file conventions, `nowaki.config` keys, CLI commands and flags, environment
  variables, endpoints, headers and cookies, and client events and attributes, from the
  `.d.ts` files, the `api/` snapshots and `scripts/gen-reference-data.mjs`. CI fails when the
  pages are out of date (`node scripts/gen-reference.mjs --check`).
- JSDoc added for the type members that had none (`CookieOptions`, `ResponseInit`,
  `LayoutProps`, `ServerFnError`, `LinkProps`, config rules, `GoogleFont`, `SessionConfig`,
  the markdoc `Schema`). `LayoutModule` now says what a layout's `meta`, `title`, `head` and
  `lang` exports do (all of them apply since the layout fix under Fixed).
- Guides, deploy pages and troubleshooting in the repo, for 1.0: `docs/README.md` (an index of
  the guides, deploy pages, reference, migration guides and policies); `docs/guides/` with one
  task-oriented guide per feature area (routing, data, layouts and middleware, islands,
  Jetstream, content, images and fonts, SEO, routing config, i18n, sessions and env, caching,
  View Transitions, observability, security, dev experience, plugins), each with examples from
  `examples/hello` and `examples/gallery`; `docs/deploy/` with a page per adapter (node, bun,
  deno, cloudflare, vercel, static) and for `nowaki start` (Docker, a reverse proxy, several
  instances), plus a table of what works on which target; and `docs/troubleshooting.md` with
  the error messages users hit, their cause and the fix.
- `docs/upgrade-to-1.0.md`: upgrading an app from any 0.x release to 1.0, by release (0.17
  to 0.20 in detail), with code before and after and what `nowaki upgrade --check` reports for
  each change; 1.0.0 adds no breaking change beyond 0.20.0, and the release-candidate phase.
- `docs/migrate-from-nextjs.md`: moving a Next.js App Router app to Nowaki, written from the
  Next.js and Nowaki versions of the `benchmarks/compare` blog: files, layouts, loaders,
  `staticPaths`, ISR and `revalidatePath` / `revalidateTag`, islands, actions and server
  functions, API routes, middleware, metadata, `<Link>`, `<Image>`, env vars, `next.config`,
  deployment, what has no equivalent, and a Remix mapping.
- `docs/migrate-from-astro.md` checked against 0.20: `defineConfig`, the CSP nonce rule for
  inline scripts (`nonce()` in `meta()`), `ctx.formData()`, `ctx.routePath`, uppercase method
  exports, `fonts` keys, and a new content collections section.
- README: the 0.20 status (API frozen) and features, and links to `docs/`, STABILITY, SUPPORT and
  the migration guides. ROADMAP: where 0.20.0 leaves 1.0, the done v1.0 items ticked, and the
  deferred list moved to "1.x candidates". The scaffolded app's AGENTS.md covers
  `nowaki upgrade --check`, `PORT` / `--host`, `_500`, default exports, `FormData` uploads and
  `.env.local`. SUPPORT.md and SECURITY.md name the supported 0.x line as 0.20.x, and SUPPORT.md
  lists the Node versions CI runs (22, 24 and 26).

### Fixed
- `nowaki upgrade` runs npm, pnpm and yarn on Windows: they are `.cmd` shims there, which the CLI
  didn't find by their bare name, so every install failed with "failed to start npm".
- **`nowaki upgrade --to <version>` no longer refuses an app from before 0.19.3.** The CLI and
  the runtime were released at different versions then, and the readiness report listed the
  mismatch (say `nowaki 0.18.2` and `@nowaki-dev/runtime 0.17.2`) as "must change", so
  nothing was installed, while its fix was to run `nowaki upgrade`. When the upgrade installs
  both packages, the report now lists the mismatch under "Fixed by this upgrade" (with
  `--check`: "Fixed by `nowaki upgrade --to <version>`") and it doesn't stop the install.
  The mismatch is also found from the package.json ranges when nothing is installed.
- `nowaki upgrade` installs both `nowaki` and `@nowaki-dev/runtime` at the target version
  when the app has them in package.json or in node_modules, each in the section it is in
  (the runtime is no longer skipped when it is in devDependencies), so the two end on the
  same version.
- **Layouts' `title`, `lang` and `meta()` apply**, as `LayoutModule` and `api/route-exports.txt`
  say. A layout's `title` / `lang` exports were never read, and a layout's `meta` function never
  ran (only a `meta` object did, for the SEO tags and a fallback title). Pages now combine root
  layout → nested layouts → page on every server (dev, start, the adapters, prerender): `title`
  and `lang` come from the page, else the nearest layout setting one (in each module `meta.*`
  wins over the plain export; any `lang` wins over the i18n locale, which wins over
  `htmlAttrs.lang`); each layout's `head` (its `meta.head` first) goes before the page's;
  `htmlAttrs` / `bodyAttrs` and the SEO fields merge root → page, the page winning. A layout's
  `meta()` gets `{ data, params, url }` with its own loader's data (undefined under
  `streaming = "early"`). `meta` objects are read once per module; a `meta()` that throws is
  now logged (and skipped, as before). `_404` / `_500` pages get their own `meta`, and their
  `title` export now wins over a layout's meta title.
- **The generated sitemap.xml honors a layout's `meta.robots`.** A noindex `robots` in a
  layout's `meta` object now leaves the pages under it out of the sitemap, as it already marks
  their documents noindex. The page's own `robots` wins, then the nearest layout's (root →
  nested → page, like the document metadata); `meta` functions aren't run for the sitemap.
- **Types:** `Live<S>` takes a room island (`room` / `shared`) without `state` (`state` is
  optional now; plain live islands still set it); `PageProps<typeof loader>` leaves
  `ctx.redirect()` / `json()` / `html()` / `text()` results and `Response`s out of `data`;
  `route("/x/[id]", { id })` compiles before the first `nowaki typegen`; `<form action={fn}>`
  with a server function compiles (the new `@nowaki-dev/runtime/jsx-runtime` types, see
  Upgrade notes). `scripts/types-test.mjs` type-checks these cases in CI.
- **Docs:** `ApiHandler` documents the `{ status, headers, body }` object a handler may return,
  and that any returned object with a `status` or `body` key is read as one (wrap such data, or
  use `ctx.json()`). `<meta name="nowaki-live" content="ws|post">` (pins the live transport) is
  listed as stable in `api/client.txt`.
- **`nowaki dev` on Windows:** editing a module an island imports (a `lib/` util) updates the
  island in place with its state kept, as on macOS and Linux, instead of reloading the page.
  Windows reports a directory as modified whenever a file in it is written, and the watcher
  passed that directory on as a changed path, which forced a full reload. A content or
  metadata change of a directory is now ignored (a directory created, renamed or removed still
  counts). CI runs the HMR browser test on Windows too.
- **The app's own server packages in the deploy output.** The server build leaves npm imports
  as bare specifiers, but the deploy output carried only the runtime packages: on Vercel an app
  importing `zod` in `env.ts`, a database client in a loader, or `@markdoc/markdoc` through the
  Markdoc plugin failed to start (CI ran the function inside the app, where the app's
  node_modules resolved it), and `cd dist/server && npm install --omit=dev` left those packages
  out on the node, bun and deno adapters. The server build now lists the packages its output
  imports, statically or by a string-literal `import()`, in `dist/server/server-deps.json` (Node
  built-ins, with or without `node:`, left out), and:
  - **vercel** copies each of them into the function with the packages they need
    (`dependencies`, plus installed `optionalDependencies` and non-optional
    `peerDependencies`), resolved from each package's real directory so pnpm installs work, a
    conflicting version nested under the package that needs it. Packages are copied as
    installed: a native addon (`.node`) must have been built for Linux x64, and the build warns
    when it copies one.
  - **node / bun / deno** list them in `dist/server/package.json`: a registry package at its
    installed version, a remote spec (`npm:`, git, a URL) as the app declares it, and a
    `file:` / `link:` package copied to `dist/server/vendor/` and listed as `file:./vendor/...`.
    A `workspace:` package is listed by its version, so it has to be published.
  - **cloudflare** needed nothing: wrangler bundles the worker from `dist/worker`, inside the
    app, so it already included them.
  Builds whose server code imports no other package copy and list nothing more. CI now runs the
  Vercel function from a copy outside the app (`e2e-adapters.sh`, `gallery-e2e.mjs`), and
  `scripts/server-deps-e2e.mjs` checks a generated app with a `file:` package, `zod`, a dynamic
  import and two versions of one package, on dist/ and the function copied out of the app.

## [0.20.0] — 2026-11-14 · API freeze (the last breaking release before 1.0)

Packages: `nowaki` / `nowaki-core`, `@nowaki-dev/runtime`, `create-nowaki` /
`create-nowaki-app`, all 0.20.0; `@nowaki-dev/markdoc` 0.2.0 (it now peers on
`@nowaki-dev/runtime` and uses its `NowakiPlugin` type). `nowaki-core` is internal from
here on, on its own 0.x version line, pinned exactly by `nowaki`.

The public API is frozen from this release: what is covered is listed in `api/` and
described in docs/STABILITY.md, and CI refuses a removal or change to it without the
`breaking` label. Next come `1.0.0-rc.N` releases on the npm `next` tag, then 1.0.0. This
release makes the breaking cleanups that had to land before the freeze, ships the
pre-1.0 security review, and moves releases to one tag-driven workflow with provenance.
Run `nowaki upgrade --check` in an app to list what it needs to change.

### Upgrade notes
- **Breaking: `nowaki dev` and `nowaki start` read `PORT`.** Without `--port` they listen on
  `PORT` (as the node / bun / deno adapters already did), else 3000. If `PORT` is set in
  your environment for something else, pass `--port`. An invalid `PORT` is an error.
- **Breaking: `--host` takes an optional address** on `nowaki dev` and `nowaki start`:
  `--host` alone still listens on all interfaces (`0.0.0.0`), `--host 10.0.0.5` on one
  address. The flag wins over `NOWAKI_HOST`, which `nowaki dev` now reads too (default
  `127.0.0.1`). A word right after `--host` is read as the address, so write
  `nowaki dev my-app --host` (directory first) instead of `nowaki dev --host my-app`; the
  CLI stops with that hint when the value is a directory.
- **Breaking: the CLI refuses a `@nowaki-dev/runtime` of another major**, not only an older
  one (on 0.x a minor counts as a major, so CLI 0.20.x refuses runtime 0.21.0). Prereleases
  are ordered as SemVer says (`1.0.0-rc.1` < `1.0.0-rc.2` < `1.0.0`), so CLI 1.0.0 refuses a
  1.0.0-rc runtime. Install the same version of `nowaki` and `@nowaki-dev/runtime`; the error
  names both versions and the command to fix it.
- **Breaking: `ctx.formData()` always returns `FormData`.** Urlencoded bodies used to return
  `URLSearchParams`. Both media types now return `FormData`, as the platform `Request.formData()`
  does. `form.get()` is `string | File | null`. Read text with `String(form.get("x") ?? "")`.
  Methods that exist only on `URLSearchParams` (`toString()`, `sort()`) need rewriting. This is
  not a patch-level change.
- **`NOWAKI_FORM_BODY_LIMIT` (default 10 MiB)** now applies to **`bodyText()` and `bodyJson()`** on
  every runtime (not only multipart). JSON API routes must stay under the form limit when handlers
  read the body through these helpers, or read the raw stream another way. Server functions
  (`NOWAKI_FN_BODY_LIMIT`), live events and the revalidate endpoint use their own caps.
- **Breaking: unknown top-level `nowaki.config` keys are an error.** They used to be ignored, so a
  typo (`basepath: "/app"`) did nothing. `nowaki dev` / `build` / `prerender` now stop with
  `unknown top-level key "basepath". Did you mean "basePath"?` and the list of keys (`site`,
  `fonts`, `basePath`, `trailingSlash`, `redirects`, `rewrites`, `headers`, `i18n`, `images`,
  `plugins`). Nested keys already threw; they get the same hint. Who: apps whose config has any
  other key (a leftover, or app settings kept in the same object). How: fix the typo, or move
  your own settings out of the default export (a named export is fine, it isn't read). `plugins`
  must now be an array.
- **Breaking: `fonts` entries are validated, with one shape per kind.** A Google font is
  `{ family, provider: "google", weights?, styles?, subsets? }`; a local font is
  `{ family, src: "<file>", weight?, style? }` or `{ family, src: [{ path, weight?, style? }] }`;
  both take `fallback`, `variable`, `display` and `preload`. Unknown keys, and keys of the other
  kind (`weights` on a local font, `weight` on a Google one, `subsets` on a local one, `weight` /
  `style` beside an `src` array), are an error naming the right key, as are invalid values
  (`style` other than `"normal"` / `"italic"`, `display` outside the CSS keywords, a `variable`
  that isn't `--name`). Before, such keys were silently ignored. Who: apps with `fonts` using a
  key of the other kind. How: use the key the error names (a local font with several weights
  becomes an `src` array, one entry per file).
- **Breaking: `routes/_error.tsx` is no longer the server error page.** It was an undocumented
  alias of `_500.tsx`, easy to confuse with `error.tsx` (the client navigation boundary). A file
  named `_error.*` under `routes/` now fails `nowaki build` and every request in `nowaki dev` with
  "rename it to `_500`". How: rename `routes/_error.tsx` to `routes/_500.tsx`.
- **Breaking: `export const middleware` in `_middleware` is no longer read.** Use
  `export default`. A `_middleware` module with only the named export now fails the requests it
  covers with an error saying so (it used to run).
- **Breaking: `export const config` in nowaki.config is no longer read.** Use `export default`
  (or `export default defineConfig({...})`). A config module with only the named export fails
  `nowaki dev` / `build` with an error saying so.
- **Breaking: API method exports are uppercase only.** `export function get` (or `post`, `put`,
  `patch`, `delete`, `head`, `options`) used to answer like `GET`. A route module with a lowercase
  method export now fails every request with an error naming the uppercase export, instead of
  answering 405 or falling through to `default`. How: rename `get` to `GET` and so on.
- **Types: the root i18n helpers have the `/navigation` types.** `getLocale`, `href`,
  `localePath` and `setLocale` from `@nowaki-dev/runtime` are now typed by `navigation.d.ts`
  (they were always the same functions): `href(route(...))` and `localePath(route(...))` return
  `Href`, so they can be passed to `<Link href>`. Code that assigned the result to `string`
  still compiles.
- **`setServerEnv` is no longer exported from `@nowaki-dev/runtime/env/server`.** It was an
  undeclared internal (startup calls it to fill `env`); it moved to an internal module. Apps never
  needed it: `env` is filled before app code runs.
- **`@nowaki-dev/markdoc` takes `@nowaki-dev/runtime` as a peer** (`>=0.20.0 <2`) for the shared
  `NowakiPlugin` type, which it re-exports.
- **Production `_500` pages get an empty `error.message`.** It used to carry the thrown error's
  message, which can name files, queries or secrets. The error is still logged (and passed to
  `onError`); dev keeps the stack. A `_500` page that branches on the message should read
  `url` (also passed to the page) or log instead.
- **The node, bun and deno adapters no longer trust `x-forwarded-host` / `x-forwarded-proto` when
  `Host` is a loopback name.** Behind a reverse proxy on the same machine (nginx
  `proxy_pass http://localhost:3000`) that forwards the public host in `x-forwarded-host`, set
  `NOWAKI_TRUST_PROXY=1` (as SECURITY.md already advised), or forward `Host` itself; otherwise
  `ctx.url` names the loopback host and same-origin POSTs from the public site are rejected.
  `nowaki start` and `nowaki dev` are unaffected (their sidecars still trust the Rust hop).
- **`nowaki dev --host` refuses public host names.** It answers IP addresses, `localhost`,
  `*.localhost` and `*.local` names; to open the dev server through another name (a tunnel, a
  `/etc/hosts` alias), list it in `NOWAKI_DEV_ALLOWED_HOSTS` (comma-separated, `*` for any).
- **`/@fs/` refuses more credential files** (`.npmrc`, `.dev.vars`, `.netrc`, `.ssh/`, `.aws/`,
  `id_rsa`, `*.p12`, …), and its workspace root is never the home directory or `/`: an app whose
  nearest `.git` was a dotfiles repository in `$HOME` now gets only its own directory (add a
  `pnpm-workspace.yaml` to share a monorepo's `node_modules`).
- **Breaking: under `NOWAKI_CSP`, the nonce goes only on the scripts and styles Nowaki emits.**
  It used to go on every `<script>` / `<style>` in the HTML, so a script that reached the page
  as raw HTML ran under `enforce`. Now an inline `<script>` / `<style>` the app writes as raw
  HTML (an `export const head` string, `dangerouslySetInnerHTML`, Markdown / MDX / Markdoc
  output, `ctx.html()` markup, a `public/` HTML file) gets no nonce: under `enforce` it is
  blocked, under `report-only` it is reported. Nowaki's own tags (the islands runtime, live.js,
  page scripts, the View Transition style, dev's hmr.js) are unaffected, and so are external
  same-origin files, inline `style="…"` attributes and class names. Who: apps with
  `NOWAKI_CSP=enforce` and inline scripts or styles in their own markup. How: put
  `nonce={nonce()}` on the tag (`import { nonce } from "@nowaki-dev/runtime"`), or move the code
  to a file (`export const scripts`, a CSS import, `public/`). A static `export const head`
  string is evaluated once: return the tag from `meta()` instead,
  `` export const meta = () => ({ head: `<style nonce="${nonce()}">…</style>` }) ``. Content
  (Markdown, MDX, Markdoc) that relied on an inline `<style>` should use classes, `style`
  attributes, or a `<style nonce={nonce()}>` in an MDX component. Run with
  `NOWAKI_CSP=report-only` first to see what would be blocked.
- **`nowaki prerender` (and the static adapter) writes pages without a nonce**, also when
  `NOWAKI_CSP` is set: a static file has no per-response nonce, so the one it baked in was the
  same for every visitor. Set a static site's CSP in `_headers` yourself.
- **Breaking: `.env.local` overrides `.env` on the server too.** The server (`nowaki dev` /
  `start`, the adapters, env.ts validation) used to keep the `.env` value of a key both files
  set, while the inlined `import.meta.env.PUBLIC_*` took the `.env.local` one. Both now use one
  order: `.env`, then `.env.local` over it, then the real environment over both. The client
  build also reads `PUBLIC_*` from the environment now (`PUBLIC_API=… nowaki build` inlines
  it; before, only the files were read without an env.ts). `nowaki dev` / `build` / `start` /
  `prerender` read the `NOWAKI_*` settings (`NOWAKI_CSP`, `NOWAKI_TRUST_PROXY`,
  `NOWAKI_SECURITY_HEADERS`, …) from the files as well, so the Rust front and the renderer
  agree; `PORT` and `NOWAKI_HOST` still come only from the environment. Who: apps with a key in
  both files. How: keep the value you want in `.env.local` (or remove it there).
- **`nowaki dev` accepts its HMR and live WebSockets only from its own origin** (dev only). Any
  page on a loopback origin could open `/__nowaki/hmr` and the live socket, so another dev
  server on localhost (another port) could listen to updates or drive live islands. The
  `Origin` must now be the dev server's own port on `localhost` / `127.0.0.1` / `[::1]`, with
  `--host` also an IP address, a `*.local` name or a name from `NOWAKI_DEV_ALLOWED_HOSTS` on
  that port, or equal the request's `Host` (a proxy that keeps `Host`). Who: setups that load
  the dev page from another origin (a second dev server or a proxy on another port that
  rewrites `Host`). How: open the page from the dev server's own address, or keep `Host` in the
  proxy.

### Added
- **`nonce()` from `@nowaki-dev/runtime`**: the CSP nonce for an inline `<script>` / `<style>`
  the app renders on the server (`<style nonce={nonce()}>`), in pages, layouts, `meta()`,
  loaders, actions, middleware and API routes. It returns the render's marker, which the
  response's nonce replaces as the page is sent (also on ISR hits); `""` with `NOWAKI_CSP` off.
  Loading and error boundaries may use it too: the client router gives their tags the page's
  nonce.
- **`nowaki upgrade --to <version>` readiness report.** For a version on a newer major (or
  0.x minor) from 0.20.0 on, `nowaki upgrade` first prints what in the app must change,
  with `file:line` and the fix: `_error.*` route files, `export const middleware` in
  `_middleware`, `export const config` in `nowaki.config`, lowercase method exports in API
  routes, unknown top-level `nowaki.config` keys, `--host <dir>` in package.json scripts, a
  CLI / runtime version mismatch and a Node older than 22. It also lists heuristics to
  review: `ctx.formData()` results used as `URLSearchParams`, API routes with a write
  handler that may need `export const csrf = false` (apps from before 0.19.3), `PORT` in the
  shell or a `.env` file, `engines.node`, and a rustc older than the MSRV. It installs
  nothing while something must change. The new `--check` flag only prints the report (exit
  code 1 when something must change). The report never writes to the app.
- `nowaki upgrade --to` accepts an npm dist-tag (`--to next`), strips a leading `v`, and says
  when the target is a release candidate.
- **`multipart/form-data` in `ctx.formData()`.** Actions, API routes, and middleware can read file
  uploads from a `FormData` body (`File` parts keep `name`, `type`, and bytes). The whole body is
  buffered (same as urlencoded today) with a default cap of 10 MiB (`NOWAKI_FORM_BODY_LIMIT`) on
  `formData()`, `bodyText()`, and `bodyJson()`; oversized `Content-Length` is rejected before read;
  over-limit streamed reads on Node may **reset the connection** before a 413 is sent. Malformed
  multipart maps to **400** instead of a generic 500. `filename*` in multipart follows the platform
  parser (Node 22 rejects the whole body with **400**; newer runtimes may decode RFC 5987 names).
  Treat `File.name` as untrusted either way.
- **Route module types.** `PageModule`, `LayoutModule`, `ApiModule`, `MiddlewareModule` and
  `IslandModule` in `@nowaki-dev/runtime` type every export the runtime reads from a route
  (`revalidate`, `tags`, `streaming`, `csrf`, `budget`, `viewTransition`, `staticPaths`, `meta`,
  `title`, `head`, `lang`, `htmlAttrs`, `bodyAttrs`, `prerender`, `sitemap`, `scripts`, the method
  handlers, `live`, ...), with the new `Revalidate` and `PageScripts` types:
  `export const revalidate: PageModule["revalidate"] = 60`, or `mod satisfies PageModule` from
  another file.
- **`@nowaki-dev/runtime/config`**: `defineConfig()` (an identity function) and the
  `NowakiConfig`, `NowakiPlugin`, `FontConfig` (`GoogleFont` / `LocalFont`), `RedirectRule`,
  `RewriteRule`, `HeaderRule`, `I18nConfig` and `ImagesConfig` types for nowaki.config.
- **`ctx.routePath`** (loaders, actions, middleware, API routes): the path routing used, without
  basePath and the locale prefix (`/gallery/ja/photo/1` → `/photo/1`). **`routePath(url)`** in
  `@nowaki-dev/runtime/navigation` does the same for a browser URL in components and islands.
  `examples/gallery` uses it instead of its own helper.
- Public API surface snapshots in `api/` (runtime and Markdoc `.d.ts` exports per
  subpath, template types, route exports, file conventions, `nowaki.config` keys, CLI
  commands and flags, `create-nowaki` flags, env vars, `/__nowaki/*` endpoints, headers
  and cookies, client events and attributes), generated by `scripts/api-surface.mjs`.
  CI fails when a snapshot is out of date or a new name is unclassified, and from 0.20.0
  when a PR removes or changes a stable entry without the `breaking` label.
  `api/cli.txt` is checked by `cargo test`. See CONTRIBUTING.md § API snapshots.

### Changed
- **`nowaki-core` is on its own 0.x version line** (a literal `version` in its Cargo.toml),
  documented as the CLI's engine and not a supported API, and the `nowaki` crate pins it
  exactly (`=0.19.3`), so `cargo install nowaki` cannot pick a newer, incompatible
  nowaki-core. `scripts/release-check.mjs` now fails on a caret pin instead of warning.
- `nowaki dev` and `nowaki start` bind their port before starting Node, so a taken port fails
  right away with the fix (`--port` / `PORT`). Whether `nowaki dev` is exposed (the `--host`
  Host allowlist applies, the Network URL shown) is read from the bound address: `--host 127.0.0.1`, or
  a `NOWAKI_HOST` that resolves to loopback, keeps the loopback-only Host check. With an
  address that doesn't cover 127.0.0.1, dev also listens on 127.0.0.1 (the renderer calls
  back there, and the MCP endpoint stays loopback-only). The banner shows the bound address.
- **Releases are published by one workflow.** Pushing a `vX.Y.Z` or `vX.Y.Z-rc.N` tag runs
  `release.yml`: a version gate (`scripts/release-check.mjs`: every shared-version file,
  the scaffold template pins, the CHANGELOG section, the `nowaki-core` pin, the lockfiles),
  the five CLI builds, then every npm package, both crates and the GitHub Release. Release
  candidates go to the npm `next` dist-tag and are GitHub prereleases; a release of an older
  major goes to `v<major>-lts`. Versions already on npm or crates.io are skipped, so a failed
  run can be re-run (`gh workflow run release.yml -f tag=vX.Y.Z -f dry_run=false`).
  `publish-npm.yml` is gone; the weekly release dry run is now `release.yml`'s schedule and
  also runs `npm publish --dry-run` and `cargo publish --dry-run`.
- **Supply chain.** npm packages are published with provenance and support npm trusted
  publishing (OIDC); crates support crates.io trusted publishing; the GitHub Release carries
  the binaries with `SHA256SUMS` and GitHub artifact attestations. Tokens keep working until
  the trusted publishers are configured (docs/RELEASING.md, "One-time setup").

### Removed
- `nowaki-core` (internal crate): `asset::parse_query`, `asset::Transform` / `Fmt` and
  `css::css_module_mapping_js`, unused since `?image` replaced the old `?w=&format=` asset
  queries; `asset::optimize` takes no transform. No app-facing change.

### Fixed
- Live islands on streamed pages (`export const streaming`) work in production. The streamed
  shell had no live.js on `nowaki start` or the adapters (`nowaki dev` had it), so their events
  did nothing. The shell now carries it whenever the build has live islands (with none on the
  page it opens no connection): over the WebSocket on `nowaki start`, in POST mode on the
  adapters, and not at all in `nowaki prerender` output, as for other pages.
- `revalidatePath` with a long non-ASCII path under `nowaki start`: a valid path of 2000
  characters encodes to ~30 KB, and it was put in the `x-nowaki-purge` response header anyway,
  past its 8 KB cap. An entry that doesn't fit the header now goes through the token-guarded
  stdout channel, and the header keeps the entries that fit.
- Server functions exported by destructuring (`export const { a, b } = makeFns()`) are found
  like other exports (the client got no proxy for them while the build's chunking saw them),
  and the build's "unvalidated input" warning lists them, since their validation can't be seen.
- A missing runtime file (the runtime isn't installed, or the install is broken) no longer asks
  for "@nowaki-dev/runtime 0.16 or newer" (Google fonts, content collections) or 0.17 (env.ts,
  remote images): the CLI already refuses a runtime of another version, so the error now says
  which file is missing and the `npm install @nowaki-dev/runtime@<version>` that fixes it. The
  node / bun / deno adapters' `dist/server/package.json` pins the CLI's runtime version when
  none is installed, not `^0.6.0`.
- `dist/client/manifest.json` and the server adapters' `dist/server/package.json` are written
  with a JSON serializer: an island file name with a `'` or non-ASCII characters is escaped
  properly. An island file name with `"`, `&`, `<`, `\` or a control character is now a build
  error naming the file: the name goes into the page's `<nowaki-island name>` and is read back
  to find the island's chunks, which those characters break (before, `"` or `\` wrote an
  invalid manifest).
- Server functions and `POST /__nowaki/live-event` answer **413** when the body goes over the
  limit while it is read (a chunked body has no `Content-Length`); they answered 400.
- The `publish()` docs and its warning state what it does on the deploy adapters: nothing (it
  reaches the live connections of the same `nowaki dev` / `nowaki start` process).
- **Node 26:** `module.register()` is deprecated there (DEP0205); the production React alias
  hook (`server/app.mjs`) uses `module.registerHooks()` on Node 26, so `nowaki start` and the
  node adapter print no deprecation warning (which also broke `NOWAKI_LOG=json` output). The
  dev sidecar's loader hooks still use `register()` and print the warning once in `nowaki dev`.
- The Rust front (`nowaki dev` / `nowaki start`) answered a request body that failed to read
  for a reason other than its size (a client that went away, a malformed chunked body) with
  400 "request body too large."; it is now 400 "Bad Request". A non-multipart body over the
  proxy limit (16 MiB, or `NOWAKI_FORM_BODY_LIMIT` when larger) is 413 "Payload Too Large"
  instead of 400, also when `Content-Length` announces it before the body is read.

### Security
- **Server function, live-event and revalidate bodies are capped while streaming.** A chunked
  request with no `Content-Length` was read up to the 10 MiB form limit before the endpoint's own
  cap (1 MiB / 64 KiB / 64 KiB) was checked; now the read stops at that cap (413). The body is
  read once, so a second `formData()` / `bodyText()` no longer hangs on Node.
- **Production `_500` pages no longer receive the error message** (see Upgrade notes).
- **Redirects after an early streaming shell only follow `http(s)` URLs.** A loader redirect to a
  `javascript:` or `data:` URL (an app's `?next=` open redirect) was written into
  `location.replace(...)` and ran; it now goes to the site root.
- **`ctx.url` can't be pointed at another origin by the request.** On the node / bun / deno
  adapters (and the sidecars) a request target like `//evil.test/reset` or
  `http://evil.test/reset` replaced `ctx.url.origin`, and a client's `x-forwarded-host` was
  trusted whenever `Host` was loopback (see Upgrade notes); links built from `ctx.url` (password
  reset mails, canonical URLs without `site`) could name the attacker's host.
- **`nowaki dev --host` blocks DNS rebinding** to the machine's addresses (see Upgrade notes),
  and **`/@fs/` denies more credential files** and never widens to the home directory.
- **Page actions don't run for `OPTIONS`** (a CORS preflight any site can send, which skips the
  same-origin check).
- **The CSP nonce no longer covers HTML injection** (see Upgrade notes). Under `NOWAKI_CSP` each
  render writes a random marker on the tags Nowaki emits, and the CSP layer (`nowaki dev` /
  `nowaki start`, the node / bun / deno / Vercel / Cloudflare adapters) turns only those into the
  response's nonce; raw HTML in the page can't know the marker, so an injected `<script>` /
  `<style>` gets no nonce and `enforce` blocks it. The marker never reaches the browser, and an
  ISR entry (`nowaki start`, the Cloudflare Worker cache) keeps its own while every hit gets a
  fresh nonce. The client router gives a fetched page's tags this document's nonce only when they
  carried that response's nonce (from its CSP header), so a client navigation doesn't nonce
  injected tags either. `islands.js` imports island modules and the router only from where it is
  served (`/_nowaki/`; in dev also `/islands/`), and reads its own `#nowaki-runtime` tag (the last
  one loading it), so an injected `<nowaki-island src>` or `#nowaki-runtime` can't make it load
  another script.
- `nowaki start` sends `public/` HTML files with their ETag under `NOWAKI_CSP` again (their body no
  longer changes per response).
- Hardening: the server function allowlist ignores inherited names (`__proto__`, `toString`);
  `ctx.cookies` has no prototype; a blank or whitespace-padded `NOWAKI_REVALIDATE_SECRET` is
  trimmed (blank leaves the endpoint off).
- **Checks**: `scripts/security-e2e.mjs` sweeps `nowaki start`, the node adapter, the Vercel
  function and the Cloudflare Worker for internal `x-nowaki-*` response headers and for
  `Set-Cookie` on shared-cacheable responses, and runs the session and revalidate checks
  against the Worker. CI runs `cargo deny check` with advisories (allowed unmaintained crates
  listed in `deny.toml` with reasons), audits the `create-nowaki` template's dependencies weekly,
  adds Node 26 to the e2e matrix, and runs the dev toolbar browser test and the lazy hydration,
  live and locale browser tests on Windows. Still Linux / macOS only: the router,
  intercepting-route and gallery tests (they drive Chrome over a CDP pipe, which Chrome on
  Windows doesn't read) and the HMR test (on Windows an edit to a module an island imports
  reloads the page instead of updating the island in place; open).

### Docs
- Stability, support and governance policies for 1.0: `docs/STABILITY.md` (the frozen
  surface, what counts as breaking, deprecation, versioning, Node / Rust / browser support),
  `SUPPORT.md`, SECURITY.md "Supported versions", `GOVERNANCE.md`, `MAINTAINERS.md`, the RFC
  process (`rfcs/`), CONTRIBUTING.md sections on RFCs, breaking changes and releases, and
  refreshed issue and PR templates. The API-route CSRF default is documented as "since 0.19.3"
  (it said 0.19.0, a version the runtime skipped).
- Code comments and the `.d.ts` JSDoc were reviewed for accuracy before the 1.0 API freeze.

## [0.19.3] — 2026-11-12 · "Bora": production and dev experience

Packages: `nowaki` / `nowaki-core`, `@nowaki-dev/runtime`, `create-nowaki` /
`create-nowaki-app`, all 0.19.3 (crates.io, npm). `@nowaki-dev/markdoc` is unchanged
(0.1.0). From this release the CLI, runtime and create-* packages share one version and
are released together; it starts at 0.19.3 because create-* had already published
0.19.2, so the CLI and runtime skip 0.19.0–0.19.2.

Control over what is cached, smooth navigation, visibility into a running app, and edits
that keep their state: `revalidatePath()` / `revalidateTag()` with route `tags`, purging
the `nowaki start` ISR cache and the Vercel and Cloudflare CDNs; opt-in View Transitions;
Server-Timing, JSON logs, OpenTelemetry traces and a health endpoint; HMR that keeps
island state and updates routes and layouts in place; and a dev toolbar backed by the same
data as the dev MCP endpoint. `examples/gallery` meets the v0.19 exit criteria. Everything
is off unless used: the CI perf gate (uncached and ISR req/s, TTFB, build, dev) moved
within noise on every v0.19 PR.

### Upgrade notes
- **Update the CLI and `@nowaki-dev/runtime` together.** The CLI now refuses a runtime
  older than its own version (0.19.3), naming both and the `npm i` fix.
- **Breaking: API routes reject cross-site writes by default (CSRF).** A POST, PUT, PATCH or
  DELETE to an API route (`routes/api/**`) or a file route (`feed.xml.ts`) whose `Origin` is
  another site or `null`, or that has `Sec-Fetch-Site: cross-site` without `Origin`, now gets
  the same 403 `Forbidden` as a page action, before the handler runs (after middleware). Until
  0.18 it was allowed with a one-time warning. GET, HEAD and OPTIONS are unaffected, and so are
  requests with neither header (curl, server-to-server calls, most native apps). Who is
  affected: APIs called from a browser page on another origin (another app of yours, a
  separate frontend, a preview domain), webhooks and payment or OAuth callbacks that a
  provider posts from its own page, and native apps that send an `Origin`. Opt such a route
  out with `export const csrf = false`, and authenticate it with a signature or shared secret
  rather than cookies. `export const csrf = true` is now the default and still accepted. Behind
  a proxy that rewrites `Host`, forward the public host as `x-forwarded-host` (with
  `NOWAKI_TRUST_PROXY=1` where needed), as for actions, or same-origin calls are rejected too.
- **Building Nowaki from source needs Rust 1.97 or newer** (was 1.95), because oxc 0.158
  does. `rust-version` and the MSRV CI job are 1.97. The npm packages are unaffected.

### Added
- **On-demand revalidation.** `revalidatePath(path)` and `revalidateTag(tag)` from
  `@nowaki-dev/runtime` purge ISR pages, and `export const tags` (an array, or a function of
  `{ params, data }`) tags them. `revalidatePath` takes an app path, as in `<Link href>`, and
  purges every query and `Vary` variant, every locale, the basePath form, and both
  trailing-slash forms under `"ignore"`. Purged pages are deleted, so the next request renders
  fresh. Called from a page action, an API route, a server function or a live handler, the purge
  happens under `nowaki start` before that response is sent, so the redirect after an action
  already shows new content; calls outside a request (or after its response was sent) reach the cache through the sidecar's
  stdout. The ISR cache is per process: to fan a purge out, set `NOWAKI_REVALIDATE_SECRET` and
  send `POST /__nowaki/revalidate` (`Authorization: Bearer <secret>`, JSON `{ paths, tags }`) to
  each instance; the endpoint is off (404) without it. `nowaki dev` has no cache and only records
  the calls; static output and the adapters other than vercel ignore them (warned once).
- Page actions and API routes now run inside the request context, so `getContext()` works there.
- **CDN purge on Vercel.** On the vercel adapter, ISR pages send `Vercel-Cache-Tag` with their
  `export const tags` and their own path, and `revalidatePath` / `revalidateTag` delete those
  tags from Vercel's CDN (`dangerouslyDeleteByTag` from `@vercel/functions`) before the action's
  response goes out, waiting at most 2 s. Add `@vercel/functions` to the app's dependencies:
  the build copies it into the function. Without it the tags are still sent (purge them from the
  dashboard or the REST API) and the first revalidate call warns once. Tags longer than Vercel's
  256 bytes are sent as a hash. The node, bun, deno adapters and static output have no cache to
  purge, so the calls stay a no-op there (warned once).
- **ISR cache and purge on Cloudflare.** The Worker built by the cloudflare adapter now caches
  ISR pages in the Cache API of each data center (until now it cached nothing, as Cloudflare
  doesn't cache what a Worker returns). It stores the same pages `nowaki start` does: an
  `export const revalidate` render with status 200 and a shared `Cache-Control`. A page that
  reads cookies, the session or `authorization`, sets a cookie, or streams is never stored.
  Variants follow what the render read (headers and the query), stale pages are served while one
  background render (`ctx.waitUntil`) replaces them, and `NOWAKI_CSP` re-nonces each cached
  response. Responses show `x-nowaki-cache: HIT` / `STALE` / `MISS`. `revalidatePath` deletes
  the page from the local data center's cache. With `CLOUDFLARE_ZONE_ID` and
  `CLOUDFLARE_API_TOKEN` (Cache Purge permission) set on the Worker, `revalidatePath` /
  `revalidateTag` also purge every data center by `Cache-Tag` through the zone purge API, waiting
  at most 2 s before the action's response. Without them (and on workers.dev, which has no zone)
  the purge is local only and `revalidateTag` clears nothing (warned once). Apps without ISR
  pages run as before. The Cache API works on custom domains, not in the dashboard editor or
  previews.

- HMR keeps island state (Fast Refresh). In `nowaki dev`, editing an island, or a module
  that only islands import, swaps the components in place: hook state survives, and a
  changed hook list (an added or removed hook) remounts that component. Only the edited
  modules and their importers up to the island are loaded again (`?t=<n>`), so unchanged
  modules such as shared stores keep one instance. Live (Jetstream) islands are re-rendered
  on the server with the state they hold, and their open socket renders the new code. CSS
  updates without a reload: a stylesheet an island imports is replaced in its `<style>`,
  a linked route / layout stylesheet is swapped once the new one has loaded (no flash,
  nonce-stamped under `NOWAKI_CSP`), and a CSS Module whose class names changed re-imports
  its islands. nowaki.config, `env.ts`, `.env` and `session.ts` still reload. The runtime
  is `client/refresh.js`, written for Nowaki on the public Preact API (Preact 10 and 11, no
  new dependency) on top of oxc's React Refresh transform, which `nowaki-core` applies only
  to dev browser modules of the app (`NowakiCore::set_dev_refresh`). Builds are unchanged.
- HMR re-renders pages in place. Editing a route, a layout, or a server-only module that only
  routes import (`lib/db.ts`) refetches the page and morphs it: the text, the head region
  (`export const head`, route CSS; unchanged nodes stay, so nothing flashes) and `<html>` /
  `<body>` attributes update, while islands whose `src` and props are unchanged keep their
  element and state, live islands keep their server state, and the scroll position stays. An
  island given new props hydrates afresh. With an intercepting slot open (a modal over a
  list), the slot's fragment is refetched and the modal stays open. `nowaki:page-load` fires
  after the update, and the client router drops the pages it had cached. A non-200 response
  (a syntax error shows the error page) falls back to a reload, and the page comes back once
  the file is fixed. Works under `NOWAKI_CSP=enforce` and a basePath. In the browser test,
  edit to DOM takes about 55–90 ms.
- **View Transitions in the client router (opt-in).** `<Link viewTransition>` (or
  `data-nowaki-transition` on an `<a>` or an element around links) runs that navigation inside
  `document.startViewTransition`; `export const viewTransition = true` on a route does it for
  every navigation to and from the page and adds `@view-transition { navigation: auto }`, so full
  page loads between such pages (zero-JS pages, static output) transition too. Slot modals
  (intercepting routes) transition the same way. The transition carries the type `forward` or
  `back`. It is skipped when the browser lacks the API, the visitor prefers reduced motion, or
  the browser already animated a back gesture; the page is then swapped as before. Hydration,
  page scripts and `nowaki:page-load` run after the new page is in, and a navigation superseded
  during a transition swaps nothing. `transitionName(name)` from
  `@nowaki-dev/runtime/navigation` returns a `style` with a valid `view-transition-name`, for an
  element that should morph into the next page's (a list card into the detail page). Pages
  without the export render byte-identical HTML; the code is in the lazy router chunk
  (+276 bytes gzip), and first-load JS is unchanged.
- **Observability.** All of it is off unless asked for, and costs a request one check when off.
  - **Server-Timing**: on in `nowaki dev`, opt-in elsewhere with `NOWAKI_SERVER_TIMING=1`
    (timings can tell a visitor something, such as whether a lookup found a user). The handler
    reports `mw`, `loader`, `render` and `action`; `nowaki start` adds `isr;desc=HIT|STALE|MISS`
    and `total`. An ISR hit carries only its own entries, never the timings of the render that
    filled the cache. A streamed page has what was known when its headers went out.
  - **JSON logs**: with `NOWAKI_LOG=json`, the Rust front and the Node runtime write one JSON
    object per line (`time`, `level`, `msg`, `source`, plus `trace_id` / `span_id` inside a
    traced request and the error with its stack), and `nowaki start` adds an access log line per
    request. Sidecar lines that are already JSON pass through unchanged. Errors still reach
    clients as generic messages.
  - **OpenTelemetry traces**, exported as OTLP/HTTP JSON when `OTEL_EXPORTER_OTLP_ENDPOINT` or
    `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` is set (and `OTEL_SDK_DISABLED` isn't true), honoring
    `OTEL_SERVICE_NAME`, `OTEL_EXPORTER_OTLP_HEADERS` and `OTEL_TRACES_SAMPLER` / `_ARG`. The
    exporters are built in (Rust and a fetch-based JS one that also runs on the Cloudflare
    worker), so there are no new dependencies; spans are batched in a bounded queue and dropped
    when it is full, never holding up a request. On `nowaki start` one request is one trace: a
    SERVER span `GET <route>` in Rust (under an incoming `traceparent`), a CLIENT span to the
    sidecar, and the sidecar's SERVER span with `middleware`, `loader`, `render`, `action`,
    server function and live event spans under it. Jetstream WebSocket events and publish
    refreshes get a trace of their own. When the app registered a tracer with
    `@opentelemetry/api`, the runtime creates its spans there instead. The Rust exporter speaks
    plain HTTP (point it at a local collector); an `https://` endpoint turns off the Rust spans
    with a warning, and the Node exporter still sends its own.
  - **`GET /__nowaki/health`** (also under `basePath`): `{"status":"ok"}`, never cached, with no
    data in it. `nowaki start` answers it in Rust with 200 while the sidecar answers a ping (1 s
    timeout, cached for 1 s) and 503 otherwise; the node, bun, deno, Vercel and Cloudflare
    adapters answer it before routing.
- **Dev toolbar.** `nowaki dev` pages get a small collapsible toolbar (bottom left) with what the
  dev MCP endpoint knows about the page on screen: the matched route file, layouts and
  middleware, the Server-Timing of the last load (also after a client navigation or an HMR page
  update), the islands with their kind (client or live), hydration state, strategy, size and the
  "could be live" hint, the first-load JS against `export const budget` (a dev estimate, shown
  next to the last `nowaki build` figure when `dist/` has one), the ISR settings and recent
  revalidations, Jetstream connections and rooms, and recent errors with links into the editor
  (`NOWAKI_EDITOR`: `vscode` by default, `cursor`, `zed`, `windsurf`, `idea`, or a URL template
  with `{file}`, `{line}`, `{column}`; the server never starts an editor). It lives in a Shadow DOM
  root, works under `NOWAKI_CSP=enforce`, follows light / dark and reduced motion, and is keyboard
  accessible. Turn it off with `nowaki dev --no-toolbar` or `NOWAKI_TOOLBAR=0`, or per browser
  with its close button. It is never part of a build. Its data comes from
  `GET /__nowaki/devtools?url=…`, behind the MCP endpoint's loopback gate (a LAN client under
  `--host` gets 403, and the toolbar hides itself).
- Dev MCP tools **`page`** (`{ url }`: the route, layouts, middleware, `revalidate` / `tags`, the
  islands with sizes and hints, the JS estimate and the last build figure, recent revalidations)
  and **`live`** (Jetstream connections, the cap, rooms with member counts). `dev_config` now
  also lists the recent revalidations. `nowaki:page-load` carries the response's `timing`
  (its `Server-Timing` header) after a client navigation or an HMR page update.
- `examples/gallery` covers the v0.19 exit criteria: ISR posts (`/gallery/posts`) tagged
  `photos` / `photo:<id>`, a signed-in caption edit that calls `revalidateTag`, a list-to-post
  View Transition with `transitionName()` on the photo, a Likes island for HMR, and a `budget`.
  `scripts/gallery-e2e.mjs` gains `vercel` (the generated function, a fake `@vercel/functions`
  and a stand-in CDN) and `otel` (one trace from a local OTLP receiver) modes and checks the
  fresh-after-edit flow on `nowaki start` and the Cloudflare worker's cache;
  `scripts/gallery-browser-test.mjs` checks the transition and its fallbacks, and in `nowaki dev`
  an island edit that keeps its state and the toolbar's islands and budget.

### Changed
- API routes and file routes reject cross-site POST / PUT / PATCH / DELETE requests with 403
  (the check page actions use, `server/origin.mjs`) on dev, `nowaki start` and every adapter;
  `export const csrf = false` opts out. The 0.14 warning for allowed cross-site API writes is
  gone. `examples/hello` gains `routes/api/webhook.ts`, a `csrf = false` example.
- Dependencies: `oxc` 0.146 → 0.158 (`oxc_resolver` stays at 11.24.3, the latest). oxc
  string literals are now `JSStr`, which can hold a lone surrogate; `nowaki-core` leaves an
  import specifier with one as written (the client build reports it as unresolvable) and
  refuses one in `export const scripts`. Output is unchanged apart from the minifier, which
  turns some early `return` / `continue` into `if` / `else` and folds a negated `&&`: the
  lazy router chunks shrink by 6 bytes gzip and the live runtime by 11 (first-load JS of the
  size benchmark is unchanged). Source maps map a few more names.

### Fixed
- The node, bun, deno and vercel adapters no longer send an ISR page's internal cache headers
  (`x-nowaki-revalidate`, `x-nowaki-vary`, `x-nowaki-vary-query`) to the client; only
  `nowaki start`'s Rust front reads them. The Cloudflare worker already dropped them.
- `scripts/router-browser-test.mjs` failed now and then in CI ("SPA navigation swapped to
  /about", "Chrome exposed no page target"). The first click on a page comes before the lazy
  router is loaded, so it waits for the router chunk and then the page fetch; the test gave it a
  fixed 500 ms (and 800 ms for the page load) and now waits for the swap itself. Chrome now runs
  over `--remote-debugging-pipe` with a fresh profile directory: CI runs the test twice in a row,
  and the second Chrome could find the fixed debugging port and profile still held by the first
  one while it shut down.
- `nowaki dev` no longer serves files under `public/` at `/public/<path>` as well as at
  `/<path>`; production never did.
- The e2e scripts' `! command` assertions could never fail (`set -e` ignores a command starting
  with `!`). All 68 now end in `|| exit 1`; the three that had been failing silently were too broad
  (an app header, `@import` inside a CSS comment) and are narrowed. The e2e scripts also stop the
  servers they started when a step fails, instead of leaving them on the ports.
- **Client navigation under `NOWAKI_CSP=enforce` no longer logs `style-src-elem` violations**
  for the fetched page's `<style>` (seen going to a page with `export const head` styles).
  The document `DOMParser` creates shares the page's CSP, and the fetched `<style>` carried
  the nonce of its own response, so Chrome reported it as it parsed (nothing was blocked on
  screen, because the router re-stamped the copy it inserted). The router now gives fetched
  `<style>` tags this document's nonce before parsing; boundary HTML gets it too. The lazy
  router chunks grow by 101 bytes gzip (with the HMR Router Cache reset); first-load JS is
  unchanged.

## [0.18.2] — 2026-11-11 · patch

Packages: `nowaki` / `nowaki-core` 0.18.2, `@nowaki-dev/runtime` 0.17.2 (types and docs
only), `create-nowaki` / `create-nowaki-app` 0.19.2. `@nowaki-dev/markdoc` is unchanged
(0.1.0).

Cleanup before v0.19: a clear error for an outdated runtime, a dev restart hint, an
unmaintained font dependency replaced, test cleanup on Windows, and current docs.

### Upgrade notes
- **The CLI now refuses an `@nowaki-dev/runtime` older than 0.17.1** instead of silently
  ignoring nowaki.config. Update the runtime along with the CLI.

### Changed
- Font fallback metrics (units per em, ascent / descent / line gap, average width) are read
  from the `head`, `hhea` and `OS/2` tables by a small built-in reader instead of
  `ttf-parser`, which is unmaintained (RUSTSEC-2026-0192). The generated CSS does not change:
  the reader gave the same values as `ttf-parser` for all 579 fonts installed on a macOS
  machine.
- Removed the stale `minimumReleaseAgeExclude` entries for `@tsrx/*@0.1.30` from
  `pnpm-workspace.yaml`. The lockfile no longer uses those versions.
- **Docs:** ROADMAP marks v0.15–v0.18 done, lists the deferred items, and adds the oxc upgrade,
  the API-route CSRF default, and synced versions to v0.19. AGENTS.md, docs/RELEASING.md, the
  README features, the scaffolded app's AGENTS.md (0.17 / 0.18 features, `NOWAKI_SESSION_SECRET`),
  the Astro guide (config mapping), and the `live.room` / `localePath` JSDoc are current.

### Fixed
- **`nowaki dev` / `build` / `start` / `prerender` refuse an `@nowaki-dev/runtime`
  older than the CLI supports (0.17.1 for 0.18.x)**, naming both versions and the
  `npm i @nowaki-dev/runtime@^0.17.1` fix. Before, an old runtime made the CLI
  silently drop nowaki.config (routing, site, staticPaths). The CLI's fallbacks
  for older runtimes are gone: the second Node start to read the config, and the
  skipped `staticPaths` without `static-paths.mjs`.
- `nowaki dev` prints `[nowaki] <file> changed; restart nowaki dev to apply it`
  when nowaki.config, env.ts, `.env` or `.env.local` changes. It reads them only at
  startup (reloading them in place is v0.19 work).
- The e2e and browser test scripts remove their temp directories on a best-effort basis
  (`maxRetries`, errors ignored), so a Windows EBUSY or an ENOTEMPTY can no longer fail a
  test that passed. `locale-browser-test.mjs` keeps Chrome's profile in its own directory
  and waits for Chrome to exit before removing it.

### Security
- `rustix` 1.1.4 → 1.1.6 (RUSTSEC-2026-0486, unsound xattr functions with a zero-length
  buffer; Nowaki does not call them).

## [0.18.1] — 2026-11-11 · patch

Packages: `nowaki` / `nowaki-core` 0.18.1 (crates.io, npm), `@nowaki-dev/runtime`
0.17.1, `create-nowaki` / `create-nowaki-app` 0.19.1. `@nowaki-dev/markdoc` is
unchanged (0.1.0).

Fills gaps found while building `examples/gallery` and measuring 0.18.0: config
rules and `<Link>` are locale-aware, i18n's per-request cost is mostly gone, a
config file no longer starts Node twice before a build, and server source maps
point at the real files. Also includes the contributed `nowaki prerender`
improvements (a render worker pool above 256 pages, hard-linked client assets,
`--skip-build`).

### Upgrade notes
- **With `i18n` configured, config rules match the path without the locale
  prefix**, so a `/login` rule now also applies to `/ja/login`. Add
  `locale: false` to a rule to keep matching the full path.
- **With `i18n` configured, `<Link href="/x">` keeps the current locale**
  (`/ja/x` on a Japanese page). Pass `locale={false}` for the old behavior.

### Added
- **`href(path, { locale, basePath })`** from `@nowaki-dev/runtime/navigation` (and
  `@nowaki-dev/runtime`): a path as the browser requests it, built the way `<Link>` builds its
  href (the current locale, then basePath), for URLs `<Link>` doesn't build, such as
  `<form action={href("/logout")}>`, `fetch` or `location`. `locale` picks another locale
  (`false`: no prefix), `basePath: false` leaves the base out. Works on the server and in islands.
  `examples/gallery` uses it instead of reading `import.meta.env.BASE_URL` by hand.
- **`nowaki prerender --skip-build`:** render static HTML from an existing
  `nowaki build` output (`dist/`) without re-running the transform, content
  index, or route JS budgets. Routing for requests and static `_redirects` /
  `_headers` comes from the built `dist/server/routing.json`. With `env.ts`, the
  check must pass and every `PUBLIC_*` value must match
  `dist/server/env-public.json` (what the client bundle inlined); app source or
  public env changes require a new build.
### Changed
- **`nowaki prerender`:** above 256 pages (default), up to one Node render
  worker per CPU receives pages round-robin; output order is unchanged. Override
  the cutoff with `NOWAKI_PRERENDER_POOL_THRESHOLD` (`0` keeps a single worker).
  Cap workers with `NOWAKI_PRERENDER_WORKERS` (each worker loads the full server
  build and content collections in memory).
- **`nowaki prerender`:** copies `dist/client` into `out/_nowaki` with hard links
  when the output tree is on the same filesystem (copies on cross-device
  failure). On the same volume, files under `out/_nowaki` share inodes with
  `dist/client`; `nowaki build` clears `dist/client` before rewriting, but
  in-place edits under `out/_nowaki` (for example a post-deploy minifier) also
  change `dist/client`.
- **Behavior change: with `i18n` configured, config `redirects` / `rewrites` / `headers`
  are locale-aware.** A rule's source now matches the path without its locale prefix, so a
  `/login` rule matches `/login` and `/ja/login` (before, only `/login`). An internal
  redirect destination lands on that page in the request's locale (`/ja/old` → `/ja/new`;
  `/en/old` → `/new` without `prefixDefaultLocale`), and a rewrite keeps the request's locale
  prefix, so `ctx.locale` / `getLocale()` stay right after it. External destinations, and
  destinations that start with a locale themselves, are kept as written. The new
  `locale: false` field on a rule matches the path with the locale prefix (the 0.18.0
  behavior) and leaves the destination as written. Without `i18n` nothing changes, and
  routing.json is the same. Both engines (`nowaki_core::rules`, `server/rules.mjs`) share
  the new fixture cases. Vercel gets one native redirect route per locale (plus the
  unprefixed one) and header routes with an optional locale segment. Static `_redirects` /
  `_headers` get a line or block per locale; a static host has no lookahead, so a source that
  starts with a parameter also matches locale-prefixed paths there (the build warns).
- `nowaki build`, `nowaki dev` and the static prerender read nowaki.config in one Node process:
  the plugin host now also normalizes `site` / `fonts` / routing / `images` (what
  `server/site-config.mjs` did in a second Node start and config import), and it starts before
  typegen and the env.ts check instead of after them. In 0.18.0 an app with only `site` paid
  for two Node starts in a row (site-config.mjs ≈ 29 ms, then the plugin host ≈ 45 ms); it now
  pays for one, partly overlapped. Medians of 7 interleaved runs on a busy Apple M2:
  `nowaki build` of a one-page `site`-only app 206 → 138 ms, `benchmarks/ci-perf-app`
  338 → 273 ms; `nowaki dev` startup of the same apps 313 → 231 ms and 417 → 286 ms,
  examples/hello 638 → 410 ms. A runtime older than this release still works (the CLI falls back
  to site-config.mjs). Output is unchanged.
- **`<Link>` keeps the current locale** when nowaki.config has `i18n`: on `/ja/x`,
  `<Link href="/about">` renders `/ja/about`. An href that already has a locale prefix keeps it,
  `locale="en"` switches as before, and `locale={false}` leaves the href as written (the base is
  still added). The server reads the request's locale, the browser `<html data-nowaki-i18n>`, so
  both render the same href. Without `i18n` nothing changes. `navigation.js` grows by 46 B gzip
  for an app whose islands import it (the new `href` export); apps whose islands don't import it,
  such as `examples/hello`, ship the same bytes.

### Fixed
- Stack traces from `nowaki start` (and the adapters' Node servers) name the real source file.
  The server build's inline source maps listed `sources` relative to the app root, which Node
  resolves against each emitted file's directory, so a throw in
  `routes/(account)/_middleware.ts` was reported at
  `dist/server/routes/(account)/routes/(account)/_middleware.ts`. `sources` is now relative to the
  emitted file (`../../../../routes/(account)/_middleware.ts`); dev SSR was already right. Covered
  by `scripts/sourcemap-e2e.mjs` (start and dev).
- **i18n's per-request cost.** A localized request built the `data-nowaki-i18n` JSON and its
  escaped attribute string, and (with `site`) the hreflang tags, on every request, and went
  through an extra async function. They are now built once per locale (the attribute) and per
  route path (hreflang, bounded), and the locale split no longer adds an async frame or copies
  the request info. In-process `handleRequest` CPU time on Apple M2, i18n
  `{ locales: ["en", "ja"], detect: true }` vs. none: `/` +2.1 µs → +0.6 µs, a post page
  +3.7 µs → +0.7 µs per request. What is left is mostly the AsyncLocalStorage `run` that
  `getLocale()` needs.

## [0.18.0] — 2026-11-10 · "Sirocco": routing for real apps

Packages: `nowaki` / `nowaki-core` 0.18.0 (crates.io, npm), `@nowaki-dev/runtime`
0.17.0, `@nowaki-dev/markdoc` 0.1.0 (new), `create-nowaki` / `create-nowaki-app`
0.19.0.

Routing that larger apps expect: route groups, parallel and intercepting routes
(a modal gallery that is a full page on reload), `redirects` / `rewrites` /
`headers` in nowaki.config applied by every server and adapter, `basePath` and a
`trailingSlash` policy, i18n routing with locale detection, sessions, a typed env
schema, remote images, and Markdoc. `examples/gallery` meets the v0.18 exit
criteria. Apps that use none of these pay nothing for them: the 0.17.3 → 0.18.0
benchmark (uncached, ISR, CSP, build, dev) found no regression.

### Upgrade notes
- **Unknown keys in `nowaki.config` are now an error.** The config is validated at
  build (and dev) time, so a typo fails instead of being ignored.
- **Existing apps: copy the new type files from the template.** `nowaki-env.d.ts`
  is ambient again (asset and `?image` imports type-check) and the preact JSX
  additions moved to `nowaki-jsx.d.ts`; add both to `tsconfig.json` `include`
  (see Fixed). `nowaki upgrade` doesn't copy template files.
- Layouts receive a `slots` prop (an empty object when they own no `@slot`).
- `staticPaths` receives an argument (`{ locale }` with i18n, `{}` otherwise).
- Two route files with the same URL shape are an error when one of them is in a
  `(group)`.
- A page that reads `ctx.session` can't be prerendered (static output fails with
  the page named). In production, `ctx.session` needs `NOWAKI_SESSION_SECRET`.

### Added
- **`examples/gallery`, the v0.18 exit-criteria app.** A photo gallery under `basePath: "/gallery"`
  in English and Japanese (with `Accept-Language` detection and a `<Link locale>` switcher). A photo
  opens in a modal on client navigation (`@modal/(.)photo/[id].tsx`) and as a full page on reload.
  Sign-in uses `ctx.session` behind an `(account)` route group's middleware, and `env.ts` makes
  `nowaki build` / `nowaki start` refuse to run without `GALLERY_ADMIN_PASSWORD`. It also has config
  `redirects` / `headers` and `?image` photos. `scripts/gallery-e2e.mjs` checks it on `nowaki start`,
  `nowaki dev`, the node adapter, the Cloudflare worker, and static output (what a static host can
  serve). `scripts/gallery-browser-test.mjs` checks it in headless Chrome. Both run in CI.
- **Locale detection on `/` (`i18n.detect: true`, opt-in).** A GET or HEAD of the site's root
  (`/`, or `basePath`) picks a locale from `Accept-Language` (q-values; an exact tag, then the
  range's primary subtag, so `ja-JP` finds `ja`, then a bare range such as `pt` finding `pt-BR`;
  `*` means the default; malformed ranges are ignored, and only the first 32 ranges of a value up
  to 4 KB are read) and redirects (307) to that locale's root (`/ja`, shaped by `basePath` and
  `trailingSlash`); the default locale stays on `/` (unless `prefixDefaultLocale`). A
  `nowaki_locale` cookie naming a configured locale wins over the header, so a visitor's choice
  sticks: `setLocale(locale)` (from `@nowaki-dev/runtime` or `/navigation`) sets it, and so does
  a click on a `<Link locale>` used inside an island (a page without islands ships no JS, so a
  language switcher belongs in one). Detection runs at every front (`nowaki
  start`, `nowaki dev`, the node / bun / deno / vercel adapters, the Cloudflare worker) after
  config redirects and before the ISR cache, so a cached `/` only ever answers visitors who stay
  on it; every response to `/` carries `Vary: Accept-Language, Cookie`, and the redirect is
  `Cache-Control: private, no-cache`. Other URLs are never redirected. Static output can't
  negotiate: the build warns and `/` serves the default locale. Without `detect`, a request pays
  one check (none at the Rust fronts).
- **Parallel routes (`@slot`), server-rendered.** A directory named `@name` under `routes/` is a
  slot of the `_layout` in its parent directory, which gets it as `slots.name` (typed by the new
  `LayoutProps`). The slot's file matching the URL below the owner's directory renders there
  (`routes/@modal/photo/[id].tsx` for `/photo/42`, with its own `loader` and params), else its
  `default.tsx`, else `slots.name` is `null`. The rendered node is wrapped in
  `<nowaki-slot name="…" style="display:contents">`; its CSS and page scripts are linked with the
  page's, and it adds no `meta`. Slot files are never routes of their own: they're left out of
  typegen, prerendering and URL conflict checks; a page's JS budget counts the islands of every
  slot file its layouts can render. Files starting with `_` and nested slots inside a slot are
  ignored (intercepting routes: see below). Apps without slots pay one length check per request.
- **Route groups.** A directory named `(name)` under `routes/` groups files
  without adding a URL segment: `routes/(marketing)/about.tsx` serves `/about`.
  The group's `_layout`, `loading` and `error` apply to the files inside it.
  Its `_middleware` runs for the routes whose files are inside the group, not
  by URL, so it doesn't run for 404s; middleware outside groups still matches
  by URL. Two files serving the same URL because of groups
  (`(a)/about.tsx` and `(b)/about.tsx`) fail the build and show an error in
  dev. Names starting with `.` (`(.)`, `(..)`) are reserved. On client
  navigation, a group's `loading` / `error` boundary shows for the routes inside
  the group (and wins over one outside it at the same URL prefix).
  The Cloudflare worker now also serves `loading` / `error` boundaries.
- **Remote images in `<Image>`.** `import hero from "https://images.example.com/photos/a.jpg?image"`
  is fetched at build time and optimized like a local `?image` import (AVIF + fallback widths,
  intrinsic size), when a `images.remotePatterns` entry in nowaki.config allows the URL
  (protocol, host with `*.` / `**.` prefixes, port, path glob; protocol defaults to https). Remote
  images in MDX and in Markdown content entries are optimized the same way when allowed; others
  stay a plain `<img>` with a warning. A disallowed `?image` import fails the build. Downloads are
  cached under `node_modules/.cache/nowaki/images/remote` (a cached image never starts Node or
  touches the network; `NOWAKI_IMAGES_REFRESH=1` fetches again) and refused for private,
  loopback, and link-local addresses, redirects outside the patterns (at most 3), bodies over
  20 MB, responses slower than 15 s, and anything but PNG, JPEG, WebP, or GIF. Nothing is fetched
  at runtime. A plain remote string `src` on `<Image>` is unchanged (a bare `<img>`).
- **Sessions: `ctx.session`** (also `getContext().session` in server functions).
  `await ctx.session.get(key)`, `set(key, value)`, `delete(key)`, `regenerate()` (call it on
  sign-in) and `destroy()` keep JSON values per visitor in an AES-256-GCM encrypted cookie
  (`HttpOnly; SameSite=Lax`, `Secure` over https, 4 KB at most), or, with a `store` in the
  optional app-root `session.ts` (`defineSession({ cookieName, maxAge, rolling, store })` from
  `@nowaki-dev/runtime/session`), server-side behind a signed random id. Keys come from
  `NOWAKI_SESSION_SECRET` (comma-separate several to rotate keys); production throws on the first
  `ctx.session` without it, dev generates `.nowaki/session-secret`. A cross-site non-GET request
  sees an empty, read-only session, and so do live renders (read-only). The session is created on
  first access: requests that don't use it cost nothing extra. Works on every adapter
  (WebCrypto only).
- **Routing config in nowaki.config** (v0.18, groundwork): `basePath`,
  `trailingSlash` (`"never"` / `"always"` / `"ignore"`, default `"ignore"`),
  `redirects`, `rewrites`, `headers` (arrays, or async functions called once at
  build), `i18n`, and `images.remotePatterns` are validated at build, before
  anything is built, and written to `dist/server/routing.json` (dev:
  `.nowaki/routing.json`). A redirect or rewrite destination that could leave
  the site (`//host`, `/\host`, a capture in an external host), a source or
  destination under `/__nowaki/`, and CR / LF / NUL in a header value fail the
  build.
- **`redirects`, `rewrites`, `headers`, `basePath` and `trailingSlash` are
  applied** by `nowaki start`, `nowaki dev`, the node / bun / deno / vercel
  adapters and the Cloudflare worker, in this order: basePath, trailing slash
  (GET / HEAD, 308), redirects, rewrites, then `/_nowaki/` assets, `public/`
  files and routes. A redirect keeps the request's query and gets the security
  headers. A rewrite is internal: the page renders the destination route while
  `ctx.url` stays the URL the browser asked for. Config headers go on every
  response (pages, ISR hits, assets, `public/` files, redirects, 404s) unless
  the route set the same header; they replace the default security headers of
  the same name. They don't apply to `/__nowaki/*` endpoints. On Vercel,
  redirects and headers are also emitted as platform routes in `config.json`.
  The static adapter writes `_redirects` (rewrites as 200 rules) and appends
  the headers to `_headers`, warning about rules a static host can't express.
  Without a routing config nothing changes per request.
- **`basePath` end to end.** With `basePath: "/app"` the whole app lives under
  `/app`: built asset URLs (scripts, island chunks, CSS, fonts, images,
  `?url` / asset imports, Markdown images) are `/app/_nowaki/*`, server
  function calls, live events and the live socket, the SPA router's boundaries
  fetch and HMR go to `/app/__nowaki/*`, `<Link href="/about">` renders
  `/app/about` (`basePath={false}` keeps the href; a plain `<a>` is left as
  written), `ctx.redirect("/login")` sends `/app/login` (a path that already
  starts with the base, or `{ basePath: false }`, is sent as written),
  canonical / Open Graph / sitemap URLs and the sitemap line in robots.txt
  carry the base, and the session cookie gets `Path=/app`. The client router
  does a full page load for links outside the base.
  `import.meta.env.BASE_URL` is `"/app/"` (`"/"` without a base) in client and
  server code. `/_nowaki/*` at the root is a 404 under a base; `/__nowaki/*`
  endpoints still answer at the root, and `nowaki dev` keeps its module URLs
  (`/islands/*`, `/node_modules/*`, `/@fs/*`) there. The Vercel and Cloudflare
  adapters put the client files and `public/` under the base in their static
  output; static output keeps them at the output root (deploy it at the base)
  with the base in the pages' URLs and in `_headers` / `_redirects`. Apps
  without a basePath build byte-identical client and server output.
- **Markdoc** via the new `@nowaki-dev/markdoc` plugin. With
  `markdoc({ components, tags, nodes })` in `plugins`, a `.mdoc` file compiles to a Preact module
  at build and dev time. The module exports the rendered document, `frontmatter` and `headings`,
  with the same heading ids as Markdown and MDX. Validation errors fail the build. Capitalized
  tags render exports of the `components` module, islands included. `.mdoc` files can be content
  entries (YAML or TOML frontmatter, `render()`). They are not routes. Without the plugin, a
  `.mdoc` import fails with "add @nowaki-dev/markdoc to plugins".
- **Typed environment variables (`env.ts`).** Declare them at the app root with
  `defineEnv({ server, public })` from `@nowaki-dev/runtime/env`, each with a
  Standard Schema (Zod, Valibot, ArkType, ...). `nowaki build` / `dev` /
  `prerender` validate the environment (`.env`, `.env.local`, and the process
  environment) first and fail on a missing or invalid variable, naming it but
  never printing its value. Server code reads `env.X` from
  `@nowaki-dev/runtime/env/server`; `PUBLIC_*` values are inlined as
  `import.meta.env.PUBLIC_*` (replacing the `.env`-only values when env.ts
  exists). `nowaki start`, the node / bun / deno / vercel adapters, and the dev
  renderer validate again at startup and refuse to start; the Cloudflare worker
  validates its vars and secrets before the first request and answers 500 until
  they are fixed. Client code that imports `@nowaki-dev/runtime/env/server` fails
  the build with the import chain (dev serves an error module). `nowaki typegen`
  types `env` and `import.meta.env` from the schemas. Public names must start
  with `PUBLIC_` and server names must not. New core API:
  `NowakiCore::set_public_env`.
### Added
- **i18n routing.** With `i18n: { locales: ["en", "ja"], defaultLocale: "en" }`
  in nowaki.config, every locale except the default is a URL prefix
  (`/ja/about`); the default has none (`/about`), and `/en/about` redirects
  (308) to `/about`. Routes stay locale-agnostic: the prefix is taken off before
  routing, so middleware, layouts and the 404 page see `/about`, while
  `ctx.url` keeps the browser's URL. With `prefixDefaultLocale: true` the
  default locale is prefixed too, an unprefixed page is a 404 (API and file
  routes still answer), and `/` redirects (307) to `/en` (with `detect`, to
  the visitor's locale). `ctx.locale` and `getLocale()` (from `@nowaki-dev/runtime`
  or `/navigation`, in components and islands too) give the locale;
  `localePath(path, locale)` and `<Link locale="ja">` build localized links.
  Pages get `<html lang>` from the locale unless they set one, and, when the
  site URL is set (`site` / `NOWAKI_SITE`; hreflang needs absolute URLs),
  `<link rel="alternate" hreflang>` for every locale plus `x-default`; the
  generated sitemap.xml lists every locale with `xhtml:link` alternates. In
  content collections, a first-level directory named after a locale
  (`content/blog/ja/hello.md`) becomes `entry.locale` and leaves the slug;
  `getCollection` / `getEntry` return the current locale's entries (and those
  outside any locale directory) unless given `{ locale: "ja" }` or
  `{ locale: "*" }`. Prerendering and the ISR warm-up cover every locale:
  `staticPaths` runs once per locale (given `{ locale }`), the static adapter
  writes each locale under its prefix with its own `404.html`, and `_redirects`
  sends the default-locale prefix to the unprefixed URLs. Server functions and
  live events have no locale. Without `i18n`, a request pays one null check.
- **Intercepting routes, and the client router's slot mode.** A file in a parallel-route slot
  whose path has a `(.)`, `(..)` or `(...)` segment (`routes/@modal/(.)photo/[id].tsx`) takes
  over that URL on client navigation from a page its slot is on: clicking `<a href="/photo/1">`
  in the gallery fetches just that file (with its loader, CSS and page scripts) and swaps it into
  `<nowaki-slot name="modal">`; the URL becomes `/photo/1`, the gallery and its islands stay.
  Back closes it (the slot's previous content comes back as it was), forward reopens it, and a
  reload or a direct visit renders the full `routes/photo/[id].tsx` page. The marker counts URL
  segments from its directory (groups and slots don't count): `(.)` the same level, `(..)` one
  up, `(...)` the root. A slot with intercepting files always renders its `<nowaki-slot>` element
  (empty when it has nothing to show), carrying the URL patterns it intercepts as the browser sees
  them (basePath and locale prefix included). The fragment response is `private, no-store`, the
  `nowaki start` ISR cache never answers or stores it, and full pages at intercepted URLs send
  `Vary: X-Nowaki-Intercept`. Live islands inside a fragment join the page's live connection when
  the page already loaded `live.js`. A page whose layouts own such a slot loads the islands runtime
  (and so the router) even without islands, and a page reloaded on a history entry the router
  made loads the router at once, so back and forward after a reload still work. Intercepting files
  outside a slot are still recorded only.
  Pages without an intercepting slot render the same bytes as before; apps without slots pay
  only the existing length check per request.
### Changed
- **`trailingSlash` also shapes static output and page URLs.** With `"never"`, the static
  adapter writes `about.html` instead of `about/index.html`, and canonical URLs, the default
  `og:url` and `sitemap.xml` drop the slash; with `"always"` they get one on every server too.
  Cloudflare Pages serves `about.html` at `/about` and redirects `/about/` to it, and redirects
  `/about` to `/about/` for `about/index.html`, so the files alone give it the configured
  policy (no `_redirects` rules needed); the build no longer warns about `trailingSlash`. Other
  hosts may need their own clean-URL setting. The default `"ignore"`
  is unchanged: servers use the request's path and static output `x/index.html` with a slash.
- An error while saving a request's session (a store failure, a cookie over 4 KB) now renders
  the 500 page instead of escaping the request handler.
- `localePath` from `@nowaki-dev/runtime/navigation` returns an `Href` when given a static route
  or a `route()` href, so `<Link href={localePath(route("/photo/[id]", { id }))}>` type-checks
  once `nowaki typegen` has registered the routes. Before, the `string` it returned was refused
  by `<Link href>`.
- **The CI performance regression gate also compares each PR with the latest
  release**, failing beyond −10% req/s or +20% TTFB against it (the existing
  limits against base stay the same). Every metric (build, dev startup, req/s and
  TTFB) now runs on one fixed app, `benchmarks/ci-perf-app` from the PR, on every
  side, instead of each side's own `examples/hello`, which grows with e2e
  coverage. Besides a plain `/about`, it measures `/posts/[slug]`, with nested
  layouts, a loader, page `meta` and layout/route CSS. Together these would have
  caught the ~17% throughput regression that runtime 0.16.0 shipped in small
  steps. The release's binary is cached per tag.

### Fixed
- **Asset and `<Image>` types in scaffolded apps**. The template's
  `nowaki-env.d.ts` imported `preact`, which made it a module. Its
  `declare module "*?image"` and other asset wildcards were then invalid
  augmentations, so `import hero from "./hero.jpg?image"` (and `.png`,
  `.module.css`, ...) failed with TS2307. The file is now ambient only (asset
  wildcards, `ImportMetaEnv`, `ImportMeta`). The preact JSX additions for
  `client:*` moved to a new `nowaki-jsx.d.ts`, and `tsconfig.json` includes
  both. Existing apps can copy both files and the `include` entry from a new
  app. `@nowaki-dev/runtime/image` typed `ImageProps` with
  `JSX.HTMLAttributes`, which preact 11 doesn't export, so `<Image>` lost its
  `<img>` attribute types under `skipLibCheck: false`. It now uses
  `JSX.IntrinsicElements["img"]`, which works with preact 10 and 11. The
  scaffold e2e type-checks a probe file with `tsc --noEmit` and
  `skipLibCheck: false`.

## [0.17.3] — 2026-11-09 · patch

Packages: `nowaki` / `nowaki-core` 0.17.3 (crates.io, npm), `@nowaki-dev/runtime`
0.16.3, `create-nowaki` / `create-nowaki-app` 0.18.3. The fix is in the runtime:
update `@nowaki-dev/runtime` to 0.16.3.

### Fixed
- **Server-rendered pages are fast again on `nowaki start` and the Node
  adapter.** `@nowaki-dev/runtime` 0.16.0 (with 0.17.0) served about 17% fewer
  requests per second than 0.15.x on uncached pages. A page asked for its layout
  chain and its layout modules several times per request (layouts, SEO, page
  scripts, document attributes), and each module import converted the file path
  to a URL again, and each page-script / route-CSS lookup recomputed a relative
  path. These are now computed once per file, and `ctx.site` is parsed only when
  read. On the comparison app's post page (Apple M2, `oha -c 50`), runtime
  0.15.3 served 9,993-10,208 req/s, 0.16.2 served 8,154-8,438, and 0.16.3 serves
  10,136-11,970.
## [0.17.2] — 2026-11-08 · patch

Packages: `nowaki` / `nowaki-core` 0.17.2 (crates.io, npm), `@nowaki-dev/runtime`
0.16.2, `create-nowaki` / `create-nowaki-app` 0.18.2.

### Added
- **TOML frontmatter** in content collections: a `.md` or `.mdx` entry whose
  first line is exactly `+++` reads TOML up to the next `+++` line (Hugo
  style). It is validated by the same schema as YAML, and values map the
  same way. Datetimes become ISO 8601 strings, as YAML dates stay strings;
  coerce them in the schema for `Date`s. A syntax error names the file and
  line (`content/blog/x.md:3: frontmatter: …`).

### Fixed
- AVIF images with transparency keep their alpha exactly. The alpha plane was
  encoded at the colour quality (60), so fully transparent and fully opaque
  pixels near edges came back slightly off (about 0.5% of transparent pixels in
  a test image were no longer fully transparent). Alpha is now encoded at
  quality 100. That costs about 5% more bytes on an image with transparency and
  nothing on an opaque one, which has no alpha plane.


## [0.17.1] — 2026-11-07 · patch

Packages: `nowaki` / `nowaki-core` 0.17.1 (crates.io, npm), `@nowaki-dev/runtime`
0.16.1, `create-nowaki` / `create-nowaki-app` 0.18.1. Update both `nowaki` and
`@nowaki-dev/runtime`.

### Upgrade notes
- `ctx.url.origin` on `nowaki start` / `nowaki dev` is now the browser's
  origin, not the sidecar's `http://127.0.0.1:<port>`. It is `https` only
  behind a trusted proxy (`NOWAKI_TRUST_PROXY`). Set `site` for fixed
  canonical / `og:url`.
- The `nowaki start` ISR cache is keyed per host.
- A response that sets a cookie and asks for `public` / `s-maxage` is sent as
  `private, no-cache`.
- Built asset names with characters outside `[A-Za-z0-9._-]` change; they
  returned 404 before.
- `nowaki prerender --out` refuses a path that is, contains, or is inside the
  build.

### Changed
- Dependencies: `oxc` 0.135 → 0.146 and `oxc_resolver` 11.21 → 11.24.3, with
  `nowaki-core` moved to oxc's split export AST (`ExportDeclaration` /
  `ExportNamedDeclaration` / `ExportFromDeclaration`) and its `diagnostics`
  field. Output is unchanged apart from the minifier: it now keeps
  `a.b || (a.b = c)` unless `a` provably can't change (an upstream correctness
  fix), so first-load JS grows by about 20 bytes gzip. `serde-saphyr` 2.1.0
  (yanked) → 2.1.1.

### Fixed
- The server build rewrites imports of `.mjs` modules to the `.js` file it
  writes, and copies JSON the server imports (`import site from
  "../data/site.json" with { type: "json" }`) into `dist/server`. Before,
  `nowaki start` failed with `ERR_MODULE_NOT_FOUND` where `nowaki dev` worked.
- A CSS Module that uses `@import` has the same class map in SSR as on the
  client. Before, SSR (dev and the server build) scoped the file without its
  imports, so classes from the imported file were `undefined` in the
  server-rendered HTML.
- CSS Modules scope only class selectors. Before, a `.ext` inside `url()`,
  a string, an attribute selector or a comment was scoped too:
  `url(/img/bg.png)` became `url(/img/bg.png_<hash>)` and 404ed, and
  `[href$=".pdf"]` stopped matching.
- Build output names in `dist/client` use only `[A-Za-z0-9._-]`: other
  characters in the source file name become `_` (`logo@2x.svg` →
  `logo_2x.<hash>.svg`). Before, the name kept the source stem as is, and
  `nowaki start`, which serves only such names, answered 404.
- The dev transform cache, in memory and in `node_modules/.cache/nowaki`,
  also checks the files a module inlines: a CSS Module's class map (with its
  `@import`s), plain CSS text in SSR, and `?image` sizes. Before, editing one
  of those kept serving the old class names or sizes until the importing file
  changed, even across restarts.
- The persistent dev transform cache is keyed on what import resolution
  depends on too: lockfiles and package-manager install state (in the app and
  the directories above it), `package.json` and `tsconfig.json`. Before, after
  an install that moved a dependency, `nowaki dev` kept serving import URLs
  that pointed at the old location.
- `nowaki start` and `nowaki dev` gave `ctx.url` (and canonical / `og:url` on an
  app without `site`) the sidecar's loopback origin, `http://127.0.0.1:<port>`.
  It is now the browser's `Host`, with `https` and `X-Forwarded-Host` taken from
  a proxy only under `NOWAKI_TRUST_PROXY`; `site` still wins for canonical /
  `og:url`. ISR entries are now kept per host (#150).
- With `NOWAKI_CSP` on, `nowaki start` sent `public/` HTML files with a
  constant ETag while each response carried a new nonce, so a 304 paired the
  cached body with a different policy. Those files are now sent without an ETag
  (#150).
- `HEAD` now mirrors `GET` for `/_nowaki/*` assets on `nowaki start` (it was a
  404) and for app files on `nowaki dev` (#150).
- An ISR page that set a cookie went out with a shared
  `public, s-maxage=…` Cache-Control next to `Set-Cookie`, so a CDN could
  replay one visitor's cookie to others. A response with `Set-Cookie` and a
  shared Cache-Control now gets `private, no-cache` (all servers and adapters).
  `nowaki start` already kept such responses out of its ISR cache (#150).
- `nowaki dev` now percent-decodes the request path before looking up an app
  file, so islands and files with spaces or non-ASCII names load (they were
  404). Malformed escapes and `..` / `.` segments are refused (#150).
- `nowaki dev` 404'd the client runtime (`/node_modules/@nowaki-dev/runtime/client/*.js`)
  when `@nowaki-dev/runtime` was a symlink out of the app (pnpm workspace,
  `npm link`), so no island hydrated. Files inside that package's own real
  directory are now served; other symlinks and its nested `node_modules` are
  still refused (#150).
- Dev SSR now picks up edits to the app's plain `.js` / `.mjs` modules (such as
  `lib/msg.js`); they were served stale until a restart. Files in
  `node_modules` and outside the app root still load once (#150).
- `?image` applies the EXIF orientation: a portrait phone photo (stored
  landscape with Orientation 6) is emitted upright, with width and height
  swapped to match, in build, dev, and the header-only size read. Image asset
  queries (`?w=`, `?format=`) apply it too. (#150)
- Google CJK fonts no longer preload every `unicode-range` slice on every page
  (121 preloads / 3.1 MB for Noto Sans JP). The numbered slices, which carry
  no subset name, are preloaded only when one covers basic Latin; the
  `@font-face` rules stay, so the browser fetches the slices a page uses.
  (#150)
- MDX footnote ids keep each label distinct: they are built like a Markdown
  entry's (lowercased, non-URL-safe bytes percent-encoded) instead of turning
  every non-ASCII character into `-`, so `[^é]` and `[^ü]` no longer share
  `fn--`. (#150)
- A content entry's `headings` ids match the HTML anchors for multi-line
  headings (a setext heading over two lines, or one with a hard break): the
  text is taken the way comrak anchorizes it, with a break as a space. MDX
  `headings` ids now agree with Markdown's for such headings too. (#150)
- `nowaki prerender --out dist` (or any `--out` that is, contains, or is
  inside `dist/client`, `dist/server`, or `dist/public`) is refused before
  building, instead of deleting the build it renders from. Paths like `dist/`
  and `./dist` are normalized first. (#150)
- Prerender keeps reading the temporary server's stdout for the whole run, and
  passes the app's logs through. It used to stop at READY, so on Linux (where
  Node writes to pipes synchronously) an app that logged more than ~64 KiB
  hung every pending render. (#150)
- Client router: back/forward restores the scroll position of the page you
  return to. It used to restore the position of the page you left.
- Client router: a same-page `#hash` link, and back/forward between such
  entries, no longer re-fetches and re-renders the page (which reset island
  state). It scrolls to the fragment, or to the position saved for that entry.
- Client router: a link to `/page#fragment` lands on the element with that id
  (or `name`) instead of the top of the page. A fragment with no such element
  still lands at the top.
- Client router: a link to a same-origin URL that answers with something other
  than an HTML page (JSON, CSV, `content-disposition: attachment`) or redirects
  to another origin is handed to the browser as a full navigation. Before, the
  response text was swapped in as the page body, or a cross-origin redirect
  showed the error page.

## [0.17.0] — 2026-11-06 · "Mistral": content sites

Packages: `nowaki` / `nowaki-core` 0.17.0 (crates.io, npm), `@nowaki-dev/runtime`
0.16.0, `create-nowaki` / `create-nowaki-app` 0.18.0. New apps start on Preact 11.

Content sites: typed content collections in Markdown and MDX, build-time code
highlighting, responsive images (AVIF), SEO metadata with a generated sitemap,
self-hosted fonts, `public/`, file routes, page scripts, and `<html>` attributes.
A static Astro site moves over with the migration guide.

### Added
- **Content collections** (v0.17). Each directory under `content/` is a
  collection, declared in `content/config.ts` with
  `defineCollection({ schema })`. Any Standard Schema library works.
  - Entries are Markdown files with YAML frontmatter, or `.json` / `.yaml`
    data files (`type: "data"`).
  - Loaders and `staticPaths` read them with `getCollection(name, filter?)`
    and `getEntry(name, slug)` from `@nowaki-dev/runtime/content`.
  - **Markdown is rendered at build time, in Rust** (comrak): GFM tables,
    task lists, strikethrough, footnotes, autolinks. Every heading gets an
    anchor id, and `headings` lists them for a table of contents.
  - Frontmatter is checked against the schema when the app is built and
    when the server starts. An invalid entry fails the build, listing each
    problem as `content/blog/x.md: title: …`. In `nowaki dev`, a change
    under `content/` re-renders on the next request, and errors show in the
    error overlay instead of stopping the server.
  - Typegen adds the collections to `.nowaki/types.d.ts`, so entries are
    typed by their schema's output.
  - Works on `nowaki start`, the node / bun / deno / vercel adapters,
    `nowaki prerender` (`staticPaths` can call `getCollection`), and
    Cloudflare, where the content is inlined into the worker.
  - `examples/hello` has a `docs` collection with `/docs` and
    `/docs/[slug]`.

  Images in Markdown, MDX, and TOML frontmatter come later in v0.17.
- **Code highlighting in Markdown, at build time.** Fenced code blocks with
  a language (` ```tsx `) are highlighted in Rust with syntect when the
  content is built. The colors are inline styles, so no client JS or theme
  CSS is needed, and an enforced CSP allows them.
  - Syntaxes come from two-face (bat's set), which adds TypeScript / TSX,
    Vue, Svelte, TOML, and more to syntect's defaults.
  - The theme is `InspiredGitHub` (light). A theme setting is a follow-up.
  - A block without a language, or with an unknown one, stays plain
    escaped text.
  - The regexes are pure Rust (no Oniguruma C library). The `nowaki`
    binary grows by about 4.8 MB with the syntax and theme data.
- **`public/`** (v0.17). Files in `public/` are served as-is at their own
  path: `public/robots.txt` → `/robots.txt`, `public/fonts/a.woff2` →
  `/fonts/a.woff2`. There is no transform: a `.css` or `.ts` there is sent as
  that file.
  - `nowaki dev` reads `public/` directly, so new files work without a
    restart. `nowaki build` copies it to `dist/public/`.
  - Served by `nowaki start` and the node / bun / deno adapters, with
    `cache-control: public, no-cache` and an ETag (304 when unchanged), since
    the names aren't hashed.
  - The Vercel and Cloudflare adapters and the static output serve them as
    static files. On Cloudflare the Assets directory is now
    `dist/worker/assets`, with `dist/client` under `_nowaki/`. A `public/_headers`
    is placed ahead of the generated rules in the static output's `_headers`.
  - A public file wins over a route at the same path. Dotfiles and
    dot-directories are left out, except `.well-known/`. A file under
    `public/_nowaki/` or `public/__nowaki/` is a build error.
- **Attributes on `<html>` and `<body>`** (v0.17). A route or layout can
  `export const htmlAttrs` / `bodyAttrs`, and `meta()` can return them too:
  `export const htmlAttrs = { "data-theme": "paper" }`.
  - Layouts apply first (root to leaf), then the route, then `meta()`. A later
    value wins, `false` / `null` removes one set earlier, and `class` values
    are joined. `true` renders a bare attribute.
  - Values are escaped. Event-handler attributes (`on*`) are ignored.
  - `export const lang` still sets `lang`, and `htmlAttrs.lang` is used when
    there is none.
  - The SPA router swaps these attributes on client navigation. It changes
    only the ones the server set (listed in `data-nowaki-attrs`), so
    attributes that client code added stay.
- **File routes** (v0.17). A route whose last segment has an extension returns
  a file instead of a page: `routes/feed.xml.ts` → `/feed.xml`, and
  `routes/og/[card].png.ts` → `/og/intro.png` (a param followed by a fixed
  extension).
  - Like an API route, it exports `GET` (or a default handler). A returned
    string or `Uint8Array` is the body, with the Content-Type of the extension.
    A `Response` is sent as it is, and objects are JSON.
  - `nowaki build --adapter static` writes file routes to their own path,
    binary included. Static ones are always written. Dynamic ones are written
    from `export const staticPaths`. `export const prerender = false` skips
    one.
  - File routes get no typegen entry, page budget, or route CSS. The SPA
    router leaves links that end in a file name (`/feed.xml`, `/robots.txt`)
    to the browser.
  - A page file's name can't end in a dot followed by letters or digits
    (`v1.2.tsx`); name such a page `v1.2/index.tsx` instead.
- **Page scripts** (v0.17). A route or layout can ship plain browser modules
  with no island, like Astro's `<script>`:
  `export const scripts = ["../scripts/hero.ts"]`.
  - Each listed module is bundled like an island, npm imports included, and
    loaded as `<script type="module">`, with preloads for its chunks. The
    module never runs on the server.
  - The list is read at build time, so it must be an array of string literals
    (relative paths or package names). An unreadable list or a missing module
    fails the build.
  - Layouts' scripts come first, and duplicates load once. Scripts count in
    the route's first-load JS and `budget`.
  - On client navigation the SPA router loads the new page's scripts and then
    dispatches `nowaki:page-load` on `document`. A module runs once, so a
    script that sets up the DOM should also listen for that event.
- **`<Image>` and `?image` imports** (v0.17).
  `import hero from "./hero.jpg?image"` gives the image's size and generated
  variants. `<Image src={hero} alt="…" />` from `@nowaki-dev/runtime/image`
  renders a `<picture>` with them.
  - Variants: AVIF, then the original format (JPEG / PNG / WebP) as the
    fallback. Widths are 640, 960, 1280, and 1920 below the original, plus the
    original (at most 2560); nothing is upscaled.
    `?w=400,800&image` picks the widths, and `q=` the AVIF quality (default
    60).
  - `width` / `height` come from the file, so there is no layout shift.
    `loading="lazy"` and `decoding="async"` are the defaults, and `sizes`
    defaults to the rendered width.
  - AVIF is encoded in pure Rust (ravif / rav1e without asm), so the release
    builds stay free of C codecs. Lossy WebP isn't offered, since it would
    need libwebp.
  - Every variant is cached in `node_modules/.cache/nowaki/images`, so a
    rebuild or a dev reload doesn't encode again. In dev, variants are encoded
    on first request at `/__nowaki/image`.
  - The image codecs are optimized in debug builds too
    (`[profile.dev.package]`), since unoptimized AVIF takes tens of seconds
    per image.
- **Local images in Markdown** (v0.17). `![alt](./hero.jpg "title")` in a
  content entry becomes the same `<picture>`, resolved relative to the entry.
  A missing file fails the build. Root-relative (`/logo.svg`, from `public/`)
  and remote URLs stay as written.
- **SEO and metadata** (v0.17).
  - `site` in nowaki.config (or `NOWAKI_SITE`, which wins) is the site's URL.
    The build writes it to `dist/server/site.json`, so the adapters and the
    edge have it too. Loaders, `meta()`, and file routes read it as
    `ctx.site`.
  - A typed `meta` writes the head tags: `description`, `canonical` (`true`
    for this page), `robots`, `openGraph`, `twitter`, and `jsonLd`. Use
    `export const meta = {...}`, or a `meta()` function of the loader data.
    - Relative URLs resolve against the site, and Open Graph / Twitter fall
      back to the page's title and description.
    - JSON-LD can't close its `<script>`.
    - A layout's `meta` object sets defaults for the pages under it;
      `openGraph` and `twitter` merge one level deep.
  - With a site, `sitemap.xml` (every page, including dynamic ones from
    `staticPaths`) and `robots.txt` are generated, unless a route or a
    `public/` file provides them. The static output writes both.
    - `export const sitemap = false` leaves a page out, and so does a static
      `meta.robots` of noindex.
- **MDX** (v0.17). `.mdx` files are pages (`routes/guide.mdx`) and content
  entries (`content/docs/x.mdx`): Markdown with JSX, `{expressions}`, and
  `import` / `export`.
  - They are parsed in Rust (markdown-rs: CommonMark, GFM, MDX) and compiled
    to TSX before the usual transform. Imported components and islands work as
    in TSX, in dev, the builds, and every adapter. No JavaScript runs to
    compile them.
  - Fenced code is highlighted like Markdown, local images go through
    `?image` / `<Image>`, and heading ids match Markdown's. Each module exports
    `headings`.
  - A content entry's frontmatter is validated like a Markdown entry's.
    `entry.render()` returns `{ Content, headings }`; render `<Content />`
    where a Markdown entry uses `html`.
  - YAML frontmatter in an `.mdx` page is ignored; pages use `export const`
    (`title`, `meta`, …).
- **Self-hosted fonts** (v0.17). `fonts` in nowaki.config, for example
  `{ family: "Inter", provider: "google", weights: [400, 700], subsets: ["latin"] }`
  or `{ family: "Brand", src: "./fonts/brand.ttf" }`, is built at build time.
  - Google fonts are downloaded once and served from the site, so pages never
    request a third-party host. There is one woff2 per subset with its
    `unicode-range`, so a page loads only the subsets it uses. Downloads are
    cached, so later builds work offline. Local fonts are copied as they are.
  - Each face gets a hashed file and an `@font-face` (`font-display: swap` by
    default).
  - Each family gets a fallback face (local Arial / Times New Roman / Courier
    New, chosen by `fallback`). Its `size-adjust` and ascent / descent /
    line-gap overrides are computed from the font's own metrics, so text
    doesn't shift when the font arrives.
  - `--font-<family>` (or `variable`) holds the stack, as in
    `font-family: var(--font-inter)`.
  - Every page gets the stylesheet and `<link rel="preload">` for the latin,
    upright faces. `preload: false` turns the preloads off for a family.
  - In dev, fonts build in the background at startup and are served at
    `/__nowaki/fonts/`.
- **A migration guide from Astro**
  ([docs/migrate-from-astro.md](docs/migrate-from-astro.md)). It was written
  from porting a real portfolio site, whose static output matched the Astro
  build. The port turned up the fixes listed under Fixed.

### Fixed
- These came up while porting an Astro site.
  - The server build compiles every app module that routes, islands, and
    actions import, wherever it lives (`data/`, `sections/`, …). Before, only
    the conventional folders were compiled. A page importing `../data/x.ts`
    built, then failed at prerender with `ERR_MODULE_NOT_FOUND`.
  - CSS `@import` is inlined (relative paths and packages, with
    `@media` / `@layer` / `@supports` conditions). Before, it was emitted as
    written and resolved against the served stylesheet's URL. Remote and
    root-relative imports stay as imports.
  - A layout's `export const head` goes into every page under it. Before, only
    the route's was used.
  - Fonts:
    - A weight range (`weight: "100 900"`, for variable fonts) gave a file name
      with a space and an unquoted `url()` the browser dropped. Font URLs are
      now quoted.
    - A family whose metrics can't be read (woff / woff2) no longer names a
      fallback face that doesn't exist.
  - `nowaki dev` adds the islands runtime, and with it the SPA router, only to
    pages with islands, as production does. Before, links on island-free pages
    were client-side navigations in dev and full loads in production.
  - Prerendering fails the build when a page returns a server error. Before,
    it printed "skipped" and left the page out of the static output.
- Production errors behind a custom `_500` page are logged. Before, an app
  with `routes/_500.tsx` rendered its error page and logged nothing, because
  only the built-in error page logged.
- The CI performance gate built head's Rust into base's target dir. Both had
  the same crate versions, so Cargo reused base's binary, and Rust changes were
  never measured (runtime changes were). Each side now has its own target dir,
  and the job fails if the two binaries match while `crates/` changed.
- Typed meta: `openGraph.image.type` (`og:image:type`, defaulting from the
  image's extension) and `twitter:image:alt` (defaulting to the Open Graph
  image's `alt`).
- **Security:** a shared Jetstream refresh render (one render per `publish`,
  #114) was handed to every connection with the same island and state, without
  checking that connection's own signature. A client that knew a room id could
  join with a forged signature, receive every patch of the room, and get a
  valid signature back to send events with. An expired signature was refreshed
  the same way instead of answering `stale`. A connection now gets the shared
  render only when its signature is the one the renderer had, or when the
  sidecar verifies it (a signature check, no render); otherwise it gets
  `render failed` or `stale`. Legitimate refreshes still render once per
  publish.
- Live island state is now signed as JSON carries it. A state with an
  undefined-valued property (`{ ...state, error: undefined }`, or an optional
  field left undefined) or a `Date` was signed differently from the JSON the
  client and the Rust session send back, so the next event failed with a
  signature error (403 on `POST /__nowaki/live-event`) and the island stopped
  working.
- One request could fill the `nowaki start` ISR cache entry that anonymous
  visitors get. The cache key read only the first value of each header the
  page varies on, and read a value with non-ASCII bytes as empty. The renderer
  sees every value, though. So `Cookie:` followed by `Cookie: user=attacker`,
  or `Cookie: user=` with a `\xff` byte in it, was rendered for that user and
  stored under the no-cookie key. Requests where a varied header repeats or
  has bytes outside visible ASCII now skip the cache (no lookup, no store). An
  empty header and a missing one now get separate keys.
- CSS Modules no longer corrupt non-ASCII text. The class scoper copied the
  file one byte at a time as Latin-1 characters, so Japanese font names,
  `content: "→"`, emoji and comments in a `*.module.css` came out as mojibake
  in dev, `nowaki start`, adapters and static output. Text outside class
  selectors is now copied through unchanged.
- Production island chunks no longer read undefined names when an island
  imports a binding that a module forwards with `export { x }` /
  `export { x as y }` (a barrel file), or one exported through destructuring
  (`export const { a, b } = obj`). Scope hoisting now follows the forwarded
  import to its binding and records every name a destructuring pattern binds.
  When an import still can't be resolved, the island is emitted unbundled
  instead of hoisted. Before, the build passed and hydration threw a
  ReferenceError.
- `nowaki build` now writes every app module the server can load to
  `dist/server`, including ones reached only through a `"use server"` module,
  `export … from`, or a string-literal `import()`. Such modules (an action's
  `../utils/` import, for example) were missing, so `nowaki start` returned 500
  with `ERR_MODULE_NOT_FOUND` where dev worked. String-literal `import()`
  specifiers in server output are also rewritten to `.js`, like static imports.
- **Security (dev):** `nowaki dev` refuses requests whose `Host` is not
  `localhost`, `127.0.0.1` or `[::1]` (403), unless it was started with
  `--host`. A page on another domain could rebind its name to 127.0.0.1 and
  read dev responses: server-only source with its source map, `/@fs/` files,
  and files such as `.npmrc`. The MCP endpoint and the WebSocket upgrades
  already checked this; app files and the other `/__nowaki/*` routes did not.
- A `console.log` in a plugin hook no longer kills the plugin host. Rust
  stopped reading the host's stdout after the handshake, so the host's next
  stdout write failed with EPIPE and it exited. Every transform after that was
  skipped without an error, and dev served untransformed source with a 200.
  The host now sends plugin console output to stderr, Rust keeps reading its
  stdout, and a failed hook (the host is down, a plugin threw, `.tsrx` has
  compile errors) is reported as an error in dev and fails the build.
- **`_middleware`, `_layout` and `error.tsx` inside a `[param]` directory now
  apply.** Their prefix kept the directory name (`/org/[org]`) and was compared
  as a plain string with the request path, so `routes/org/[org]/_middleware.ts`
  never ran (an auth guard there was skipped) and the layout never wrapped the
  pages. A prefix is now matched segment by segment: a `[param]` directory
  matches any one path segment, `[...rest]` the rest, and a literal directory
  the percent-decoded segment (so `/%61dmin/x` no longer skips
  `routes/admin/_middleware.ts`). Middleware still goes by the URL, for every
  request under its directory: pages, API routes and 404s, whichever route
  serves them. Layouts and `error.tsx` go by where the route file is, like the
  build's layout CSS: `routes/org/[org]/_layout.tsx` wraps the files inside
  `routes/org/[org]/`, not the sibling `routes/org/[org].tsx`. The same holds
  for literal names: `routes/admin.tsx` is no longer wrapped by
  `routes/admin/_layout.tsx`, whose CSS the build never gave it.
- **A malformed percent-escape in the path is a 404**, not a `URIError` thrown
  out of the request handler.
- **A cookie with a malformed percent-escape (`_ga=50%`) no longer makes every
  page that reads `ctx.cookies` return 500.** Each cookie is decoded on its own;
  one that fails to decode keeps its raw value.
- Jetstream islands now work on a page reached by client (SPA) navigation.
  The router swapped in the new `<body>`, but scripts parsed that way never run,
  so live.js didn't load when the previous page had no live islands. When it
  had, the open socket never joined the new page's islands, so their buttons
  did nothing. The router still runs none of the fetched body's scripts (so
  nothing else in the page's HTML runs or picks up the CSP nonce). It loads
  live.js (`id="nowaki-live"`, same origin only) if it isn't running yet, and
  otherwise calls `window.__nowakiLive.sync()`. The new page's islands replace
  the old ones on the socket (`join` with `replace: true`, in live.rs and the
  JS hub): the old ones' rooms and topics go, their queued events and
  refreshes are dropped, and a render still in flight for the old page is
  discarded, even when the new page reuses its nid (a Router Cache revisit).
  A page without live islands closes the socket. Patches and errors carry the
  server's count of replacing joins, and live.js drops one sent for the previous
  page (a click just before navigating could otherwise land on the new page).
- Node children no longer outlive a killed `nowaki`. That covers the dev and
  production sidecars, the prerender server, and the plugin host. When
  `nowaki` was stopped with SIGKILL (or crashed), it couldn't stop them, and
  they lingered with PID 1 as their parent. Fifty-one such sidecars had piled
  up over four days on one machine. Each child now gets a stdin pipe and exits
  when it closes, which happens however the parent ends. Run on their own (an
  adapter's `node index.mjs`), the scripts behave as before.
- These came up while porting an Astro site.
  - The server build compiles every app module that routes, islands, and
    actions import, wherever it lives (`data/`, `sections/`, …). Before, only
    the conventional folders were compiled. A page importing `../data/x.ts`
    built, then failed at prerender with `ERR_MODULE_NOT_FOUND`.
  - CSS `@import` is inlined (relative paths and packages, with
    `@media` / `@layer` / `@supports` conditions). Before, it was emitted as
    written and resolved against the served stylesheet's URL. Remote and
    root-relative imports stay as imports.
  - A layout's `export const head` goes into every page under it. Before, only
    the route's was used.
  - Fonts:
    - A weight range (`weight: "100 900"`, for variable fonts) gave a file name
      with a space and an unquoted `url()` the browser dropped. Font URLs are
      now quoted.
    - A family whose metrics can't be read (woff / woff2) no longer names a
      fallback face that doesn't exist.
  - `nowaki dev` adds the islands runtime, and with it the SPA router, only to
    pages with islands, as production does. Before, links on island-free pages
    were client-side navigations in dev and full loads in production.
  - Prerendering fails the build when a page returns a server error. Before,
    it printed "skipped" and left the page out of the static output.
- Typed meta: `openGraph.image.type` (`og:image:type`, defaulting from the
  image's extension) and `twitter:image:alt` (defaulting to the Open Graph
  image's `alt`).

### Changed
- **A module cache hit no longer asks the plugin host.**
  - The module cache used to be keyed by the source after the plugins ran,
    so every load, hits included, first made a round trip to the Node
    plugin host (and compiled MDX).
  - It's now keyed by the file's own text plus a hash of nowaki.config, so a
    hit returns before any plugin runs. The plugins' output is also kept per
    version of a file, so the graph, chunking, and budgets reading a module
    again don't run them again.
  - On the example app (two plugins, `.tsrx`) a warm build went from about
    0.35 s to 0.25 s, and dev's first render of a page got faster too.
  - This assumes plugins depend on the file and nowaki.config. A plugin
    reading other files or the environment should be reflected in one of
    them, or its cached output can go stale.
- **Content builds no longer decode every referenced image.**
  - A Markdown image's size is read from the file's header, and the pixels
    are decoded only when a variant isn't cached yet.
  - Each file's image set is built once per build, however many entries
    reference it. The images are built after the entries are read, all
    unique files in parallel. Building them inside the parallel read could
    deadlock a cold build: a worker waiting on a photo it was itself building
    picked up another entry that needed the same photo.
  - Entries are read and rendered in parallel.
  - On a 500-entry docs site (four photos, 1,500 code fences), a build with
    the caches warm went from 2.3 s to 0.25 s. Before, about 86% of it was
    decoding the same four JPEGs 500 times.
- AVIF for `<Image>` / `?image` encodes at rav1e speed 9 (was 7). On photos this
  is about 30% faster for the same or a slightly smaller file, which matters
  for a cold build (variants are cached after it).
- Static output: canonical URLs, the default `og:url`, and `sitemap.xml` give
  page URLs a trailing slash (`/docs/a/`), matching the files the static
  output writes (`docs/a/index.html`). A static host would otherwise redirect
  each one. Servers (`nowaki start`, the adapters) keep the route's own path.
- **Highlighted code is cached on disk** (`node_modules/.cache/nowaki/highlight`)
  for Markdown entries and MDX alike. Syntect's grammars (TypeScript alone takes
  about 150 ms to compile) load only on a cache miss, so a rebuild or a dev
  reload of a docs site doesn't pay for them again. On the example app a
  rebuild goes from about 0.5 s to 0.34 s.
- **Less client JS on every page with an island.**
  - **No `preact/jsx-runtime` chunk.** Client builds resolve it to a
    227-byte wrapper around Preact's `createElement` (in
    `@nowaki-dev/runtime/client/jsx-runtime.js`), which ships anyway. In
    the browser it behaves the same: `key` leaves props, function
    components keep `ref`, and children stay in `props.children`. This
    saves about 0.7 KB gzip per page.
  - **The SPA router loads on intent.** It used to load at idle on every
    page. Now it starts loading when a same-origin link is hovered,
    focused, or touched. A click that comes before it (keyboard, script) is
    replayed as a client navigation once the router arrives. Visitors who
    don't navigate never download its 2.4 KB.
  - `examples/hello` `/`: 9.76 → 9.08 KB first load. `/tsrx`: 8.74 →
    8.06 KB.
  - The size gate's app: 8.63 → 8.22 KB eager, plus a 2.77 KB router that
    no longer loads by default. Its baseline is updated.
- **CI gates performance, not just client JS size.** A new "Performance
  (regression gate)" job runs on pull requests that touch `crates/`, the
  runtime, or `Cargo.lock`. It builds the PR and its base branch in the same
  job, then measures `examples/hello` alternately, 3 rounds each: `nowaki
  build` time, `nowaki dev` startup, and `nowaki start` throughput and TTFB
  on `/about` (oha). The PR fails when the median gets worse than allowed:
  25% for build and dev, 15% for req/s, 25% for TTFB, with a small
  absolute allowance. An A/A run of the same build on one machine stayed
  within 5%. `node benchmarks/ci-perf.mjs --base <dir> --head <dir>` runs it
  locally.

## [0.16.3] — 2026-11-06 · security patch

Packages: `nowaki` / `nowaki-core` 0.16.3 (crates.io, npm), `@nowaki-dev/runtime`
0.15.3, `create-nowaki` / `create-nowaki-app` 0.17.3. Update both `nowaki` and
`@nowaki-dev/runtime`: the fixes are split between the binary and the runtime.

These come from a bug hunt on the v0.17 branch; each finding was confirmed by an
independent check before it was fixed.

### Security
- **A forged Jetstream signature could receive a shared room refresh.** When a
  publish refreshed several connections showing the same island and state, only
  the first connection's signature was checked. Another connection with a forged
  signature got the room's HTML and a valid signature, and could then send
  events. An expired signature was refreshed instead of answering `stale`. Now
  every connection's signature is checked (a verify-only call, no extra render)
  before it shares the result.
- **The `nowaki start` ISR cache could store a personal page under the
  anonymous key.** The key used only the first value of a varied header, and
  mapped non-ASCII values to empty. A request with `Cookie:` and a second
  `Cookie: user=…` header was cached as anonymous and served to everyone. Now
  the key uses every value, and a request whose varied header repeats or isn't
  visible ASCII skips the cache.
- **`_middleware` in a dynamic directory never ran.** `routes/[org]/_middleware.ts`
  (and `_layout`, `loading`, `error` there) didn't apply, so an auth check in
  it was bypassed. Middleware now matches the request URL against its
  directory, with `[param]` matching any segment and literal segments compared
  decoded (`/%61dmin` is still under `routes/admin/`). Layouts and boundaries
  apply to route files inside their directory.
  - Behavior change: a page file next to a same-named directory
    (`routes/admin.tsx` beside `routes/admin/_layout.tsx`) is no longer wrapped
    by that directory's layout, matching the CSS the build already gave it.
    Middleware still covers its URL.

### Fixed
- A state with an `undefined`-valued key or a `Date` no longer fails the
  Jetstream signature check on the next event.
- A malformed percent-escape in the path gives 404, and one in a cookie keeps
  that cookie's raw value, instead of a 500 on every page reading `ctx.cookies`.

## [0.16.2] — 2026-11-05 · security patch

Packages: `nowaki` / `nowaki-core` 0.16.2 (crates.io, npm), `@nowaki-dev/runtime`
0.15.2, `create-nowaki` / `create-nowaki-app` 0.17.2. The fix is in the runtime:
update `@nowaki-dev/runtime` to 0.15.2.

### Security
- **ISR pages that depend on the request could be shared by a CDN.**
  - An ISR page (`export const revalidate`) was always sent with
    `cache-control: public, s-maxage=…, stale-while-revalidate`. What its
    render read from the request (cookies, `accept-language`, …) went only
    into the internal `x-nowaki-vary` header. The `nowaki start` cache uses
    that header, but `start` strips it, and the adapters never turn it into
    HTTP `Vary`.
  - So a CDN in front of `nowaki start`, or the edge cache of an adapter's
    host (for example Vercel's), could store one visitor's page (a page that
    read `ctx.cookies`) and serve it to others. This also happened when the
    render read every header or the request body, which `nowaki start`
    already refused to cache.
  - Now:
    - A render that read `cookie`, `authorization`, the whole header set, or
      the body gets `cache-control: private, no-cache`. That means never
      shared. `Vary: Cookie` alone isn't enough, because some CDNs ignore
      it.
    - A render that read other headers stays `public, s-maxage=…` and sends
      `Vary` naming them.
    - The query string needs nothing, because every cache keys by the URL.
    - `streaming = true` pages get the same treatment: their loaders run
      before the headers are sent.
    - `streaming = "early"` pages send their headers before any loader runs,
      so they are never marked shareable.
  - `nowaki start` still caches cookie variants apart internally, as before.

## [0.16.1] — 2026-11-05 · patch

Packages: `nowaki` / `nowaki-core` 0.16.1 (crates.io, npm), `@nowaki-dev/runtime`
0.15.1, `create-nowaki` / `create-nowaki-app` 0.17.1. New apps get
`@nowaki-dev/runtime@^0.15.1` and `nowaki@^0.16.1`.

CSS that routes, layouts, and their components import now reaches the page,
as linked stylesheets. A plain `.css` import's default export is its text.
`nowaki dev` no longer drops quick changes, and no longer reloads on its own
cache writes on Windows.

### Fixed
- **CSS imported by routes and layouts now reaches the page.** Only islands
  ship JS to the browser, so `import "../styles/site.css"` in a route,
  layout, or component they use used to go nowhere: the server build
  replaced it with an empty module.
  - The build now follows each page route's imports (the route, every
    `_layout` above it, and the components they use), and writes each CSS
    file once to `dist/client` as `<name>.<hash>.css`. CSS Modules are
    scoped the same way as their class names, and CSS from packages is
    included too.
  - The page's `<head>` gets a `<link rel="stylesheet">` for each file,
    layouts first, before the route's own `head`. That covers
    `nowaki start`, every adapter, `nowaki prerender`, and streaming
    shells.
  - The SPA router swaps the links on client navigation.
  - `nowaki dev` links them from the dev server (`/__nowaki/css`, which
    serves only `.css` files under the app) and reloads on change.
  - The manifest gets a `routeCss` field.
- **A plain `.css` import's default export is its text**, as
  `nowaki-env.d.ts` declares. Before this change it was an empty module,
  so `import css from "./a.css"` failed with "does not provide an export
  named 'default'". This works on the server and on the client, so
  `` export const head = `<style>${css}</style>` `` works.
- **`nowaki dev` no longer drops quick changes, and stops reloading on its
  own cache writes on Windows.**
  - Changes are batched until 100 ms pass without one, then applied in one
    reload. A change inside the old 100 ms window used to be ignored.
  - Watched paths are compared by component. Before this change, the
    `/node_modules/` checks never matched Windows `\` paths, so every
    cache write reloaded the server modules and reset their state.
- **`nowaki prerender` names the `staticPaths` error** (`staticPaths
  failed: TypeError: …`). Before this change, it said only "see the error
  above".
- CSS strings embedded in JS (CSS shims, CSS Modules, CSS text) are now
  escaped as JavaScript, so control characters can't produce invalid
  modules.

### Upgrade notes
- Pages whose routes, layouts, or components import CSS now link it. If an
  app worked around the old behavior by importing the same CSS in an
  island, or by inlining it, it may now load the CSS twice. That is
  harmless, but the workaround can be removed.

## [0.16.0] — 2026-11-05 · "Chinook"

Packages: `nowaki` / `nowaki-core` 0.16.0 (crates.io, npm), `@nowaki-dev/runtime`
0.15.0, `create-nowaki` / `create-nowaki-app` 0.17.0. New apps get
`@nowaki-dev/runtime@^0.15.0` and `nowaki@^0.16.0`.

"Show it with numbers":
- **Speed.** `nowaki start` renders about 4x faster than 0.15. In a local
  run of the comparison app it outpaced Astro on post pages (1.5x req/s)
  and on `/` (2.2x req/s), and its TTFB was lower.
- **Fewer round trips.** ISR pages are cached from the first request,
  responses are pre-compressed with 304s, and streamed responses are no
  longer buffered.
- **Budgets.** Every build reports the first-load JS of each route and
  fails when a route goes over its budget.
- **Tooling.** `nowaki dev` serves an MCP endpoint for coding agents.

It also finishes v0.15: stale notifications, rooms that survive a restart,
and a 1000-connection fan-out benchmark, with publish refreshes now rendered
once.

### Upgrade notes
- `nowaki start` renders every ISR page once right after startup, so route
  middleware and loaders run at boot. `NOWAKI_ISR_WARM=0` turns this off.
- `nowaki start` stops its Node process with SIGTERM and a 3 s grace period,
  where it used to kill it outright. It writes rooms to
  `.nowaki/live-rooms.json`; set `NOWAKI_LIVE_ROOMS_FILE=off` to keep them
  in memory only.
- `nowaki build` writes `.br` / `.gz` siblings into `dist/client`, so a
  static host that uploads the whole directory uploads those too.
- A route with `export const budget` fails the build when it goes over.
  Routes without one only get the report.
- Live islands are now recognized by an exported binding named `live` in
  the AST. An island that only *mentions* `export const live` in a comment
  becomes a client island again.

### Added
- **`export const streaming = "early"`** (#112) sends the document shell
  before any loader runs, so the first byte doesn't wait for data. On
  `examples/hello` `/stream-early`, with a 300 ms loader, the shell arrives
  in about 3 ms. Once the shell is sent, the status and headers are fixed:
  - `meta` sees only the static `title` / `head`.
  - A loader redirect becomes a client-side `location.replace`.
  - A loader error renders the nearest `error.tsx` in the page, with the
    status still 200. The error message appears only in dev.
  - Cookies set by a loader are not sent.

  `streaming = true` is unchanged: loaders run first, then the shell is
  sent and the body streams.
  The route JS report counts the islands runtime for any streaming route.
  The shell always loads it, even on a page with no islands (5.96 KB on
  `/stream-early`).
- **Build hints for islands that could ship no JS.** `nowaki build` reads
  each client island's AST and points out two kinds:
  - Islands that only keep state (`useState` / `useReducer`) and handle
    click or form events (`onClick`, `onSubmit`, `onInput`, `onChange`).
    Rewritten as live islands, they ship no JS, and pages where they are the
    only client island lose the islands runtime too. The catch is a server
    round trip per event.
  - Islands with no state and no event handlers, which would render the same
    as plain components.

  No hint is given when an island uses other hooks, other events, `ref`,
  browser globals, or imports anything but preact / React / CSS.
  `NOWAKI_HINTS=0` hides the hints. In `examples/hello`: Counter,
  ReactCounter, and TsrxCounter could be live, and Badge needs no island.
- **First-load JS per route, and budgets that fail the build.** Every
  `nowaki build` and `nowaki prerender` now prints the gzip size of the JS
  each page route loads first, and writes the same data to
  `dist/route-js.json`.
  - Counted: the islands runtime and its preloads, every client island the
    page can render (found through the import graph from the route and each
    `_layout` above it, components included), and the live runtime for live
    islands. The lazy SPA router chunk is not counted.
  - A route sets `export const budget = { js: <KB> }`, and the build fails
    when the route goes over it. `{ js: 0 }` means the page ships no client
    JS.
  - The value is read from the AST. It must be a number literal, and an
    unreadable `budget` fails the build instead of being ignored.
  - `examples/hello` sets `{ js: 12 }` on `/` (9.76 KB today) and
    `{ js: 0 }` on `/about`.
  - `scripts/route-js-e2e.mjs` checks the report against the pages
    `nowaki start` serves. Each served chunk must be one the report counted;
    18 of 19 static routes match exactly. The other one is `/stream`, whose
    islands load later.
- **`nowaki dev` MCP endpoint:** while `nowaki dev` runs, a coding agent can
  inspect the app over MCP (Streamable HTTP) at
  `http://127.0.0.1:<port>/__nowaki/mcp`. The startup banner prints the URL and
  the command that adds it to Claude Code:
  `claude mcp add --transport http nowaki http://127.0.0.1:<port>/__nowaki/mcp`.
  The tools are read-only. `routes` lists the route table in match order, with
  kind, file, exports, ISR `revalidate`, and `csrf`. It also lists layouts,
  middleware, and boundaries. `module_graph` shows a file's imports and
  importers, and the islands with their `live` flag. `recent_errors` returns
  the last 50 build (transform), SSR, live, and HMR errors with timestamps,
  file, and stack. `dev_config` shows the port, the `NOWAKI_*` flags, and the
  Jetstream connections and rooms. The endpoint answers only loopback clients
  with a loopback `Host` / `Origin`, also under `--host`. `nowaki start` and
  the adapters don't serve it.
- **Jetstream stale notifications:** an event on a page older than
  `NOWAKI_LIVE_MAX_AGE` (24 h by default) used to fail like a forged one.
  The server now tells the two apart. A genuine, expired signature comes back
  as `reason: "stale"` over WebSocket and as HTTP 409 over POST. The client
  dispatches a cancelable `nowaki:live-stale` event and, unless the app calls
  `preventDefault()`, reloads the page to get fresh signed state. A tampered
  or future-dated signature is still rejected as before (`403`).
- **Jetstream rooms survive a restart:** `nowaki start` writes the rooms'
  shared state to `.nowaki/live-rooms.json` and loads it on the next start.
  It writes at most every 2 s after a change, through a temp file and a
  rename, and once more on shutdown. `nowaki start` now stops its Node
  process with SIGTERM and a 3 s grace period before killing it. Set
  `NOWAKI_LIVE_ROOMS_FILE` to choose another file (relative to the app), or
  `off` to keep rooms in memory only. A shared state that JSON can't hold
  (BigInt, a cycle) logs a warning and is not saved. This applies to a single
  process only: `nowaki dev` and the adapters don't save rooms.

### Changed
- **One render per publish for live queries and rooms** (#97). On a
  `publish(topic)`, every subscribed connection used to ask the renderer for
  its own refresh. Node renders one at a time, so the last of 1000
  connections waited for all the others.
  - Now the first connection renders, and connections with the same island,
    state, and topic reuse that result.
  - A render is reused only when the island has no `live.authorize` and the
    render never called `getContext()`. The runtime reports this, so
    anything that reads the request is still rendered per connection.
  - `examples/hello` has a new `LiveViewer` island, which shows the
    viewer's name. It is the per-connection case.
  - Measured locally with `benchmarks/live-fanout.mjs` at 1000 connections:
    - rooms: per-message p95 68 → 28 ms, everyone p50 69 → 24 ms;
    - live query: per-message p95 65 → 31 ms, everyone p50 62 → 25 ms.
- **Streamed responses reach the client as they are written** (#90). Before
  this change, `nowaki start` and `nowaki dev` read each response from the
  Node renderer in full before sending it on. With a
  `ReadableStream` API response, an SSE endpoint, or a streaming-SSR page,
  the client got nothing until the last byte. Non-page responses now pass
  straight through, and dev streams every response.
  - With 600 ms between two chunks, the first byte arrives in about 4 ms.
    It used to take about 400 ms.
  - Regular pages are still read whole, because Rust assembles their HTML
    from the renderer's JSON.
  - A `streaming = true` page still waits for its loader before the shell
    is sent. The example and its comments now say so.
- **The npm `nowaki` command no longer keeps a Node process running** (#91).
  On Linux and macOS, the shim now replaces itself with the Rust binary
  (`process.execve`, Node 22.15+ / 23.11+), so it no longer runs the binary
  as a child process. `npx nowaki start` used to leave a ~45 MB Node
  process running next to the server. It also forwarded signals indirectly.
  Windows and older Node versions keep the child-process fallback.
- **ISR pages are cached from the first request.** Right after startup,
  `nowaki start` renders every ISR page once in the background, so the first
  visitor gets a page from the Rust front instead of waiting for a render.
  - Covered: static routes with `export const revalidate` > 0, plus each
    `staticPaths` entry of dynamic ones. The list is capped at
    `NOWAKI_ISR_MAX`.
  - It renders two pages at a time, through the normal request path, with
    no cookies. A page that varies on a header is stored only under the
    empty value of that header, so it never serves someone else's variant.
  - The renders run route middleware and loaders like any request.
    `NOWAKI_ISR_WARM=0` turns this off.
  - `examples/hello`: 2 pages in 16 ms.
- **Compressed responses and 304s on `nowaki start`.** Before this change,
  every response went out uncompressed, and `/_nowaki/*` assets were read
  from disk on each request.
  - `nowaki build` now writes `.br` (quality 11) and `.gz` (level 9)
    siblings for client JS, CSS, JSON, and SVG files of 1 KB or more. Source
    maps are skipped. The output is reproducible.
  - `nowaki start` holds the assets in memory and picks br, gzip, or none
    from `Accept-Encoding` (q-values included).
  - ISR pages are compressed once, when they are stored.
  - Both send a weak `ETag` and `Vary: Accept-Encoding`, and answer a
    matching `If-None-Match` with `304`.
  - With `NOWAKI_CSP` on, ISR pages are left uncompressed and get no ETag,
    because each response carries a new nonce.
  - Uncached (proxied) responses are not compressed yet.

  The preact runtime chunk in `examples/hello` drops from 12.0 KB to 4.6 KB
  on the wire.
- **About 4x the throughput on `nowaki start` and the Node adapters.** In
  production, every request ran `import()` on the route's module again. The
  module was cached, but with the react-alias loader hooks registered, each
  `import()` made a synchronous round trip to the hooks thread, and that took
  half the CPU time of a page. Production modules are now imported once.
  Measured on `examples/hello`, 50 connections, Apple M2: `/about` on
  `nowaki start` went from 6,056 to 28,752 req/s, and `/api/hello` from
  8,895 to 32,101 req/s. Dev mode is unchanged: it re-imports on every edit.

### Fixed
- **Live islands are detected from the AST.** The build used to look for
  the text `export const live`. A comment containing it turned a client
  island into a live one, which then shipped no JS. `export { x as live }`
  and `export { live } from "…"` were missed and shipped a client chunk.
  Now any exported binding named `live` counts, and comments and strings
  don't.
- **Scope hoisting through a symlinked or verbatim app root** (#92).
  `NowakiCore::new` now canonicalizes the root with `dunce`. Before this
  change, a root opened through a symlink (macOS `/var` → `/private/var`)
  or given as a Windows `\\?\` path matched no resolved module. Every app
  module then became its own chunk, and the route JS report missed islands.
- **Static output no longer ships a live.js that can't work** (#93). Pages
  from `nowaki prerender` and the static adapter used to include live.js in
  POST mode. A static host has no server for its events, so every click
  logged "not applied". Live islands now keep their first HTML and ship no
  script. The build also lists the pages they are on, as a note. The node,
  bun, deno, vercel, and cloudflare adapters still ship live.js.

## [0.15.0] — 2026-11-04 · "Cyclone" (part 1)

Packages: `nowaki` / `nowaki-core` 0.15.0 (crates.io, npm), `@nowaki-dev/runtime`
0.14.0, `create-nowaki` / `create-nowaki-app` 0.16.0. New apps get
`@nowaki-dev/runtime@^0.14.0` and `nowaki@^0.15.0`.

Jetstream 2: live islands work on every deploy adapter (per event over POST),
handlers see the request, `publish()` pushes server-side changes, islands can
share a room, and forms and inputs are live. Still open in v0.15: rooms that
survive a server restart, stale-state notifications, and a fan-out benchmark.

### Upgrade notes
- The deploy adapters now ship `live.js`, so live islands that were static on
  them become interactive (over POST). Pin a page to the old behavior with
  `<meta name="nowaki-live" content="ws">`, which never falls back to POST.
- Room state and `publish()` live in one server process: they don't reach
  other instances, and rooms start empty after a restart.
- On the adapters, set `NOWAKI_LIVE_SECRET` when more than one instance (or
  Worker isolate) can serve a request, or live events fail signature checks.
  The Cloudflare `wrangler.jsonc` now enables `nodejs_compat_populate_process_env`
  so Worker vars and secrets reach `process.env`.

### Added
- **Jetstream rooms:** `live.room(props)` names a room and `live.shared()` is
  its initial state; every island in the same room shares that state, handlers
  receive and return it, and a change re-renders every member (on any
  connection in the process). `data-nowaki-presence="<room>"` shows how many
  connections are in the room. Rooms are held in the server process's memory
  (single process, lost on restart); on the deploy adapters a room island
  renders and handles events, but other members aren't pushed. See `/poll` in
  `examples/hello` for the two-tab demo.
- **Jetstream form events:** `data-live-submit="handler"` on a `<form>` sends
  its fields as an object (no navigation); `data-live-input="handler"` sends a
  field's value while typing, debounced by `data-live-debounce` (ms, default
  150); `data-live-change="handler"` fires on commit. Checkboxes and radios
  send `{ value, checked }`. Children with `data-key` are matched by key when
  a patch is applied, so reordered or filtered rows keep their elements, and a
  focused field's value is never overwritten by a patch.
- **Jetstream live queries:** `live.subscribe` (topics, or a function of the
  state) and `live.load(state, { topic })` on an island, plus `publish(topic)`
  from `@nowaki-dev/runtime`: after server code changes data (an action, a
  server function, an API route), every subscribed island reloads and gets a
  pushed patch without a client event. Under `nowaki dev` / `nowaki start` it
  reaches connections in the same process; on the deploy adapters it is a no-op
  for now.
- **Jetstream request context:** live handlers can call `getContext()` to read
  the cookies and `authorization` / `accept-language` / `user-agent` headers of
  the WebSocket upgrade, and `live.authorize({ name, handler, state, payload })`
  runs before each handler (after the signature check); anything but `true`
  refuses the event with `{ type: "error", reason: "forbidden" }`. Cookies set
  after the socket opened are seen after the next reconnect.
- **Jetstream on the deploy adapters.** Live islands are now interactive on the
  node / bun / deno / vercel / cloudflare adapters: each event is a
  `POST /__nowaki/live-event` carrying the island's signed state, and the reply
  is the new HTML, state, and signature. `nowaki dev` / `start` keep the
  WebSocket and fall back to POST for any event sent while the socket isn't
  open. `<meta name="nowaki-live" content="post">` (or `"ws"`) in a page's
  `head` pins the transport. Presence is only available over the WebSocket.
  The route has the same CSRF gate as server functions (JSON,
  `x-nowaki-live: 1`, cross-site requests rejected) and a 64 KiB body cap.

### Changed
- The scaffolded `AGENTS.md` and `README.md` gain a security checklist
  (`serverFn`, middleware running before the CSRF check, `csrf = true` for
  cookie-authenticated APIs, and the production env vars).
- **Smaller client JS:** the build mangled names but never printed them, so
  client chunks kept their full local names. They are now mangled, annotation
  comments (`/* @__PURE__ */`) are dropped (legal comments stay), and an island
  chunk imports each shared chunk in one statement. On the counter benchmark,
  first-load JS goes from 9.29 to 8.69 KB gzip and the idle-loaded router from
  4.05 to 2.77 KB.
- **Faster `nowaki prerender`:** the temporary prod server and the
  `staticPaths` evaluation (two Node processes) now start together instead of
  one after the other, and up to 8 pages are requested at once (results are
  written in the original order). On an M2, a 10-page blog prerenders in
  119 ms instead of 157 ms and a 1000-page one in 488 ms instead of 675 ms;
  the output is unchanged.

### Fixed
- **Security:** on the node / bun / deno / vercel adapters, the action and
  server-function same-origin checks compare against `Host`, not a
  client-sent `x-forwarded-host`. `x-forwarded-host` is used only behind
  `NOWAKI_TRUST_PROXY=1`, on the Rust front's own sidecar hop (loopback
  `Host`), or on Vercel, whose edge sets it.
- **Builds are reproducible:** an island that hoists several app modules (for
  example two modules in an import cycle) got a different chunk, hash and
  manifest from one build to the next, because the modules' order followed
  hash-set iteration. They are now ordered by path.
- **Security:** `nowaki dev` / `nowaki start` no longer proxy
  `/__nowaki/live-render` (404). That endpoint is the sidecar's internal
  re-render call from `live.rs`, and it trusts its body; reached through the
  public port, a cross-site `text/plain` POST could run live handlers with a
  replayed signed state, and with the new request context it could claim any
  cookie and pass `live.authorize`. The sidecars also match the path exactly.
  (The replay part also shipped in 0.14.1.)
- A Jetstream event can only call the island's own `live.on` handlers, not
  inherited object methods such as `toString`.

## [0.14.1] — 2026-11-04 · security patch

Packages: `nowaki` / `nowaki-core` 0.14.1, `@nowaki-dev/runtime` 0.13.1
(`create-nowaki` is unchanged; new apps already get these through `^` ranges).

### Fixed
- **Security:** `nowaki dev` / `nowaki start` no longer proxy
  `/__nowaki/live-render` (404). That endpoint is the sidecar's internal
  re-render call from the Rust live session, and it trusts its body. Reached
  through the public port, a cross-site `text/plain` POST could run any live
  island handler on a signed state copied from a page, with no CSRF gate. The
  sidecars also match the path exactly.

## [0.14.0] — 2026-11-04 · "Gale" (and "Zephyr" complete)

Packages: `nowaki` / `nowaki-core` 0.14.0 (crates.io, npm), `@nowaki-dev/runtime`
0.13.0, `create-nowaki` / `create-nowaki-app` 0.15.0. New apps get
`@nowaki-dev/runtime@^0.13.0` and `nowaki@^0.14.0`.

### Upgrade notes
- Cross-site non-GET requests to page actions now get **403**. Behind a proxy
  that rewrites `Host`, forward the public host as `x-forwarded-host` (and set
  `NOWAKI_TRUST_PROXY=1` for `nowaki start`). `export const csrf = false` opts
  a route out.
- In production, a server function error other than `ServerFnError` reaches
  the client as a generic `Internal Server Error`. Throw `ServerFnError` for
  messages users should see.
- Live (Jetstream) signatures from earlier versions no longer verify; pages
  left open across the deploy start from fresh state after a reload. Set
  `NOWAKI_LIVE_SECRET` in production.
- Every response now carries default security headers, including
  `cross-origin-opener-policy: same-origin`; a popup flow that needs
  `window.opener` should send its own value (or `NOWAKI_SECURITY_HEADERS=off`).

### Added
- **`npm create nowaki` templates:** `.env.example`, a Security section in scaffolded
  `AGENTS.md`, and (basics template only) `routes/_404.tsx`, `routes/api/health.ts`,
  and a validated `"use server"` example in `actions/echo.ts`.
- **Content Security Policy (opt-in):** `NOWAKI_CSP=report-only` or `enforce`
  sends a policy limiting scripts and style elements to `'self'` plus a
  per-response nonce, which Nowaki adds to every `<script>` / `<style>` in HTML
  responses (`nowaki dev` / `start` while streaming, ISR hits included, and the
  adapters). Island CSS and client navigation re-stamp the nonce on styles they
  insert. `NOWAKI_CSP_REPORT_URI` adds a `report-uri`. A CDN that caches HTML
  reuses the cached nonce.
- **`serverFn(schema, impl)`** validates a server function's first argument
  with any [Standard Schema](https://standardschema.dev) library (zod, valibot,
  arktype) before `impl` runs; invalid input is a 400 with `data.issues`.
  `nowaki build` warns about `"use server"` exports that take arguments without
  it.
- **`ServerFnError(message, { status, data })`**: thrown from a server function,
  its status, message, and `data` reach the client, where the thrown `Error`
  carries `status` and `data`.
- **Default security headers** on every response from `nowaki dev`,
  `nowaki start` (ISR hits and static assets included), all deploy adapters,
  and the `_headers` file `nowaki prerender` writes:
  `x-content-type-options: nosniff`, `x-frame-options: SAMEORIGIN`,
  `referrer-policy: strict-origin-when-cross-origin`,
  `cross-origin-opener-policy: same-origin`, and
  `content-security-policy: frame-ancestors 'self'` when the app sends no CSP.
  A header the response already sets is kept; `NOWAKI_SECURITY_HEADERS=off`
  turns them off.

### Fixed
- **Security:** the cloudflare adapter fills a missing `Host` from the request
  URL, so the action and server-function same-origin checks compare against the
  real host; Web `Request`s may omit it, which made same-origin form posts
  fail and let a cross-origin RPC through. The server-function check now also
  rejects an `Origin` when there is no host to compare it with.
- Jetstream: a live connection no longer stalls while the sidecar re-renders.
  The render runs off the session loop (pings, presence, and new events keep
  flowing), one at a time per connection so each island's state stays in
  order, with up to 32 events queued behind it. A render that takes longer
  than `NOWAKI_LIVE_RENDER_TIMEOUT_MS` (default 10000) or fails is reported to
  the client as `{ type: "error", nid, reason }` (`timeout`, `render failed`,
  or `busy` when the queue is full) and dispatched as a `nowaki:live-error`
  window event; the island keeps its last HTML and state. Before, a hung
  sidecar call blocked the connection with no timeout.
- **Security:** the Rust front (`nowaki dev` / `nowaki start`) no longer passes
  client-sent `x-forwarded-*`, `forwarded`, `x-real-ip`, or internal
  `x-nowaki-*` headers to the Node sidecar. It sets `x-forwarded-host` from
  `Host` itself, so a client can't choose the host the server-function
  same-origin check compares against. Behind a reverse proxy that sets these
  headers, `NOWAKI_TRUST_PROXY=1` uses its `x-forwarded-host` /
  `x-forwarded-proto` (also for the WebSocket Origin check) and keeps
  `x-forwarded-for`.
- The cloudflare adapter renders live (Jetstream) islands with their initial
  state. It ignored `liveIslands`, so a page with a live island returned 500.

### Changed
- **Security:** live (Jetstream) state signatures include their issue time
  (`v1.<iat>.<mac>`) and are rejected after `NOWAKI_LIVE_MAX_AGE` seconds
  (default 86400), so a captured state can't be replayed forever; every patch
  is re-signed, so an active island doesn't expire. Signatures from earlier
  versions no longer verify (live islands on an open page re-render from the
  server after a reload). The key is created on first use, and production
  servers warn at startup when `NOWAKI_LIVE_SECRET` is unset.
- **Security:** in production, a server function error other than
  `ServerFnError` returns a generic `Internal Server Error` (500) and is logged;
  before, its message was sent to the client. Dev still shows the message.
  Request bodies over `NOWAKI_FN_BODY_LIMIT` (default 1 MiB) get 413, and calls
  with more than 16 arguments get 400.
- **Security:** page actions reject cross-site non-GET requests with 403: an
  `Origin` from another site or `null`, or `Sec-Fetch-Site: cross-site`.
  Same-origin form posts and requests without either header (curl,
  server-to-server) are unaffected. API routes log a one-time warning for now;
  `export const csrf = true` rejects there too, and `export const csrf = false`
  opts any route out. Behind a proxy that rewrites `Host`, forward the public
  host as `x-forwarded-host`.
- Docs: clearer SECURITY.md layout (audience map, defenses ↔ AGENTS invariants) and
  contributor pointers in CONTRIBUTING.md.

## [0.13.0] — 2026-11-03 · "Zephyr" (part 1)

Packages: `nowaki` / `nowaki-core` 0.13.0 (crates.io, npm), `@nowaki-dev/runtime`
0.12.0, `create-nowaki` / `create-nowaki-app` 0.14.0. New apps get
`@nowaki-dev/runtime@^0.12.0` and `nowaki@^0.13.0`.

### Added
- **SSG for dynamic routes:** `export const staticPaths` on a `[param]` or
  `[...rest]` route lists the params to prerender (an array, or a sync/async
  function returning one; typed as `StaticPaths`). `nowaki prerender` and the
  static adapter render one page per entry. Values that would escape the output
  directory (`..`, `/`, empty) are rejected.
- `nowaki prerender` writes `404.html` from `routes/_404.tsx`, which static
  hosts (Cloudflare Pages, Netlify, GitHub Pages) serve for unknown paths.

### Changed
- `@nowaki-dev/runtime` accepts **preact 11** (`peerDependencies.preact` is now
  `^10.25.0 || ^11.1.0`) and requires `preact-render-to-string` **6.8.2 or
  later**. preact 11 with an older `preact-render-to-string` renders every page
  to an empty string, so the peer floor now rules that combination out. New
  apps from `npm create nowaki` get `preact-render-to-string@^6.8.2`.
- Nowaki is now a personal open-source project: the license holder and package
  author are Tettu0530, and the repository is `github.com/Tettu0530/nowaki`.
  Security reports go through GitHub private vulnerability reporting.

### Fixed
- `nowaki start` serves `/_nowaki/*` only for build-output file names
  (`[A-Za-z0-9._-]`). The previous check split the path on `/` only, which on
  Windows would have let `\`, drive letters, and `..` reach files outside
  `dist/client`. No released version was reachable this way, because
  `nowaki start` didn't start on Windows before this release.
- React libraries now SSR: `react` / `react-dom` imports inside node_modules
  resolve to `preact/compat` on the server (a Node resolve hook in the dev and
  production sidecars and the node adapter), instead of loading real React and
  failing every hook call. The client alias table also maps
  `react-dom/client`, `react-dom/server`, `react/compiler-runtime`, and
  `scheduler` to their `preact/compat` counterparts, and
  `process.env.NODE_ENV` is defined for client code.
- Jetstream: a reconnect no longer resets live islands to their initial state.
  Patches now carry the signed state, the client stores it on the element, and
  re-joining resumes from it.
- `nowaki build` starts from empty `dist/client` and `dist/server` (and the
  cloudflare / static adapter outputs), so islands you deleted no longer ship.
  `nowaki prerender --out <dir>` replaces only `<dir>/_nowaki` (#18).
- Statically prerendered sites (`nowaki prerender`, the static adapter) include
  `__nowaki/boundaries` (served as JSON via `_headers`), so the SPA router's
  loading/error boundaries work and no longer 404 on static hosts (#19).
- Client navigation applies the target page's `<style>` / `<link>` / `<meta>`
  and `<html lang>` / `dir`, and drops the previous page's. The server marks
  each page's own head content (`<meta name="nowaki-head">` start/end) and the
  router swaps only that region, so styles injected at runtime by CSS-in-JS
  libraries survive navigation (#21).
- Assets imported only from server code (e.g. a font URL in a server-side style
  module) are emitted to `dist/client` with a content-hashed name. They used to
  be referenced as `/_nowaki/<name>` without being written, and without a hash
  despite the immutable cache header (#17).
- **Security:** production servers (`nowaki start` and the node / bun / deno /
  vercel / cloudflare adapters) no longer send stack traces to clients. When a
  route fails and the app's `_500` page also fails (or there is none), the
  response is a plain `Internal Server Error`; the error is still logged. Before,
  the full stack, including absolute file paths, was returned.
- Windows: `nowaki dev` / `nowaki build` / `nowaki start` work (verbatim `\\?\`
  paths, SSR loader file URLs, and `/@fs/` drive-letter URLs).
- `nowaki dev` / `nowaki start` kill their Node children on SIGTERM instead of
  leaving them orphaned.
- The node/bun/deno adapter deploy hint and `start` script work from
  `dist/server`.
- Islands that use `import * as` (or other forms scope hoisting can't
  concatenate) are emitted unbundled instead of losing the import and throwing
  `ReferenceError` in the browser (#24).
- Adapter outputs (node/bun/deno/vercel/cloudflare) no longer ship `live.js`.
  They have no `/__nowaki/live` endpoint, so Jetstream islands there render
  their initial SSR only (Jetstream runs on `nowaki dev` / `nowaki start`).
  The live client also stops reconnecting after 8 consecutive failures.
- The vercel adapter targets the `nodejs22.x` runtime (was `nodejs20.x`,
  deprecated and below the `>=22` engines floor).

## [0.12.1] — 2026-06-15 · security audit

Packages: `nowaki` / `nowaki-core` 0.12.1, `@nowaki-dev/runtime` 0.11.1.

### Security
- Arbitrary file reads are closed: `/__nowaki/ssr-module?path=`, the dev `.env`
  fallback, virtual-module paths, and transform error bodies. Every source read
  goes through one canonicalize-and-allow-root check.
- Server-function RPC requires `application/json`, an `x-nowaki-rpc` header, and
  a same-origin request (CSRF).
- `/__nowaki/live` and `/__nowaki/hmr` check `Origin` in dev and production
  (cross-site WebSocket hijacking).
- ISR learns which query, header, and body inputs a route reads (`Vary`) and
  folds them into the cache key, so one user's page is not served to another
  and query floods do not grow the cache without bound.
- Live-island initial state is HMAC-signed and verified on every event, so a
  client can't forge it.
- Client assets no longer contain absolute build-machine paths (CSS scope ids
  and source-map sources are root-relative).

## [0.12.0] — 2026-06-14 · types, lazy hydration, Vercel

Packages: `nowaki` / `nowaki-core` 0.12.0, `@nowaki-dev/runtime` 0.11.0,
`create-nowaki` / `create-nowaki-app` 0.13.0.

### Added
- **Lazy hydration:** `client:load` (default), `client:idle`, `client:visible`,
  `client:media="<query>"`, and `client:only` on an island's usage site control
  when it hydrates. The directives are typed on any component.
- **Typed routes:** `nowaki typegen` (also run by `dev` and `build`) writes
  `.nowaki/types.d.ts`. `@nowaki-dev/runtime/navigation` exports a typed
  `route(pattern, params)` and `<Link>`; unknown paths and wrong params are
  compile errors.
- **Image optimization:** imported PNGs are losslessly re-compressed and
  stripped of metadata at build time (pure Rust, kept only when smaller).
- **Vercel adapter:** `nowaki build --adapter vercel` writes
  `.vercel/output/` (Build Output API v3) with a self-contained Node function.
  Deploy with `vercel deploy --prebuilt`.

## [0.11.0] — 2026-06-13 · scaffold templates

### Added
- **Template selection** in `npm create nowaki` (Astro-style): `-t/--template
  <basics|minimal>` or an interactive menu (default `basics`). `basics` is the
  starter with an interactive island; `minimal` is a single zero-JS page.
- **Polished starter designs** — both templates ship a clean, brand-aligned page
  (cyan accent, 野分 wordmark, subtle gradient) styled via `<style>` in
  `export const head`, so it works on zero-JS pages too.

Scaffolder-only (`create-nowaki` / `create-nowaki-app`); the CLI stays at 0.10.0
and the runtime at 0.9.0.

## [0.10.0] — 2026-06-13 · DevEx

### Added
- **Interactive `npm create nowaki` wizard** (dependency-free) — prompts for
  project name, package manager (auto-detected), git init, and dependency
  install; sets the package name and tailors the next steps. Non-interactive
  runs (`-y`, CI, pipes) scaffold with defaults and never auto-install (use
  `--install` to opt in). Flags: `-y/--yes`, `--install`, `--no-install`,
  `--no-git`, `--pm`.
- **dev/start banners** — `nowaki dev` and `nowaki start` print a clean banner
  (version, Local URL, ready time, active features). `--host` exposes the server
  on the LAN and shows the Network URL; `nowaki dev --open` opens the browser.
  Color respects `NO_COLOR` and non-TTY.
- **Fuller scaffold** — new apps now include `tsconfig.json` (Preact JSX, bundler
  resolution, `.tsx` extensions, `react`→`preact/compat` paths), `nowaki-env.d.ts`
  (css/asset/virtual/`import.meta.env` ambient types), a `README.md`, and a
  `.gitignore`, so editors give correct IntelliSense out of the box.
- **`nowaki build` summary** — build time, client modules/islands/JS size, server
  modules, and output path.

### Changed
- Missing-dependency errors are now actionable and package-manager-agnostic.
- The runtime (`@nowaki-dev/runtime`) is unchanged and stays at 0.9.0.

## [0.9.1] — 2026-06-13 · scaffolder patch

### Added
- Scaffolded apps (`npm create nowaki`) now ship `AGENTS.md` + `CLAUDE.md` so AI
  coding agents know Nowaki's conventions (islands, loaders/actions, API routes,
  `"use server"`, Jetstream) out of the box. Only `create-nowaki` and
  `create-nowaki-app` move to 0.9.1; the runtime and CLI stay at 0.9.0.

## [0.9.0] — 2026-06-13 · "Beta" (v0.8–v0.9 band)

### Added
- **Server functions (`"use server"`)** — a module with a top-of-file
  `"use server"` directive becomes an RPC boundary. Its exports run only on the
  server; the client gets a tiny `fetch` proxy (implementation and server-only
  deps are stripped from the bundle). Dispatch is allowlisted by a stable
  `module#export` id (the client can't reach arbitrary exports); `getContext()`
  exposes the request's cookies/headers via AsyncLocalStorage. Works in dev,
  `nowaki start`, and on edge adapters.
- **Plugin virtual modules** — plugins gain `resolveId(source, importer)` and
  `load(id)` hooks for modules that don't exist on disk. Client imports bundle
  the generated source inline; SSR inlines it as a self-contained `data:` module.
  Only invoked when normal resolution fails — zero overhead otherwise.
- **Jetstream presence + connection scaling** — a shared hub broadcasts the live
  connection count (`{type:"presence",count}`, mirrored into
  `[data-nowaki-presence]`), pings/expires idle connections (heartbeat), and caps
  concurrent connections (`NOWAKI_LIVE_MAX`), degrading gracefully over the cap.
- **Head-to-head benchmarks** — `benchmarks/head-to-head.mjs` compares Nowaki,
  Next.js, and Astro on the same one-counter app (measuring only what's
  installed, never fabricating). A `bench-regression` CI job gates the
  deterministic client-JS size against `benchmarks/baseline.json`.
- **Documentation site** — `/docs` (built with Nowaki, zero client JS): Overview,
  Quickstart, Routing, Server functions, Jetstream, Plugins, Deploy, and a
  Migrate-from-Next.js guide.

### Notes
- State-preserving (prefresh) HMR remains a follow-up; island hot-swap already
  gives fast feedback. Scoped CSS for TSRX islands also remains on the roadmap.

## [0.6.0] — 2026-06-13 · "Jetstream"

### Added
- **Jetstream islands** — server-reactive islands (the flagship). Mark an island
  `export const live = { state, on }` and it ships **no component JavaScript**:
  state lives on the server (per WebSocket connection), `data-live` events go to
  the Rust server, which re-renders and pushes an HTML patch that a ~2 KB client
  runtime morphs in. Client islands (optimistic UI) coexist on the same page;
  static deploys serve the initial SSR and degrade gracefully.

## [0.5.0] — 2026-06-13 · "Typhoon" (complete)

### Added
- **TSRX bridge** — `.tsrx` files (TSRX statement-container syntax) compile to
  Preact via `@tsrx/preact` and run through the oxc pipeline, in dev and prod.
- **Rust production hot path** — `nowaki start` is a Rust (axum) front that
  serves static assets and assembles the HTML document (island wiring,
  modulepreload) in Rust, delegating only component rendering to a Node sidecar.

## [0.4.0] — 2026-06-13 · "Typhoon" (core)

### Added
- **Deploy adapters** — `nowaki build --adapter <node|static|bun|deno|cloudflare>`:
  a self-contained Node server, static (SSG), Bun/Deno, and a Cloudflare Workers
  (edge) worker.
- **Streaming SSR** — opt-in per route with `export const streaming = true`.
- **Plugin API** — `nowaki.config` `transform(code, id)` hooks (dev + build).

## [0.3.0] — 2026-06-13 · "Monsoon"

### Added
- **Production bundler** — true chunk bundling with scope hoisting, tree-shaking,
  a persistent disk cache, end-to-end source maps, CSS Modules, hashed asset
  imports, and cyclic-dependency handling.
- **Next.js migration** — `react` / `react-dom` alias to `preact/compat`, so
  React-style code and React libraries run unchanged on a single Preact instance.

## [0.2.0] — 2026-06-13 · "Squall"

### Added
- **Routing & data** — nested `_layout`s, `_middleware`, server `loader`s, form
  `action`s, API routes with method dispatch and streaming, `_404`/`_500`, a
  `LoaderContext` (cookies/headers/redirect/json/formData), and an
  island-to-island SPA router.
- **npm-only install** — the CLI ships as prebuilt native binaries via npm's
  optional dependencies; no Rust toolchain required.

## [0.1.0] — [0.1.1] — 2026-06-12 · "Gust" / "Breeze"

### Added
- Initial public alpha: `nowaki dev` / `build` / `start` / `prerender`, islands
  architecture with on-demand oxc transforms, a full-screen error overlay,
  code-frame diagnostics, island hot-swap HMR, `.env` (`PUBLIC_*` exposure), and
  global CSS import.
- Published to crates.io (`nowaki-core`, `nowaki`) and npm (`@nowaki-dev/runtime`,
  `create-nowaki`, `create-nowaki-app`).

[Unreleased]: https://github.com/Tettu0530/nowaki/compare/v0.17.0...HEAD
[0.17.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.17.0
[0.16.2]: https://github.com/Tettu0530/nowaki/releases/tag/v0.16.2
[0.16.1]: https://github.com/Tettu0530/nowaki/releases/tag/v0.16.1
[0.16.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.16.0
[0.15.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.15.0
[0.14.1]: https://github.com/Tettu0530/nowaki/releases/tag/v0.14.1
[0.14.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.14.0
[0.13.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.13.0
[0.12.1]: https://github.com/Tettu0530/nowaki/releases/tag/v0.12.1
[0.12.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.12.0
[0.6.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.6.0
[0.5.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.5.0
[0.4.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.4.0
[0.3.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.3.0
[0.2.0]: https://github.com/Tettu0530/nowaki/releases/tag/v0.2.0
[0.1.1]: https://github.com/Tettu0530/nowaki/releases/tag/v0.1.1
