//! OpenAPI 3.1 document for API routes (`routes/api/**`).
//!
//! The document lists paths, methods and path parameters. API routes do not declare a request
//! or response schema, so none is invented: bodies stay undescribed. Authentication is not
//! inferred either. A value export whose name is an HTTP method is listed; the module is not
//! executed, so the export is not checked to be a function.
//!
//! Which files count is [`crate::routes::is_api_module_rel`] (pages, file routes, conventions,
//! slots and intercepting files are out). Method names match the runtime: uppercase only
//! (`api-route.mjs`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{bail, Result};
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    BindingPattern, Declaration, ExportDefaultDeclarationKind, Expression, ModuleExportName,
    Statement,
};
use serde_json::{json, Map, Value};

/// Methods an API route can export, in the order the runtime checks them.
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

const INFO: &str = "\
Generated from routes/api. Request and response schemas are not declared, so none are invented here. \
Authentication is not inferred. POST, PUT, PATCH and DELETE reject cross-site requests unless the route exports `csrf = false`.";

const INFO_I18N: &str = " \
A locale prefix is removed before routing, so the same operation is reached with `/<locale>` in front of the path.";

const SCHEMAS: &str = "Request and response schemas are not declared.";
const VIA_DEFAULT: &str = "Served by the default export. ";
const CSRF_ON: &str = " Cross-site requests are rejected unless this route exports `csrf = false`.";
const CSRF_OFF: &str =
    " This route exports `csrf = false`, so the cross-site write check does not run.";
const CSRF_UNKNOWN: &str = " \
This route exports `csrf`, but not as a boolean literal, so whether the cross-site check runs is unknown.";
const RESPONSE: &str = "Not declared. The handler chooses the status and the body.";
const PARAM_SEGMENT: &str = "One URL segment.";
const PARAM_CATCHALL: &str = "\
One or more URL segments, joined by `/`. The handler receives a string array. An OpenAPI path \
template does not match slashes, so this parameter stands in for the rest of the path.";

/// What `nowaki openapi` / the dev endpoint put in `info` and on the paths.
pub struct OpenApiOptions<'a> {
    pub title: &'a str,
    pub version: &'a str,
    /// `""` or a `basePath` such as `"/app"`.
    pub base_path: &'a str,
    /// `"never"`, `"always"` or `"ignore"`.
    pub trailing_slash: &'a str,
    /// `site`, when set. Otherwise the server URL is `"/"`.
    pub server: Option<&'a str>,
    /// When set, the description notes that a locale prefix is stripped before routing.
    pub i18n: bool,
}

/// The document and how big it is (for the CLI summary).
#[derive(Debug)]
pub struct Generated {
    /// Pretty-printed OpenAPI 3.1 JSON, with a trailing newline.
    pub json: String,
    pub paths: usize,
    pub operations: usize,
}

/// `export const csrf`. Anything other than a boolean literal is [`Csrf::Unknown`]: the value
/// is not readable without running the module.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Csrf {
    /// No `csrf` export: the framework default (cross-site writes rejected).
    Default,
    /// `export const csrf = true` (same check as the default).
    On,
    /// `export const csrf = false`.
    Off,
    /// Exported, but not a boolean literal (`export const csrf = flag`, `export { csrf }`).
    Unknown,
}

struct Exports {
    methods: BTreeSet<String>,
    has_default: bool,
    csrf: Csrf,
}

struct Route {
    /// `routes/`-relative, for errors (`api/posts/[id].ts`).
    file: String,
    /// Nowaki pattern (`/api/posts/[id]`), groups already removed.
    pattern: String,
    exports: Exports,
}

struct Param {
    name: String,
    catch_all: bool,
}

