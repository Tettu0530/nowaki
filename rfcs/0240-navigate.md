# RFC 0240: `navigate()` for client navigation from islands

Status: Draft
Author: Tettu0530
Pull request: https://github.com/Tettu0530/nowaki/pull/240
Tracking issue: none (ROADMAP "1.x candidates", from the Next.js migration guide)

## Summary

Add `navigate(href, options)` to `@nowaki-dev/runtime/navigation`. Called in an island (after a
form submit, a search box, a keyboard shortcut), it runs the same client navigation a click on a
`<Link>` runs: the page is fetched and swapped, islands hydrate, and history, scroll, loading
boundaries and View Transitions behave as for a link.

## Motivation

An island that has to change the page in code has two options today, both worse than a link:

```tsx
// islands/Search.tsx
function onSubmit(q: string) {
  location.assign(href(route("/search")) + `?q=${encodeURIComponent(q)}`); // full page load
}
```

`location.assign` drops the island state of the whole page, re-downloads and re-runs the runtime,
and skips the router's cache, loading boundaries and View Transitions. The other option is to
render a hidden `<a>` and `click()` it, which works only because the router listens to clicks.
`docs/migrate-from-nextjs.md` lists this gap ("There is no public `router.push()`"); Next.js has
`useRouter().push()`, SvelteKit `goto()`, Astro `navigate()` (with its client router), Remix
`useNavigate()`.

## Design

```ts
// navigation.d.ts
/** Options of {@link navigate}. */
export interface NavigateOptions {
  /** Replaces the current history entry instead of adding one (like `location.replace`). */
  replace?: boolean;
  /** Runs the navigation as a View Transition, as `<Link viewTransition>` does. */
  viewTransition?: boolean;
  /** Passed to {@link href}: the locale to navigate in, or `false` for no locale prefix. */
  locale?: string | false;
  /** Passed to {@link href}: `false` leaves basePath out. */
  basePath?: boolean;
}

/**
 * A client navigation to `path`, as a click on a `<Link href={path}>` would run it. `path` goes
 * through {@link href} (current locale, basePath); a query string and hash are kept. Resolves
 * once the new page is on screen. Browser only: it throws when called during a server render.
 *   navigate(route("/blog/[slug]", { slug }))
 *   navigate(`${href("/search")}?q=${encodeURIComponent(q)}`, { replace: true })
 */
export function navigate(path: StaticRoutePath | Href | string, options?: NavigateOptions): Promise<void>;
```

Behavior:

- **Same as a link.** The router's own `navigate` runs: Router Cache, prefetch reuse, loading
  boundary after 150 ms, error boundary on failure, intercepting routes (a URL a slot intercepts
  opens in the slot, as a link does), scroll to top or to the hash, `nowaki:page-load`, page
  scripts, Jetstream islands re-synced.
- **The router loads on demand.** Today it loads on link intent (hover, focus, touch). `navigate`
  asks `islands.js` for it (the same import the link handler uses) and waits for it, so the first
  `navigate` on a page may take one extra module fetch.
- **Where the router can't run, it falls back** to `location.assign` / `location.replace`: a URL
  on another origin, one outside basePath, a path the router treats as a file (`/feed.xml`), a
  page that has no client router (no islands and no intercepting slot: `navigate` can only be
  called from an island, so this is rare), and a browser without the router's requirements.
- **Only `http:` / `https:` and relative URLs.** A `javascript:` or `data:` URL throws a
  `TypeError` instead of running, the same rule `earlyError` applies to a loader's redirect after
  an early shell. This keeps `navigate(userInput)` from becoming script execution.
- **Server**: calling it during SSR throws `Error("navigate() runs in the browser")`, so a
  component that calls it while rendering fails in dev instead of doing nothing.
- No difference between `nowaki dev`, `nowaki start` and the adapters: it is client code.

Implementation outline: `router.js` sets an internal `window.__nowakiNavigate(url, opts)` (its
`navigate`, plus a `replace` mode that uses `history.replaceState`); `islands.js` exposes its
router loader; `navigation.js` `navigate` builds the URL with `href()`, checks the scheme and
origin, loads the router if needed, and calls it. These globals stay internal (`window.__nowaki*`
is not covered by docs/STABILITY.md).

## Compatibility

Additive: a new export and a new options type in `@nowaki-dev/runtime/navigation`, so a 1.x
minor. `api/runtime.d.ts.txt` gains the two entries.

## Security impact

Client-side only; no server trust boundary changes. The scheme check above is the one new rule:
`navigate()` never runs `javascript:` URLs, even when an app passes it user input. Cross-origin
URLs leave through `location.assign`, as they would with an `<a>`; an app that passes user input
should still check it is a path of its own (the JSDoc says so).

## Performance

Not used: the function is tree-shaken out of island bundles that don't import it; the router
gains a few lines (the `replace` mode). Used: `navigation.js` grows by the function (well under
1 KB gzip, checked by `benchmarks/check-regression.mjs`). No change to pages without islands.

## Documentation

`docs/guides/islands.md` (navigating from an island), `docs/guides/routing.md` (client router),
`docs/migrate-from-nextjs.md` (map `router.push` / `router.replace`, remove the gap), and the
JSDoc in `navigation.d.ts`.

## Alternatives

- **A hook** (`useNavigate()` / `useRouter()`): islands are Preact components, but a function
  works from any island code (event handlers, effects, plain modules) without hook rules.
- **`router.push()` / `router.replace()` names**: closer to Next.js, but the module already
  exports plain functions (`href`, `route`, `localePath`); one function with `replace` matches
  SvelteKit's and Astro's `navigate` / `goto`.
- **Dispatching a synthetic click on a hidden `<a>`**: works today, but it is undocumented and
  can't express `replace`.
- **Doing nothing**: islands keep using `location.assign`, with full page loads.

## Unresolved questions

- A `refresh()` (re-fetch the current page and swap it, like Next.js `router.refresh()`), for
  after a server function changes data. Useful, but separate; it could join this RFC.
- Should `navigate` accept `{ scroll: false }` (keep the scroll position)? Links have no such
  option today.
