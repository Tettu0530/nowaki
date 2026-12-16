# RFC 0251: OpenAPI document for API routes

Status: Draft
Author: tikipiya
Pull request: https://github.com/Tettu0530/nowaki/pull/251
Tracking issue: none
Implementation: https://github.com/Tettu0530/nowaki/pull/250 (draft, targets 1.1, after this RFC is accepted)

## Summary

`nowaki openapi` and `nowaki dev` can write an OpenAPI 3.1 document for `routes/api`. It lists the browser path, the methods the module exports, and the path parameters. API routes do not declare a request or response schema, so the document does not invent one. The feature is off unless `nowaki.config` sets `openapi`. Production servers do not serve the URL.

## Motivation

An app with `routes/api` has no machine-readable description of those routes. Postman, generated clients, and reviewers have to read the handlers. The route tree already knows the paths and the method exports. That is enough for a document a client generator can load, as long as the document does not pretend to know the body.

Server functions already validate with Standard Schema. API routes do not, and Standard Schema only guarantees that a value can be checked. It has no standard way to read the schema back out. Zod v4 has `z.toJSONSchema()`, Valibot has `@valibot/to-json-schema`, and other libraries differ. Reading every library's schema in the first version would freeze a conversion API before the document itself is agreed.

## Design

### Config

One optional key on `NowakiConfig`, off when omitted or `null`:

```ts
interface OpenApiConfig {
  /** `info.title`. Non-empty; surrounding whitespace is removed. */
  title: string;
  /** `info.version`. Non-empty, not necessarily SemVer; surrounding whitespace is removed. */
  version: string;
}

interface NowakiConfig {
  openapi?: OpenApiConfig;
}
```

`normalizeOpenApi` rejects an empty string and any other key. There is no flag that serves the document from production.

### CLI

```
nowaki openapi [DIR] [-o PATH]
```

`DIR` defaults to `.`. `-o` defaults to `openapi.json`, relative to the app root unless the path is absolute. `-o -` prints the JSON and nothing else. Missing `routes/`, or a config without `openapi`, is an error. The error for a missing key names `GET /__nowaki/openapi.json` and says production does not serve it.

The command checks the runtime, then reads the config through the plugin host, so `basePath`, `trailingSlash`, `site`, and `i18n` are the normalized values.

### Dev and production

`nowaki dev` serves `GET /__nowaki/openapi.json` when `openapi` is set, including under `basePath` (the existing `<base>/__nowaki/*` rewrite). The title, version, and routing are read at startup, like the rest of the routing config. Each request rebuilds the document from the current route files. The response is `application/json; charset=utf-8` and `Cache-Control: no-store`. The URL is 404 when the key is absent, and 500 naming the file when a route module does not parse.

`nowaki start` and the adapters (`node`, `bun`, `deno`, `cloudflare`, `vercel`, `static`) do not mount the route. `/__nowaki/openapi.json` is an internal path, so `nowaki start` returns 404 instead of proxying it to the sidecar.

### What the document contains

OpenAPI 3.1. `info.title` and `info.version` come from the config. `info.description` says schemas are not declared, authentication is not inferred, and `POST`, `PUT`, `PATCH`, and `DELETE` reject cross-site requests unless the route exports `csrf = false`. With `i18n`, it also says a locale prefix is removed before routing. Paths are not repeated per locale.

`servers[0].url` is `site`, or `"/"` when `site` is unset. Paths are browser paths: `basePath` in front, and a trailing slash only for `trailingSlash: "always"`, not after a segment that contains `.` (the same rule as `Front::browser_path`).

Only API route modules are listed (`routes/api/**`, route groups ignored). Pages, file routes (`feed.xml.ts`, including one placed under `api/`), conventions, slots, and intercepting files are left out. Describing file routes is out of scope. A later RFC can take that up if there is demand. A module with no method export and no value `default` is left out.

Methods are the uppercase exports `api-route.mjs` dispatches: `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`. A value `default` covers every method the file does not name, and the operation says so. `export { POST as PUT }` is listed as `PUT`. `export type GET` is ignored. An all-lowercase `get` / `post` / … is an error, matching the runtime. `Get` is not a handler and is omitted. A bare `export *` is an error, because the method names are not in the file. The module is not executed, so a value export is listed even when it is not a function.

`[id]` becomes `{id}` with schema `{ "type": "string" }` and the description "One URL segment." `[...path]` is one parameter. The description says the handler receives a string array and that an OpenAPI template does not match slashes. The schema stays `{ "type": "string" }` so a client generator does not serialize an array into the URL. A `[...name]` that is not the last segment matches one segment, as the router does. `[[...slug]]` is an error (there is no optional catch-all). A repeated parameter name is an error. A literal segment containing `{` or `}` is an error.

