# RFC 0241: `titleTemplate` for page titles under a layout

Status: In FCP (ends 2026-12-21)
Author: Tettu0530
Pull request: https://github.com/Tettu0530/nowaki/pull/241
Tracking issue: none (ROADMAP "1.x candidates", from the Next.js migration guide)

## Summary

Let a layout (and a page) set `titleTemplate`, a string with `%s`, as a route export or a
`meta` field. The document `<title>` of a page under it becomes the template with the page's title
in place of `%s`: `"%s — Acme"` turns a post titled `"Hello"` into `"Hello — Acme"`. The nearest
template wins, and `titleTemplate: false` turns it off below.

## Motivation

Most sites suffix every title with the site name. Today each page writes it out:

```tsx
export const meta = ({ data }) => ({ title: `${data.post.title} — Acme` });
```

That repeats the suffix in every route, gets forgotten on some, and a rename touches every file.
The layout's `title` export doesn't help: it is a fallback for pages that set none, not a frame
around the ones that do. `docs/migrate-from-nextjs.md` lists `title.template` as a gap; Next.js
has `title: { template, default, absolute }`, Nuxt `titleTemplate`, react-helmet / unhead
`titleTemplate`.

## Design

```ts
// index.d.ts
export interface Meta {
  // …existing fields
  /**
   * Frames the `<title>` of the pages below this module: `%s` is replaced with their title.
   * The nearest module that sets one wins (the page, then layouts leaf → root); `false` turns
   * off a template set further up. A title from this module itself, or from a layout above it,
   * is used as written, so a root layout's `title: "Acme"` stays "Acme" on pages without one.
   */
  titleTemplate?: string | false;
}
export interface PageModule { titleTemplate?: string | false; /* …same JSDoc */ }
export interface LayoutModule { titleTemplate?: string | false; /* …same JSDoc */ }
```

```tsx
// routes/_layout.tsx
export const title = "Acme";            // pages that set no title
export const titleTemplate = "%s — Acme";

// routes/blog/[slug].tsx
export const meta = ({ data }) => ({ title: data.post.title }); // <title>Hello — Acme</title>

// routes/index.tsx: no title → <title>Acme</title> (the layout's own title isn't framed)

// routes/landing.tsx
export const meta = { title: "Acme — the fast one", titleTemplate: false }; // as written
```

Rules, in `documentMeta` (`server/handler.mjs`, `document-meta.mjs` after #236), the same on every
server:

1. The title resolves as today: the page's, else the nearest layout's (leaf → root). Within a
   module `meta.title` wins over the `title` export.
2. The template resolves the same way: the page's `titleTemplate`, else the nearest layout's.
   Within a module `meta.titleTemplate` wins over the export. `false` resolves to no template.
3. The template applies only when the title came from a module **below** the one that set the
   template. A page has nothing below it, so on a page `titleTemplate` only matters as `false`
   (opt out of the layouts' template); a string there is ignored, with a dev warning.
4. `%s` is replaced once, literally (no other placeholders, `%%` is not special). A template
   without `%s` is used as the whole title and logs a dev warning.
5. Only the `<title>` element changes. `og:title` and `twitter:title` keep defaulting to the
   untemplated title ("Hello", not "Hello — Acme"), which is what share cards want; an app can
   set `openGraph.title` to override as today.
6. The 404 and 500 pages get the root layouts' template like any page.
7. Early streaming (`streaming = "early"`): `meta` sees only static exports, as today; the
   template applies to whatever title resolves.

## Compatibility

Additive: a new optional route export and `Meta` field, so a 1.x minor. `api/route-exports.txt`
and `api/runtime.d.ts.txt` gain entries. Apps that don't set it get exactly today's titles.

## Security impact

None. The title is escaped in `document.mjs` as today; the template is app code, not request
input.

## Performance

Not used: one more field read per layer in `documentMeta` (static layers are built once per
module). Used: one string replace per render. No client JS change; the client router already
copies `<title>` from the fetched page.

## Documentation

`docs/guides/seo.md` (titles), the `meta` / `title` sections of `docs/reference/route-exports.md`
(generated from the `.d.ts`), `docs/migrate-from-nextjs.md` (map `title.template`, remove the
gap), and the scaffold templates' root layout (`create-nowaki`), which could show it.

## Alternatives

- **Next.js's object form, `title: { template, default, absolute }`**: one key instead of two,
  but it widens `title` from `string` to a union, which breaks code that reads `Meta["title"]`
  as a string; a separate key is purely additive.
- **A function, `titleTemplate: (title) => string`**: more flexible (conditional suffixes), but a
  `meta` function already covers dynamic cases, and a string can live in a static `meta` object.
  Could be allowed later as an addition.
- **Applying the template to the module's own title too** (Nuxt): a root layout with
  `title: "Acme"` would then print "Acme — Acme" on the home page, which is why Next.js doesn't.
- **Doing nothing**: every page keeps writing the suffix.

## Resolved questions

- A page's own `titleTemplate`: only `false` has an effect there (opting out of the layouts'
  template); a string is ignored with a dev warning (rule 3).
- Open Graph and Twitter titles don't get the template (rule 5); `openGraph.title` still
  overrides them as today.