/// Reads `routes/` through `read` (the CLI passes `NowakiCore::read_source`) and builds the
/// document. `read` is called only for API route modules.
pub fn generate(
    routes_dir: &Path,
    mut read: impl FnMut(&Path) -> Result<String>,
    options: &OpenApiOptions<'_>,
) -> Result<Generated> {
    let routes = collect(routes_dir, &mut read)?;
    let mut paths: BTreeMap<String, Value> = BTreeMap::new();
    let mut seen_ids: HashMap<String, usize> = HashMap::new();
    let mut operations = 0usize;
    let mut files_for_path: HashMap<String, String> = HashMap::new();

    for route in routes {
        let (template, params) = template_of(&route)?;
        let browser = browser_path(options.base_path, &template, options.trailing_slash);
        if let Some(prev) = files_for_path.insert(browser.clone(), route.file.clone()) {
            bail!(
                "routes/{prev} and routes/{} both serve {browser}",
                route.file
            );
        }
        let mut item = Map::new();
        if !params.is_empty() {
            item.insert("parameters".to_string(), parameters(&params));
        }
        for method in METHODS {
            let named = route.exports.methods.contains(method);
            if !named && !route.exports.has_default {
                continue;
            }
            let from_default = !named;
            let id = unique_id(&mut seen_ids, &operation_id(method, &browser));
            item.insert(
                method.to_ascii_lowercase(),
                operation(&id, method, from_default, route.exports.csrf),
            );
            operations += 1;
        }
        if item.keys().any(|k| k != "parameters") {
            paths.insert(browser, Value::Object(item));
        }
    }

    let mut description = INFO.to_string();
    if options.i18n {
        description.push_str(INFO_I18N);
    }
    let server = options.server.filter(|s| !s.is_empty()).unwrap_or("/");
    let doc = json!({
        "openapi": "3.1.0",
        "info": {
            "title": options.title,
            "version": options.version,
            "description": description,
        },
        "servers": [{ "url": server }],
        "paths": paths,
    });
    let path_count = doc["paths"].as_object().map(|m| m.len()).unwrap_or(0);
    let json = serde_json::to_string_pretty(&doc)? + "\n";
    Ok(Generated {
        json,
        paths: path_count,
        operations,
    })
}

fn collect(
    routes_dir: &Path,
    read: &mut impl FnMut(&Path) -> Result<String>,
) -> Result<Vec<Route>> {
    let mut files = crate::routes::walk_routes_dir(routes_dir)?;
    files.sort();
    let mut out = Vec::new();
    for abs in files {
        let Some(rel) = rel_posix(&abs, routes_dir) else {
            continue;
        };
        if !crate::routes::is_api_module_rel(&rel) {
            continue;
        }
        let Some(stem) = crate::routes::stem_from_rel(&rel) else {
            continue;
        };
        let source = read(&abs)?;
        let file = format!("routes/{rel}");
        let exports = parse_exports(&abs, &file, &source)?;
        if exports.methods.is_empty() && !exports.has_default {
            continue;
        }
        out.push(Route {
            file,
            pattern: crate::routes::url_pattern_from_stem(&stem),
            exports,
        });
    }
    Ok(out)
}

fn rel_posix(path: &Path, routes_dir: &Path) -> Option<String> {
    path.strip_prefix(routes_dir)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
}

fn parse_exports(path: &Path, file: &str, source: &str) -> Result<Exports> {
    let allocator = Allocator::default();
    let program = crate::transform::parse_program(
        &allocator,
        path,
        source,
        crate::transform::source_type_for_path(path),
    )?;
    let mut methods = BTreeSet::new();
    let mut has_default = false;
    let mut csrf = Csrf::Default;
    for stmt in &program.body {
        match stmt {
            Statement::ExportDeclaration(d) if !d.export_kind().is_type() => {
                walk_decl(&d.declaration, file, &mut methods, &mut csrf)?;
            }
            Statement::ExportNamedDeclaration(d) if !d.export_kind.is_type() => {
                for sp in &d.specifiers {
                    if sp.export_kind.is_type() {
                        continue;
                    }
                    note_export(&export_name(&sp.exported), file, &mut methods, &mut csrf)?;
                }
            }
            Statement::ExportFromDeclaration(d) if !d.export_kind.is_type() => {
                for sp in &d.specifiers {
                    if sp.export_kind.is_type() {
                        continue;
                    }
                    // The local value lives in another module, so `csrf` is not a literal here.
                    note_export(&export_name(&sp.exported), file, &mut methods, &mut csrf)?;
                }
            }
            Statement::ExportDefaultDeclaration(d) if is_value_default(&d.declaration) => {
                has_default = true;
            }
            // `export * as ns` does not add method names. A bare `export *` does, and those
            // names are not in this file, so listing the route would drop methods silently.
            Statement::ExportAllDeclaration(d)
                if !d.export_kind.is_type() && d.exported.is_none() =>
            {
                bail!(
                    "{file}: `export *` re-exports can't be listed. Export each method from this file (`export {{ GET, POST }} from \"./handlers\"`)."
                );
            }
            _ => {}
        }
    }
    Ok(Exports {
        methods,
        has_default,
        csrf,
    })
}

