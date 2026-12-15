// Types for nowaki.config.mjs (`@nowaki-dev/runtime/config`). `nowaki dev` / `nowaki build`
// validate the config when they read it: an unknown key or an invalid value fails with a message
// naming it.

/**
 * nowaki.config.mjs (or `.js`): the default export. Any other top-level key is an error (with a
 * "did you mean" hint), so a typo such as `basepath` fails instead of doing nothing.
 * @example
 * import { defineConfig } from "@nowaki-dev/runtime/config";
 * export default defineConfig({ site: "https://example.com", basePath: "/app" });
 */
export interface NowakiConfig {
  /**
   * The site's absolute URL (`https://example.com`), for canonical and Open Graph links,
   * sitemap.xml and robots.txt. `NOWAKI_SITE` wins over it at runtime.
   */
  site?: string;
  /** Self-hosted fonts, downloaded or copied at build time (see {@link FontConfig}). */
  fonts?: FontConfig[];
  /** Serves the app under a path prefix (`"/app"`). `<Link>`, `href()` and `ctx.redirect` add it. */
  basePath?: string;
  /**
   * `"never"` / `"always"` redirect to the form without / with a trailing slash; `"ignore"` (the
   * default) serves both.
   */
  trailingSlash?: "never" | "always" | "ignore";
  /**
   * Redirects, checked before routing. A function (possibly async) is called once, when
   * `nowaki dev` / `nowaki build` reads the config.
   */
  redirects?: RuleList<RedirectRule>;
  /** Internal rewrites: the request is routed by `destination`, the browser keeps its URL. */
  rewrites?: RuleList<RewriteRule>;
  /** Response headers by path. They replace the default security headers of the same name. */
  headers?: RuleList<HeaderRule>;
  /** Locales: the default one at `/`, the others under `/<locale>/`. */
  i18n?: I18nConfig;
  /** `<Image>` options. */
  images?: ImagesConfig;
  /** Browser cross-origin reads (CORS) on app and API routes. */
  cors?: CorsConfig;
  /**
   * Build-time plugins (`@nowaki-dev/markdoc`, or your own {@link NowakiPlugin}). A falsy entry is
   * skipped, so `cond && plugin()` works.
   */
  plugins?: (NowakiPlugin | false | null | undefined)[];
  /**
   * OpenAPI 3.1 document for `routes/api`. Off unless set.
   *
   * `nowaki openapi` writes the file. `nowaki dev` serves it at `GET /__nowaki/openapi.json`
   * (rebuilt from the current route files). Production servers do not serve it: publishing the
   * API's shape is a choice you make with the generated file.
   *
   * The document lists paths, methods and path parameters. API routes do not declare request or
   * response schemas, so none are invented. Authentication is not inferred. `POST`, `PUT`,
   * `PATCH` and `DELETE` note the default cross-site check, and a literal `export const csrf = false`.
   */
  openapi?: OpenApiConfig;
}

/**
 * `openapi` in nowaki.config. `title` and `version` are `info.title` and `info.version`.
 */
export interface OpenApiConfig {
  /** `info.title`. A non-empty string; surrounding whitespace is removed. */
  title: string;
  /** `info.version`. A non-empty string, not necessarily a SemVer; surrounding whitespace is removed. */
  version: string;
}

/** An array of rules, or a function (possibly async) returning one, called once at build time. */
export type RuleList<R> = R[] | (() => R[] | Promise<R[]>);

/**
 * A `redirects` entry. `source` is a path pattern (`/blog/[slug]`, `/docs/[...rest]`); a `[param]`
 * captured there can be used in `destination`. With `i18n`, a rule matches the path without its
 * locale prefix unless `locale: false`. The same holds for rewrites and header rules.
 */
export interface RedirectRule {
  /** The path pattern to match. */
  source: string;
  /** A path, or an absolute http(s) URL. */
  destination: string;
  /** `true`: 308, else 307 (unless `statusCode`). */
  permanent?: boolean;
  /** The redirect status; wins over `permanent`. */
  statusCode?: 301 | 302 | 303 | 307 | 308;
  /** `false`: match `source` against the path with its locale prefix. */
  locale?: boolean;
}

/** A `rewrites` entry: a request matching `source` is routed as `destination`. */
export interface RewriteRule {
  /** The path pattern to match. */
  source: string;
  /** A path in this app (rewrites are internal; use a redirect for another site). */
  destination: string;
  /** `false`: match `source` against the path with its locale prefix. */
  locale?: boolean;
}

/** A `headers` entry: response headers for the paths matching `source`. */
export interface HeaderRule {
  /** The path pattern to match. */
  source: string;
  /** Header names to values, or `{ key, value }` pairs. */
  headers: Record<string, string | number> | { key: string; value: string }[];
  /** `false`: match `source` against the path with its locale prefix. */
  locale?: boolean;
}