`operationId` is the lowercase method, `_`, then the browser path with non-alphanumerics collapsed to `_`. Route files are sorted by file path before ids are assigned (`files.sort()` in `openapi.rs`), so a collision's numeric suffix (`_2`, …) follows sorted file path order. The same tree produces the same ids on every OS. Adding a route can still renumber a colliding id: a new file that sorts earlier takes the unsuffixed id, and the one that had it moves to the next suffix.

### What the document does not contain

No `requestBody`. The only response is `default`, with a description and no content or schema. No `components`. No `security` and no `securitySchemes`. A route that reads `ctx.session` is not marked as cookie auth, because that is not visible from the exports.

`POST`, `PUT`, `PATCH`, and `DELETE` note the default cross-site check. `export const csrf = false` or `true`, including `as const`, `satisfies`, and a type assertion, is read. Any other `csrf` export is described as unknown. `GET`, `HEAD`, and `OPTIONS` do not mention the check.

## Compatibility

Additive, a 1.x minor. Nothing that works today changes when `openapi` is unset: no new route in production, no client JS, no new required config. The implementation also adds entries under `api/` (the config key, the CLI command, `OpenApiConfig`, and the dev endpoint). That restarts the 1.0 release-candidate window, so the implementation waits until after 1.0.0 and targets 1.1. This RFC does not change `api/`.

## Security impact

None of the default defenses change, so the "Defenses enabled by default" table in SECURITY.md stays as it is.

The document is a map of the API. It is off unless the app opts in, and production has no switch that turns the URL on. Dev still uses the same Host check as the rest of `nowaki dev`. The cross-site write check is described from the framework default plus a literal `csrf` export. Authentication is not inferred, so the document cannot claim a route is cookie-authenticated when it is not, or the reverse.

## Performance

When `openapi` is unset, `nowaki start` and the adapters do not mount the route, so a request pays nothing for this feature. `nowaki dev` still has the route registered and answers 404 from the handler. That is one match on a path that is already reserved.

When it is set, only a request to `/__nowaki/openapi.json` walks `routes/` and parses the API modules. Page requests do not. No client JS is added.

## Documentation

`docs/guides/data.md`, `docs/guides/dev-experience.md`, a CSRF bullet in `docs/guides/security.md`, the README feature line, and a CHANGELOG entry. JSDoc on `NowakiConfig.openapi` and `OpenApiConfig`. The reference pages (`docs/reference/cli.md`, `config.md`, `runtime-config.md`, `endpoints.md`) are generated from those sources and from `api/`. The dev endpoint is listed as dev-only, not stable.

## Alternatives

- **Invent a JSON Schema for every body.** Rejected. The handler's return type is not declared, and a guessed schema would be a false contract for every client that trusts the file.
- **Require a schema library in Phase 1.** Rejected. Standard Schema cannot be turned into JSON Schema portably. Doing Zod, Valibot, and ArkType now would make the first public API the conversion layer. That is [Future possibilities](#future-possibilities).
- **Serve the document from `nowaki start` by default, or behind `openapi.serve`.** Rejected. Publishing the map is the app's choice. The command writes a file the app can publish itself.
- **One path per locale.** Rejected. The handler strips the locale prefix before routing, so the operation is the same URL shape with `/<locale>` in front. Duplicating it would drift from the route table.
- **Do nothing.** Apps keep reading handlers by hand. The route tree is already enumerated for typegen and prerender, so the structural document is cheap once the "do not invent schemas" rule is fixed.

## Future possibilities

A later change, itself a public export and so its own discussion on top of this RFC, would let an API route declare the body:

```ts
export const schema = { POST: { request: zodSchema, response: zodSchema } };
```

Conversion stays behind an adapter: if the schema object can produce JSON Schema (Zod v4's `z.toJSONSchema()`, Valibot's `@valibot/to-json-schema`, ArkType), use it. Otherwise the operation stays undeclared, as in this RFC. Validating the request with that same declaration, reusing the server-function checker, would make the document and the runtime the same contract.

Not part of this RFC: an OpenAPI viewer in the dev toolbar, and a command that emits a typed client from the file.

Session-cookie `securitySchemes` are out of scope too. This RFC does not infer authentication. A later RFC could add them if a route's use of `ctx.session` is visible without executing the module.

## Unresolved questions

None. Colliding `operationId`s follow sorted file path order, as described above. File routes and session `securitySchemes` are out of scope.