fn walk_decl(
    decl: &Declaration,
    file: &str,
    methods: &mut BTreeSet<String>,
    csrf: &mut Csrf,
) -> Result<()> {
    match decl {
        Declaration::FunctionDeclaration(f) => {
            if let Some(id) = &f.id {
                note(&id.name, file, methods)?;
            }
        }
        Declaration::ClassDeclaration(c) => {
            if let Some(id) = &c.id {
                note(&id.name, file, methods)?;
            }
        }
        Declaration::VariableDeclaration(v) => {
            for d in &v.declarations {
                if let BindingPattern::BindingIdentifier(id) = &d.id {
                    if id.name == "csrf" {
                        let next = match d.init.as_ref().and_then(bool_literal) {
                            Some(false) => Csrf::Off,
                            Some(true) => Csrf::On,
                            None => Csrf::Unknown,
                        };
                        observe_csrf(csrf, next);
                    }
                    note(&id.name, file, methods)?;
                } else {
                    for b in d.id.get_binding_identifiers() {
                        if b.name == "csrf" {
                            observe_csrf(csrf, Csrf::Unknown);
                        }
                        note(&b.name, file, methods)?;
                    }
                }
            }
        }
        _ => {
            for name in crate::chunk::decl_bound_names(decl) {
                if name == "csrf" {
                    observe_csrf(csrf, Csrf::Unknown);
                }
                note(&name, file, methods)?;
            }
        }
    }
    Ok(())
}

/// A re-exported name. `csrf` from another module is not a literal we can read.
fn note_export(
    name: &str,
    file: &str,
    methods: &mut BTreeSet<String>,
    csrf: &mut Csrf,
) -> Result<()> {
    if name == "csrf" {
        observe_csrf(csrf, Csrf::Unknown);
    }
    note(name, file, methods)
}

fn note(name: &str, file: &str, methods: &mut BTreeSet<String>) -> Result<()> {
    if let Some(upper) = METHODS
        .iter()
        .copied()
        .find(|m| name.eq_ignore_ascii_case(m))
    {
        if name != upper {
            // The runtime only rejects the all-lowercase alias. `Get` is not a handler and
            // does not fail the request, so it is left out rather than reported.
            if name == upper.to_ascii_lowercase() {
                bail!(
                    "{file}: API route exports `{name}`: method exports are uppercase (`{upper}`). The lowercase alias was removed in 0.20.0."
                );
            }
            return Ok(());
        }
        methods.insert(upper.to_string());
    }
    Ok(())
}

fn observe_csrf(slot: &mut Csrf, next: Csrf) {
    if *slot == Csrf::Unknown || next == Csrf::Unknown {
        *slot = Csrf::Unknown;
    } else {
        *slot = next;
    }
}

fn is_value_default(kind: &ExportDefaultDeclarationKind) -> bool {
    // Expression defaults (`export default handler`) are values. `export default interface`
    // is a type and does not answer a request.
    !matches!(
        kind,
        ExportDefaultDeclarationKind::TSInterfaceDeclaration(_)
    )
}

fn bool_literal(expr: &Expression) -> Option<bool> {
    match unwrap_ts(expr) {
        Expression::BooleanLiteral(b) => Some(b.value),
        _ => None,
    }
}

fn unwrap_ts<'a, 'b>(mut e: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        e = match e {
            Expression::TSAsExpression(x) => &x.expression,
            Expression::TSSatisfiesExpression(x) => &x.expression,
            Expression::TSTypeAssertion(x) => &x.expression,
            Expression::ParenthesizedExpression(x) => &x.expression,
            _ => return e,
        };
    }
}

fn export_name(n: &ModuleExportName) -> String {
    match n {
        ModuleExportName::IdentifierName(i) => i.name.to_string(),
        ModuleExportName::IdentifierReference(i) => i.name.to_string(),
        ModuleExportName::StringLiteral(s) => s.value.display().to_string(),
    }
}

