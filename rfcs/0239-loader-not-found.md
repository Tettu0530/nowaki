# RFC 0239: `ctx.notFound()` renders the 404 page

Status: In FCP (ends 2026-12-21)
Author: Tettu0530
Pull request: https://github.com/Tettu0530/nowaki/pull/239
Tracking issue: none (ROADMAP "1.x candidates", from the Next.js migration guide)

## Summary

Add `ctx.notFound()` to the request context. Returned (or thrown) from a page loader, an action
or a middleware, it answers the request with the app's `_404.tsx` (or the built-in 404 page) and
status 404, the same response an unmatched URL gets. In an API or file route it answers a plain
`404 Not Found`.

## Motivation

A dynamic route often learns in its loader that the thing asked for doesn't exist:
`routes/blog/[slug].tsx` with a slug that isn't in the database. Today the loader can only set
`ctx.status(404)` and the page has to render its own not-found UI:

```tsx
export const loader = async (ctx: LoaderContext) => {
  const post = await db.post(ctx.params.slug);
  if (!post) ctx.status(404);
  return { post };
};
export default function Post({ data }: PageProps<typeof loader>) {
  return data.post ? <Article post={data.post} /> : <h1>Not found</h1>; // duplicates _404.tsx
}
```

Every such page repeats the not-found markup, its `meta()` has to handle the missing data, and the
result drifts from `_404.tsx`. `docs/migrate-from-nextjs.md` lists this as a gap ("`notFound()`
from a loader … can't hand off to `_404.tsx`"); Next.js has `notFound()`, Remix throws a 404
`Response` to the nearest boundary, SvelteKit has `error(404)`.

## Design

```ts
// index.d.ts, LoaderContext (also what actions and middleware receive)
/**
 * Answers the request with the 404 page (`_404.tsx`, else the built-in one) and status 404,
 * as for a URL no route matches. Return it, or throw it, from a page loader, an action or a
 * middleware. In an API or file route it answers a plain-text `404 Not Found`.
 */
notFound(): NowakiResult;
```

```tsx
export const loader = async (ctx: LoaderContext) => {
  const post = await db.post(ctx.params.slug);
  if (!post) return ctx.notFound();
  return { post };
};
export default function Post({ data }: PageProps<typeof loader>) {
  return <Article post={data.post} />; // data never holds the result (PageProps excludes it)
}
```

Behavior:

- **Page loader, action, middleware**: the handler renders the 404 page exactly as for an
  unmatched path (`render404`: root layouts only, `_404`'s own metadata, status 404). The page
  component and its `meta()` don't run. Cookies and headers set on `ctx` before the call are kept,
  as with every result.
- **Thrown**: `throw ctx.notFound()` works like `throw ctx.redirect()` today, so a helper deep
  in the loader's call stack can end the request.
- **API and file routes**: `404` with `content-type: text/plain` and body `Not Found`. An HTML
  document would be wrong for a JSON client, and an API route that wants JSON returns
  `ctx.json(…, { status: 404 })` as today.
- **ISR**: a 404 is never stored in the `nowaki start` ISR cache and gets no shared
  `Cache-Control`, as for an unmatched path.
- **`streaming = true`**: the loader runs before the shell, so it gets the full 404 response.
- **`streaming = "early"`**: the status and headers are sent before the loader runs. The `_404`
  component renders in place of the page inside the stream and the status stays 200, like a
  loader redirect becoming `location.replace` there. The docs say to avoid `"early"` on pages
  that can 404.
- **Prerender / `static` adapter**: a `staticPaths` entry whose loader returns `notFound()` is not
  written. `prerender.rs` already skips a 404 or a redirect and prints `skipped (404 Not Found)`,
  so this needs no change there.
- Same on `nowaki dev`, `nowaki start` and every adapter: it all happens in
  `server/handler.mjs`.

This builds on #238 (a page loader's result answers the request), which makes `return
ctx.redirect()` and friends work from page loaders in every case.

## Compatibility

Additive: a new method on `LoaderContext`, so a 1.x minor. `api/runtime.d.ts.txt` gains one
entry. Nothing changes for apps that don't call it.

## Security impact

None. No trust boundary changes: the response is the existing 404 page. It doesn't expose whether
a route exists any more than the route's own 200 / 404 does today.

## Performance

Not used: nothing (`toResult` already runs on these return values). Used: one 404 render instead
of a page render. No client JS change.

## Documentation

`docs/guides/data.md` (loaders), the `_404.tsx` section of `docs/reference/file-conventions.md`,
`docs/migrate-from-nextjs.md` (remove the gap, map `notFound()`), the `LoaderContext` JSDoc, and
`examples/hello/routes/docs/[slug].tsx` (today it redirects to `/docs`).

## Alternatives

- **`throw new Response(null, { status: 404 })`** (Remix style): already answers 404, but as an
  empty response, not the 404 page. Making a 404 `Response` render `_404.tsx` would change what an
  existing app gets, so it would be breaking.
- **A `notFound()` export from `@nowaki-dev/runtime`** (Next.js style, `getContext()` inside):
  works outside the loader's arguments, but `getContext()` is null in loaders today; the
  `ctx` method matches `ctx.redirect()`.
- **A nearest `_404.tsx` per directory**: more like Next.js's nested `not-found.tsx`, but a new
  file convention; it can come later on top of this.
- **Doing nothing**: every dynamic page keeps its own copy of the not-found UI.

## Resolved questions

- Layout loaders: out of scope. They keep their return value as the layout's `data`, as #238
  left them, so `ctx.notFound()` works from page loaders, actions and middleware only.
- The 404 page gets no extra props: `props.url` already says which URL was asked for.