/** The `i18n` key: the app's locales and how URLs carry them. */
export interface I18nConfig {
  /** Locale tags (`"en"`, `"pt-BR"`). */
  locales: string[];
  /** One of `locales`, served without a prefix unless `prefixDefaultLocale`. */
  defaultLocale: string;
  /** Serves the default locale under its prefix too (`/en/...`). Default false. */
  prefixDefaultLocale?: boolean;
  /**
   * Sends `/` to the visitor's locale (the `nowaki_locale` cookie, then `Accept-Language`).
   * Default false.
   */
  detect?: boolean;
}

/** The `images` key: options for `<Image>`. */
export interface ImagesConfig {
  /** The remote hosts `<Image src="https://...">` may fetch from at build time. */
  remotePatterns?: {
    protocol?: "https" | "http";
    /** A host name; `*.` matches one label, `**.` any number, only as a prefix. */
    hostname: string;
    port?: string | number;
    /** A path glob starting with `/` (`/photos/**`). */
    pathname?: string;
  }[];
}

/** The `cors` key: options for browser cross-origin reads. */
export interface CorsConfig {
  /** Allowed origin URLs (`"https://example.com"`), or `["*"]` (wildcard, no credentials). */
  origins: string[];
  /** Allowed HTTP methods. Default is standard methods plus OPTIONS. */
  methods?: string[];
  /** Allowed request headers. */
  headers?: string[];
  /** Whether to allow credentials (`Access-Control-Allow-Credentials: true`). Cannot be combined with `*`. */
  credentials?: boolean;
  /** Preflight cache duration in seconds (`Access-Control-Max-Age`). Default is 86400 (24h). */
  maxAge?: number;
}

/**
 * A `fonts` entry: a Google font ({@link GoogleFont}) or a local file ({@link LocalFont}). Keys of
 * the other kind are an error (`weights` on a local font, `weight` on a Google one).
 */
export type FontConfig = GoogleFont | LocalFont;

interface FontCommon {
  /** The CSS family name. */
  family: string;
  /** The local fallback whose metrics are adjusted to match. Default `"sans-serif"`. */
  fallback?: "sans-serif" | "serif" | "monospace";
  /** The custom property holding the font stack. Default `--font-<family>`. */
  variable?: string;
  /** `font-display`. Default `"swap"`. */
  display?: "auto" | "block" | "swap" | "fallback" | "optional";
  /** Preloads the latin, upright faces. Default true. */
  preload?: boolean;
}

/** Downloaded from Google Fonts at build time and served from the app (pages never call Google). */
export interface GoogleFont extends FontCommon {
  /** Marks a Google font. */
  provider: "google";
  /** The weights to download. Default `[400]`. */
  weights?: (number | string)[];
  /** Default `["normal"]`. */
  styles?: ("normal" | "italic")[];
  /** Default `["latin"]`. Unnamed slices (CJK families) are always kept. */
  subsets?: string[];
  /** Not allowed on a Google font (a local font's key). */
  src?: never;
  /** Not allowed on a Google font: use `weights`. */
  weight?: never;
  /** Not allowed on a Google font: use `styles`. */
  style?: never;
}

/** A font file in the app, copied into the build. Paths are relative to the app root. */
export type LocalFont = FontCommon & {
  provider?: never;
  weights?: never;
  styles?: never;
  subsets?: never;
} & (
    | {
        /** One file (`"./fonts/brand.ttf"`). */
        src: string;
        /** A weight, or a range for a variable font (`"100 900"`). Default 400. */
        weight?: number | string;
        /** Default `"normal"`. */
        style?: "normal" | "italic";
      }
    | {
        /** One entry per face. */
        src: { path: string; weight?: number | string; style?: "normal" | "italic" }[];
        weight?: never;
        style?: never;
      }
  );

/** A hook's result: the new code (a string or `{ code }`), or null / undefined for "not mine". */
export type PluginCode = string | { code: string } | null | undefined;

/**
 * A build-time plugin in `plugins`. The hooks follow Rollup's names and arguments, run in the
 * plugin host (a Node process `nowaki dev` / `nowaki build` start), and may be async.
 */
export interface NowakiPlugin {
  /** Shown in errors. */
  name: string;
  /**
   * Rewrites a module's source (`id` is its absolute path). Plugins run in order, each on the
   * previous output.
   */
  transform?(code: string, id: string): PluginCode | Promise<PluginCode>;
  /**
   * Resolves an import specifier to an id (a virtual module, say). The first plugin to return one
   * wins.
   */
  resolveId?(
    source: string,
    importer: string,
  ): string | { id: string } | null | undefined | Promise<string | { id: string } | null | undefined>;
  /** The source of an id (from `resolveId`). The first plugin to return one wins. */
  load?(id: string): PluginCode | Promise<PluginCode>;
}

/** Returns `config` unchanged; it only types it as {@link NowakiConfig}. */
export function defineConfig(config: NowakiConfig): NowakiConfig;