/// Nowaki pattern → OpenAPI template (`/api/posts/[id]` → `/api/posts/{id}`).
fn template_of(route: &Route) -> Result<(String, Vec<Param>)> {
    let mut params = Vec::new();
    let mut parts = Vec::new();
    let segs: Vec<&str> = route.pattern.split('/').filter(|s| !s.is_empty()).collect();
    for (i, seg) in segs.iter().copied().enumerate() {
        if seg.starts_with("[[") {
            bail!(
                "{}: `{seg}` is not a Nowaki path parameter (there is no optional catch-all). Use `[...name]`.",
                route.file
            );
        }
        let last = i + 1 == segs.len();
        if let Some(name) = seg.strip_prefix("[...").and_then(|s| s.strip_suffix(']')) {
            check_param(route, name, &params)?;
            // Only the last `[...name]` collects the rest; a middle one matches one segment.
            params.push(Param {
                name: name.to_string(),
                catch_all: last,
            });
            parts.push(format!("{{{name}}}"));
        } else if let Some(name) = seg.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            check_param(route, name, &params)?;
            params.push(Param {
                name: name.to_string(),
                catch_all: false,
            });
            parts.push(format!("{{{name}}}"));
        } else {
            if seg.contains('{') || seg.contains('}') {
                bail!(
                    "{}: segment `{seg}` contains `{{` or `}}`, which OpenAPI uses for parameters",
                    route.file
                );
            }
            parts.push(seg.to_string());
        }
    }
    let template = if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    };
    Ok((template, params))
}

fn check_param(route: &Route, name: &str, params: &[Param]) -> Result<()> {
    if name.is_empty() || name.contains(['{', '}', '/']) {
        bail!(
            "{}: parameter `{name}` can't be written in an OpenAPI path",
            route.file
        );
    }
    if params.iter().any(|p| p.name == name) {
        bail!(
            "{}: path parameter `{name}` is repeated. OpenAPI parameter names are unique per path.",
            route.file
        );
    }
    Ok(())
}

/// Same shape as `Front::browser_path` / `browserPathFor`: basePath in front, a trailing slash
/// only under `"always"`, and not after a segment that contains `.`.
fn browser_path(base: &str, route: &str, trailing: &str) -> String {
    let mut out = if route == "/" && !base.is_empty() {
        base.to_string()
    } else {
        format!("{base}{route}")
    };
    if trailing == "always" && !out.ends_with('/') {
        let last = route.rsplit('/').next().unwrap_or("");
        if route == "/" || !last.contains('.') {
            out.push('/');
        }
    }
    out
}

fn parameters(params: &[Param]) -> Value {
    Value::Array(
        params
            .iter()
            .map(|p| {
                json!({
                    "name": p.name,
                    "in": "path",
                    "required": true,
                    "description": if p.catch_all { PARAM_CATCHALL } else { PARAM_SEGMENT },
                    "schema": { "type": "string" },
                })
            })
            .collect(),
    )
}

fn operation(id: &str, method: &str, from_default: bool, csrf: Csrf) -> Value {
    let mut description = String::new();
    if from_default {
        description.push_str(VIA_DEFAULT);
    }
    description.push_str(SCHEMAS);
    if matches!(method, "POST" | "PUT" | "PATCH" | "DELETE") {
        description.push_str(match csrf {
            Csrf::Off => CSRF_OFF,
            Csrf::Unknown => CSRF_UNKNOWN,
            Csrf::Default | Csrf::On => CSRF_ON,
        });
    }
    json!({
        "operationId": id,
        "description": description,
        "responses": {
            "default": { "description": RESPONSE }
        }
    })
}

fn operation_id(method: &str, browser_path: &str) -> String {
    let mut id = method.to_ascii_lowercase();
    id.push('_');
    let path = browser_path.trim_matches('/');
    if path.is_empty() {
        id.push_str("root");
        return id;
    }
    let mut prev_us = false;
    for c in path.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us {
            id.push('_');
            prev_us = true;
        }
    }
    if id.ends_with('_') {
        id.pop();
    }
    id
}

fn unique_id(seen: &mut HashMap<String, usize>, base: &str) -> String {
    let n = seen.entry(base.to_string()).or_insert(0);
    *n += 1;
    if *n == 1 {
        base.to_string()
    } else {
        format!("{base}_{}", *n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(files: &[(&str, &str)]) -> Tmp {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nowaki-openapi-{n}-{nanos}"));
        let routes = dir.join("routes");
        for (rel, src) in files {
            let path = routes.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, src).unwrap();
        }
        Tmp(dir)
    }

    fn gen(dir: &Path, options: &OpenApiOptions<'_>) -> Result<Generated> {
        let routes = dir.join("routes");
        generate(
            &routes,
            |p| fs::read_to_string(p).map_err(anyhow::Error::from),
            options,
        )
    }

    fn options<'a>() -> OpenApiOptions<'a> {
        OpenApiOptions {
            title: "Shop",
            version: "1.2.0",
            base_path: "/app",
            trailing_slash: "always",
            server: Some("https://shop.example"),
            i18n: true,
        }
    }

    #[test]
    fn document_lists_api_routes_only() {
        let tmp = fixture(&[
            (
                "index.tsx",
                "export default function Page() { return null; }\n",
            ),
            (
                "blog/[slug].tsx",
                "export default function Post() { return null; }\n",
            ),
            (
                "feed.xml.ts",
                "export function GET() { return \"<rss/>\"; }\n",
            ),
            (
                "api/feed.xml.ts",
                "export function GET() { return \"<rss/>\"; }\n",
            ),
            ("api/_middleware.ts", "export default function mw() {}\n"),
            (
                "api/posts/[id].ts",
                "export function GET() {}\nexport async function POST() {}\n",
            ),
            ("api/files/[...path].ts", "export function GET() {}\n"),
            (
                "api/hook.ts",
                "export const csrf = false as const;\nexport function POST() {}\n",
            ),
            ("api/all.ts", "export default function handle() {}\n"),
            (
                "(shop)/api/health.ts",
                "export const GET = () => ({ ok: true });\n",
            ),
            (
                "api/reexport.ts",
                "export { POST as PUT } from \"./hook.ts\";\n",
            ),
            ("api/v1.2/index.ts", "export function GET() {}\n"),
            (
                "api/typed.ts",
                "export type GET = (ctx: unknown) => unknown;\nexport function POST() {}\n",
            ),
            (
                "api/mixed.ts",
                "export function GET() {}\nexport default function rest() {}\n",
            ),
        ]);
        let got = gen(&tmp.0, &options()).unwrap();
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openapi-document.json");
        if std::env::var_os("NOWAKI_UPDATE_SNAPSHOTS").is_some() {
            fs::write(&path, &got.json).unwrap();
        }
        let expected = fs::read_to_string(&path).unwrap_or_default();
        // The snapshot is the document. Compare parsed values so a trailing-newline
        // difference is the only string check, and key order stays in the file.
        assert_eq!(
            got.json, expected,
            "openapi document drifted; review tests/fixtures/openapi-document.json"
        );
        let v: Value = serde_json::from_str(&got.json).unwrap();
        assert_eq!(v["openapi"], "3.1.0");
        assert_eq!(v["info"]["title"], "Shop");
        assert!(v["paths"].get("/app/api/posts/{id}/").is_some());
        assert!(v["paths"].get("/api/posts/{id}/").is_none());
        assert!(v["paths"].get("/app/feed.xml").is_none());
        assert!(v["paths"].get("/app/api/feed.xml").is_none());
        assert!(v["paths"].get("/app/blog/{slug}/").is_none());
        // v1.2 contains a dot, so trailingSlash "always" does not add a slash.
        assert!(v["paths"].get("/app/api/v1.2").is_some());
        assert!(v["paths"].get("/app/api/v1.2/").is_none());
        let hook = &v["paths"]["/app/api/hook/"]["post"]["description"];
        assert!(hook.as_str().unwrap().contains("csrf = false"));
        let mixed_get = &v["paths"]["/app/api/mixed/"]["get"]["description"];
        assert!(!mixed_get
            .as_str()
            .unwrap()
            .starts_with("Served by the default export"));
        let mixed_post = &v["paths"]["/app/api/mixed/"]["post"]["description"];
        assert!(mixed_post
            .as_str()
            .unwrap()
            .starts_with("Served by the default export"));
        let files = &v["paths"]["/app/api/files/{path}/"]["parameters"][0];
        assert_eq!(files["name"], "path");
        assert!(files["description"]
            .as_str()
            .unwrap()
            .contains("string array"));
        assert_eq!(got.operations, operations_in(&v));
    }

    fn operations_in(v: &Value) -> usize {
        v["paths"]
            .as_object()
            .unwrap()
            .values()
            .map(|item| {
                item.as_object()
                    .unwrap()
                    .keys()
                    .filter(|k| *k != "parameters")
                    .count()
            })
            .sum()
    }

    #[test]
    fn no_schema_and_no_security_scheme() {
        let tmp = fixture(&[("api/echo.ts", "export function POST() {}\n")]);
        let doc = gen(
            &tmp.0,
            &OpenApiOptions {
                title: "T",
                version: "0",
                base_path: "",
                trailing_slash: "ignore",
                server: None,
                i18n: false,
            },
        )
        .unwrap();
        let v: Value = serde_json::from_str(&doc.json).unwrap();
        assert!(v.get("components").is_none());
        assert!(v.get("security").is_none());
        let post = &v["paths"]["/api/echo"]["post"];
        assert!(post.get("requestBody").is_none());
        assert!(post["responses"]["default"].get("content").is_none());
        assert_eq!(v["servers"][0]["url"], "/");
        assert!(!v["info"]["description"]
            .as_str()
            .unwrap()
            .contains("locale"));
    }

    #[test]
    fn lowercase_method_is_an_error() {
        let tmp = fixture(&[(
            "api/x.ts",
            "export function get() {}\nexport function POST() {}\n",
        )]);
        let err = gen(&tmp.0, &options()).unwrap_err().to_string();
        assert!(err.contains("exports `get`"), "{err}");
        assert!(err.contains("`GET`"), "{err}");
    }

    #[test]
    fn export_star_is_an_error() {
        let tmp = fixture(&[("api/x.ts", "export * from \"./handlers.ts\";\n")]);
        let err = gen(&tmp.0, &options()).unwrap_err().to_string();
        assert!(err.contains("export *"), "{err}");
    }

    #[test]
    fn repeated_parameter_is_an_error() {
        let tmp = fixture(&[("api/[id]/[id].ts", "export function GET() {}\n")]);
        let err = gen(&tmp.0, &options()).unwrap_err().to_string();
        assert!(err.contains("`id` is repeated"), "{err}");
    }

    #[test]
    fn colliding_operation_ids_are_suffixed() {
        let tmp = fixture(&[
            ("api/posts/[id].ts", "export function GET() {}\n"),
            ("api/posts/{id}.ts", "export function GET() {}\n"),
        ]);
        // `{` in a literal segment is rejected before ids are assigned.
        let err = gen(&tmp.0, &options()).unwrap_err().to_string();
        assert!(err.contains("OpenAPI"), "{err}");

        let tmp = fixture(&[
            ("api/posts/[id].ts", "export function GET() {}\n"),
            ("api/posts_id.ts", "export function GET() {}\n"),
        ]);
        let doc = gen(
            &tmp.0,
            &OpenApiOptions {
                title: "T",
                version: "1",
                base_path: "",
                trailing_slash: "ignore",
                server: None,
                i18n: false,
            },
        )
        .unwrap();
        let v: Value = serde_json::from_str(&doc.json).unwrap();
        let a = v["paths"]["/api/posts/{id}"]["get"]["operationId"]
            .as_str()
            .unwrap();
        let b = v["paths"]["/api/posts_id"]["get"]["operationId"]
            .as_str()
            .unwrap();
        assert_ne!(a, b, "{a}");
        assert!(
            a.starts_with("get_api_posts") && b.starts_with("get_api_posts"),
            "{a} {b}"
        );
    }

    #[test]
    fn csrf_expression_stays_unknown() {
        let tmp = fixture(&[(
            "api/x.ts",
            "const flag = false;\nexport const csrf = flag;\nexport function POST() {}\n",
        )]);
        let doc = gen(
            &tmp.0,
            &OpenApiOptions {
                title: "T",
                version: "1",
                base_path: "",
                trailing_slash: "never",
                server: None,
                i18n: false,
            },
        )
        .unwrap();
        let v: Value = serde_json::from_str(&doc.json).unwrap();
        let desc = v["paths"]["/api/x"]["post"]["description"]
            .as_str()
            .unwrap();
        assert!(desc.contains("unknown"), "{desc}");
    }

    #[test]
    fn empty_routes_are_an_empty_document() {
        let tmp = fixture(&[(
            "index.tsx",
            "export default function Page() { return null; }\n",
        )]);
        let doc = gen(
            &tmp.0,
            &OpenApiOptions {
                title: "T",
                version: "1",
                base_path: "",
                trailing_slash: "ignore",
                server: None,
                i18n: false,
            },
        )
        .unwrap();
        assert_eq!(doc.paths, 0);
        assert_eq!(doc.operations, 0);
        assert!(doc.json.ends_with('\n'));
    }
}
