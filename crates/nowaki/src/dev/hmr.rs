//! The file watcher and HMR: which edits restart the sidecar, hot-swap an island, swap CSS,
//! re-render the page or reload, and the `/__nowaki/hmr` WebSocket that tells the browser.

use super::*;

/// How long a batch of file events has to be quiet before it is applied. An editor's save
/// (write, rename, metadata) lands within a few ms; the HMR budget is 100 ms edit to DOM.
const HMR_QUIET: Duration = Duration::from_millis(30);

pub(super) fn start_watcher(
    root: &Path,
    state: Arc<DevState>,
) -> Result<notify::RecommendedWatcher> {
    let root_owned = root.to_path_buf();
    // notify's callback only filters and forwards; a worker thread batches the changes and
    // applies them once they have been quiet for HMR_QUIET. One save (several events) is one
    // update, a second quick save is never dropped, and nothing blocks notify's thread.
    let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let filter_state = state.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let event = match res {
            Ok(event) => event,
            Err(e) => {
                filter_state
                    .errors
                    .record("hmr", &e.to_string(), None, None, None);
                return;
            }
        };
        let relevant = watched_changes(&filter_state.core.root, &event);
        if !relevant.is_empty() {
            let _ = tx.send(relevant);
        }
    })?;
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut batch: std::collections::BTreeSet<PathBuf> = first.into_iter().collect();
            while let Ok(more) = rx.recv_timeout(HMR_QUIET) {
                batch.extend(more);
            }
            apply_changes(&state, batch.into_iter().collect());
        }
    });
    watcher.watch(&root_owned, RecursiveMode::Recursive)?;
    Ok(watcher)
}

/// The paths of a watcher event that can change the app: created, modified or removed files
/// outside dependencies, build output and caches. A content or metadata change of a directory is
/// not one: Windows reports one for a directory whenever a file in it is written (`lib` next to
/// `lib/label.ts`), and an existing path that isn't a file reloads the page in `plan_changes`.
/// A directory created, removed or renamed still counts.
fn watched_changes(root: &Path, event: &notify::Event) -> Vec<PathBuf> {
    use notify::event::ModifyKind;
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    ) {
        return Vec::new();
    }
    let dir_touch = matches!(event.kind, EventKind::Modify(k) if !matches!(k, ModifyKind::Name(_)));
    event
        .paths
        .iter()
        .filter(|p| {
            !under(
                root,
                p,
                &["node_modules", ".git", "dist", "target", ".nowaki"],
            )
        })
        .filter(|p| !(dir_touch && p.is_dir()))
        .cloned()
        .collect()
}

/// Whether `p` (relative to `root`) is inside a directory named one of `names`. Matches by path
/// component, so Windows `\` paths match too.
fn under(root: &Path, p: &Path, names: &[&str]) -> bool {
    p.strip_prefix(root)
        .unwrap_or(p)
        .components()
        .any(|c| names.iter().any(|n| c.as_os_str() == *n))
}

/// App-root files `nowaki dev` reads only at startup: nowaki.config (plugins, routing, site),
/// env.ts (checked, public values inlined into browser modules) and the .env files the sidecar
/// loads. session.ts is not one of them: the sidecar re-imports it for each SSR version.
const STARTUP_FILES: &[&str] = &[
    "nowaki.config.mjs",
    "nowaki.config.js",
    "env.ts",
    "env.mts",
    "env.js",
    "env.mjs",
    ".env",
    ".env.local",
];

/// The changed files in `paths` that only take effect after a restart, as root-relative names.
fn needs_restart(root: &Path, paths: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = paths
        .iter()
        .filter(|p| p.parent() == Some(root))
        .filter_map(|p| p.file_name()?.to_str())
        .filter(|n| STARTUP_FILES.contains(n))
        .map(str::to_string)
        .collect();
    out.dedup();
    out
}

/// Applies one batch of changed files: warns about files that need a restart, rewrites the route
/// types and content index when needed, bumps the SSR version, and sends the HMR messages.
fn apply_changes(state: &DevState, relevant: Vec<PathBuf>) {
    let root = &state.core.root;
    let restart = needs_restart(root, &relevant);
    if !restart.is_empty() {
        let (files, it) = (
            restart.join(", "),
            if restart.len() == 1 { "it" } else { "them" },
        );
        eprintln!("[nowaki] {files} changed; restart nowaki dev to apply {it}");
    }
    if relevant.iter().any(|p| under(root, p, &["routes"])) {
        crate::typegen::write(root).ok();
    }
    let under_content = relevant.iter().any(|p| {
        p.strip_prefix(root)
            .ok()
            .and_then(|r| r.components().next())
            .is_some_and(|c| c.as_os_str() == "content")
    });
    if under_content {
        dev_content(state);
    }
    state.ssr_version.fetch_add(1, Ordering::SeqCst);
    let files: Vec<String> = relevant.iter().map(|p| rel_name(root, p)).collect();
    let plan = {
        let mut graph = state.hmr_graph.lock().unwrap_or_else(|e| e.into_inner());
        plan_changes(&state.core, &mut graph, &relevant, !restart.is_empty())
    };
    let messages = hmr_messages(&state.core, &plan);
    for (kind, msg) in messages {
        crate::ui::hmr_log(kind, &files);
        let _ = state.hmr_tx.send(msg.to_string());
    }
}

/// A root-relative name for logs and messages (`/` separators).
fn rel_name(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Import edges and CSS Module class maps, kept across change batches.
#[derive(Default)]
pub(crate) struct HmrGraph {
    /// Each app module's resolved imports, with the (mtime, length) they were read at.
    imports: std::collections::HashMap<PathBuf, (Option<std::time::SystemTime>, u64, Vec<PathBuf>)>,
    /// The class map each CSS Module had when the browser last got it (`mapping_object` text).
    pub(super) css_maps: std::collections::HashMap<PathBuf, String>,
}

impl HmrGraph {
    /// Who imports whom, for every app module (read again only when a file changed).
    fn importers(&mut self, core: &NowakiCore) -> std::collections::HashMap<PathBuf, Vec<PathBuf>> {
        let sources = nowaki_core::graph::app_sources(&core.root);
        self.imports.retain(|p, _| sources.contains(p));
        let mut by: std::collections::HashMap<PathBuf, Vec<PathBuf>> = Default::default();
        for src in sources {
            let meta = std::fs::metadata(&src).ok();
            let stamp = (
                meta.as_ref().and_then(|m| m.modified().ok()),
                meta.as_ref().map_or(0, |m| m.len()),
            );
            let fresh = self
                .imports
                .get(&src)
                .is_some_and(|(t, len, _)| (*t, *len) == stamp);
            if !fresh {
                let resolved = nowaki_core::graph::module_imports(core, &src)
                    .map(|imports| imports.into_iter().filter_map(|i| i.resolved).collect())
                    .unwrap_or_default();
                self.imports
                    .insert(src.clone(), (stamp.0, stamp.1, resolved));
            }
            for target in &self.imports[&src].2 {
                by.entry(target.clone()).or_default().push(src.clone());
            }
        }
        by
    }

    /// Records the class map the browser got for a CSS Module; returns whether it differs from
    /// the one recorded before (false the first time).
    fn css_map_changed(&mut self, abs: &Path, map: String) -> bool {
        match self.css_maps.insert(abs.to_path_buf(), map.clone()) {
            Some(old) => old != map,
            None => false,
        }
    }
}

/// What a batch of file changes does to open pages.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct HmrPlan {
    /// A full reload: a startup file (needs a restart), session.ts or what it imports, content/,
    /// a removed file, a file that is neither a module nor a stylesheet, a changed module nothing
    /// imports, or a walk past `HMR_WALK_CAP`.
    reload: bool,
    /// A route, layout or a module a route imports changed (a server-only `lib/` module too): the
    /// client refetches the page and morphs it in place.
    page: bool,
    /// Stylesheets to replace in place (the changed ones, and the ones that `@import` them).
    css: std::collections::BTreeSet<PathBuf>,
    /// Island entries to re-import.
    islands: std::collections::BTreeSet<PathBuf>,
    /// The island entries and every module between them and the change; all get new hot
    /// versions.
    modules: std::collections::BTreeSet<PathBuf>,
}

/// Most modules walked from one change before giving up and reloading.
const HMR_WALK_CAP: usize = 2000;

/// Whether `p` is an island entry (`islands/<name>.<ext>`, as the island registry reads them).
fn is_island_entry(root: &Path, p: &Path) -> bool {
    p.parent() == Some(root.join("islands").as_path())
        && matches!(
            p.extension().and_then(|e| e.to_str()),
            Some("tsx" | "jsx" | "ts" | "js" | "tsrx")
        )
}

/// Classifies a batch of changed files (see [`HmrPlan`]).
pub(crate) fn plan_changes(
    core: &NowakiCore,
    graph: &mut HmrGraph,
    changed: &[PathBuf],
    restart: bool,
) -> HmrPlan {
    let root = &core.root;
    let mut plan = HmrPlan {
        reload: restart,
        ..HmrPlan::default()
    };
    let mut walk: Vec<PathBuf> = Vec::new();
    for p in changed {
        let top = p
            .strip_prefix(root)
            .ok()
            .and_then(|r| r.components().next())
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        if !p.is_file() || top.as_deref() == Some("content") {
            plan.reload = true;
        } else if nowaki_core::css::is_css(p) {
            // A CSS Module whose class names changed: the modules importing it get the new map.
            let map_changed = nowaki_core::css::is_css_module(p)
                && core.read_css(p).is_ok_and(|css| {
                    let id = nowaki_core::css::css_scope_id(root, p);
                    let map = nowaki_core::css::scope_css(&id, &css).1;
                    graph.css_map_changed(p, nowaki_core::css::mapping_object(&map))
                });
            if map_changed {
                walk.push(p.clone());
            } else {
                plan.css.insert(p.clone());
                plan.css.extend(css_importers(core, p));
            }
        } else if is_transformable(p) {
            walk.push(p.clone());
        } else {
            plan.reload = true;
        }
    }
    if walk.is_empty() || plan.reload {
        return plan;
    }
    let importers = graph.importers(core);
    let mut seen: std::collections::HashSet<PathBuf> = Default::default();
    while let Some(p) = walk.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        if seen.len() > HMR_WALK_CAP {
            plan.reload = true;
            break;
        }
        if is_island_entry(root, &p) {
            // The boundary: the browser re-imports the island; its own importers are routes
            // (SSR), which the next request renders with the new SSR version anyway.
            plan.islands.insert(p.clone());
            plan.modules.insert(p);
            continue;
        }
        if under(root, &p, &["routes"]) {
            plan.page = true;
            continue;
        }
        match importers.get(&p) {
            Some(by) if !by.is_empty() => {
                plan.modules.insert(p);
                walk.extend(by.iter().cloned());
            }
            // Nothing imports it. The changed file itself, or a file the framework loads
            // (session.ts, content/config.ts): reload. Another importer nothing loads (a test
            // file, a module not used yet) changes no page.
            _ if changed.contains(&p) || framework_entry(root, &p) => plan.reload = true,
            _ => {}
        }
    }
    plan
}

/// Server files the framework imports itself, outside `routes/` (no app module imports them).
fn framework_entry(root: &Path, p: &Path) -> bool {
    let top_level = p.parent() == Some(root)
        && p.file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| matches!(s, "session" | "env" | "nowaki.config"));
    top_level || p.starts_with(root.join("content"))
}

/// App stylesheets that `@import` `css` (directly or through others), which inline its text.
fn css_importers(core: &NowakiCore, css: &Path) -> Vec<PathBuf> {
    let mut sheets = Vec::new();
    css_files(&core.root, &mut sheets);
    sheets
        .into_iter()
        .filter(|s| s != css)
        .filter(|s| {
            let Ok(text) = std::fs::read_to_string(s) else {
                return false;
            };
            if !text.contains("@import") {
                return false;
            }
            let resolve = |dir: &Path, spec: &str| core.resolve_spec(dir, spec);
            let (_, inlined) = nowaki_core::css::inline_imports_with_files(s, &text, &resolve);
            inlined.iter().any(|f| f == css)
        })
        .collect()
}

/// `.css` files of the app (no dependencies, build output or dot directories).
fn css_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !name.starts_with('.')
                && !matches!(name.as_ref(), "node_modules" | "dist" | "target")
            {
                css_files(&path, out);
            }
        } else if nowaki_core::css::is_css(&path) {
            out.push(path);
        }
    }
}

/// The HMR messages for a plan, with the log kind of each, in the order the client applies them:
/// stylesheets, then islands (`hot` bumps the hot versions of the modules it re-imports), then
/// the page (`page` refetches it; the islands it keeps already run the new code).
fn hmr_messages(core: &NowakiCore, plan: &HmrPlan) -> Vec<(&'static str, serde_json::Value)> {
    let root = &core.root;
    if plan.reload {
        return vec![("reload", json!({ "type": "reload" }))];
    }
    let mut out = Vec::new();
    if !plan.css.is_empty() {
        let files: Vec<_> = plan
            .css
            .iter()
            .map(|p| {
                json!({
                    "file": rel_name(root, p),
                    "id": nowaki_core::css::css_scope_id(root, p),
                    "url": nowaki_core::resolve::fs_path_to_url(root, p),
                })
            })
            .collect();
        out.push(("css", json!({ "type": "css", "files": files })));
    }
    // A change only routes reach (a server-only module) has no island to re-import.
    if !plan.modules.is_empty() && !(plan.page && plan.islands.is_empty()) {
        for m in &plan.modules {
            core.bump_dev_version(m);
        }
        let islands: Vec<_> = plan
            .islands
            .iter()
            .map(|p| {
                json!({
                    "src": nowaki_core::resolve::fs_path_to_url(root, p),
                    "url": core.dev_module_url(p),
                    "name": p.file_stem().map(|s| s.to_string_lossy().into_owned()),
                })
            })
            .collect();
        let modules: Vec<_> = plan
            .modules
            .iter()
            .map(|p| core.dev_module_url(p))
            .collect();
        out.push((
            "hot",
            json!({ "type": "hot", "islands": islands, "modules": modules }),
        ));
    }
    if plan.page {
        out.push(("page", json!({ "type": "page" })));
    }
    out
}

pub(super) async fn hmr_ws(
    ws: WebSocketUpgrade,
    headers: axum::http::HeaderMap,
    State(state): State<Arc<DevState>>,
) -> Response {
    if !ws_origin_ok(&headers, state.expose, state.port) {
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    ws.on_upgrade(move |socket| handle_hmr(socket, state))
}

async fn handle_hmr(mut socket: WebSocket, state: Arc<DevState>) {
    let mut rx = state.hmr_tx.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let Ok(msg) = msg else { break };
                if socket.send(Message::Text(msg.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                if incoming.is_none() {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_files_need_a_restart_others_do_not() {
        let root = Path::new("/app");
        let paths: Vec<PathBuf> = [
            "/app/.env",
            "/app/env.ts",
            "/app/nowaki.config.mjs",
            "/app/routes/index.tsx",
            "/app/session.ts",
            "/app/.env.example",
            "/app/lib/env.ts",
            "/app/routes/nowaki.config.mjs",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(
            needs_restart(root, &paths),
            [".env", "env.ts", "nowaki.config.mjs"]
        );
        assert!(needs_restart(root, &[PathBuf::from("/app/islands/A.tsx")]).is_empty());
        assert_eq!(
            needs_restart(root, &[PathBuf::from("/app/.env.local")]),
            [".env.local"]
        );
    }

    /// An app for `plan_changes`: islands, a util only islands use, a component a route uses
    /// too, stylesheets with an `@import`, a CSS Module, and session.ts.
    fn hmr_app() -> (tempfile::TempDir, NowakiCore) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let files = [
            ("routes/index.tsx", "import C from \"../islands/Counter.tsx\";\nimport Shared from \"../components/Shared.tsx\";\nimport { rows } from \"../lib/db.ts\";\nimport \"../styles/a.css\";\nexport default () => <main><C /><Shared />{rows}</main>;\n"),
            ("islands/Counter.tsx", "import { label } from \"../lib/label.ts\";\nimport s from \"./S.module.css\";\nexport default function Counter() { return <b class={s.x}>{label}</b>; }\n"),
            ("islands/Other.tsx", "import Shared from \"../components/Shared.tsx\";\nexport default function Other() { return <Shared />; }\n"),
            ("lib/label.ts", "export const label = \"n\";\n"),
            ("lib/db.ts", "import { conn } from \"./conn.ts\";\nexport const rows = conn;\n"),
            ("lib/conn.ts", "export const conn = 1;\n"),
            ("components/Shared.tsx", "export default function Shared() { return <i>s</i>; }\n"),
            ("styles/a.css", "@import \"./b.css\";\n.a { color: red; }\n"),
            ("styles/b.css", ".b { color: blue; }\n"),
            ("islands/S.module.css", ".x { color: red; }\n"),
            ("session.ts", "import { secret } from \"./lib/auth.ts\";\nexport default { secret };\n"),
            ("lib/auth.ts", "export const secret = \"s\";\n"),
            ("lib/label.test.ts", "import { label } from \"./label.ts\";\nlabel;\n"),
        ];
        for (file, text) in files {
            let p = root.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        (dir, NowakiCore::new(root))
    }

    #[test]
    fn hmr_plan_island_only_chains_are_hot() {
        // (lib/label.test.ts imports the util too; nothing loads it, so it changes nothing.)
        let (_dir, core) = hmr_app();
        let root = core.root.clone();
        let mut graph = HmrGraph::default();
        let plan = plan_changes(&core, &mut graph, &[root.join("lib/label.ts")], false);
        assert_eq!(
            plan,
            HmrPlan {
                islands: [root.join("islands/Counter.tsx")].into(),
                modules: [root.join("islands/Counter.tsx"), root.join("lib/label.ts")].into(),
                ..HmrPlan::default()
            }
        );
        // The island itself: the routes importing it (SSR) don't make it a page update.
        let plan = plan_changes(
            &core,
            &mut graph,
            &[root.join("islands/Counter.tsx")],
            false,
        );
        assert!(!plan.page && !plan.reload, "{plan:?}");
        assert_eq!(plan.islands, [root.join("islands/Counter.tsx")].into());

        // The messages bump exactly those modules, and carry their new URLs.
        let msgs = hmr_messages(
            &core,
            &plan_changes(&core, &mut graph, &[root.join("lib/label.ts")], false),
        );
        assert_eq!(msgs.len(), 1);
        let (kind, msg) = &msgs[0];
        assert_eq!(*kind, "hot");
        let v = core.dev_version(&root.join("islands/Counter.tsx")).unwrap();
        assert_eq!(msg["islands"][0]["src"], "/islands/Counter.tsx");
        assert_eq!(
            msg["islands"][0]["url"],
            format!("/islands/Counter.tsx?t={v}")
        );
        assert_eq!(msg["islands"][0]["name"], "Counter");
        assert!(core.dev_version(&root.join("lib/label.ts")).is_some());
        assert!(core
            .dev_version(&root.join("components/Shared.tsx"))
            .is_none());
    }

    #[test]
    fn hmr_plan_routes_and_server_modules_update_the_page_framework_files_reload() {
        let (_dir, core) = hmr_app();
        let root = core.root.clone();
        let mut graph = HmrGraph::default();
        // A component an island and a route import: the island is re-imported first, then the
        // page refetched (it keeps that island, which already runs the new code).
        let plan = plan_changes(
            &core,
            &mut graph,
            &[root.join("components/Shared.tsx")],
            false,
        );
        assert!(plan.page && !plan.reload, "{plan:?}");
        assert_eq!(plan.islands, [root.join("islands/Other.tsx")].into());
        let msgs = hmr_messages(&core, &plan);
        let kinds: Vec<_> = msgs.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, ["hot", "page"]);
        assert_eq!(msgs[0].1["islands"][0]["src"], "/islands/Other.tsx");
        assert_eq!(msgs[1].1, json!({ "type": "page" }));
        let plan = plan_changes(&core, &mut graph, &[root.join("routes/index.tsx")], false);
        assert!(plan.page && plan.islands.is_empty(), "{plan:?}");
        assert_eq!(
            hmr_messages(&core, &plan),
            [("page", json!({ "type": "page" }))]
        );
        // Server-only modules only routes reach (directly or through another): a page update,
        // with no hot versions bumped (the browser never imports them).
        for lib in ["lib/db.ts", "lib/conn.ts"] {
            let plan = plan_changes(&core, &mut graph, &[root.join(lib)], false);
            assert!(
                plan.page && !plan.reload && plan.islands.is_empty(),
                "{lib}: {plan:?}"
            );
            assert_eq!(
                hmr_messages(&core, &plan),
                [("page", json!({ "type": "page" }))]
            );
            assert!(core.dev_version(&root.join(lib)).is_none(), "{lib}");
        }
        // With a stylesheet in the same batch: the CSS first, then the page.
        let plan = plan_changes(
            &core,
            &mut graph,
            &[root.join("lib/db.ts"), root.join("styles/b.css")],
            false,
        );
        let kinds: Vec<_> = hmr_messages(&core, &plan)
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(kinds, ["css", "page"]);
        // Loaded by the framework, not imported: session.ts (and what it imports) reloads.
        let plan = plan_changes(&core, &mut graph, &[root.join("session.ts")], false);
        assert!(plan.reload, "{plan:?}");
        let plan = plan_changes(&core, &mut graph, &[root.join("lib/auth.ts")], false);
        assert!(plan.reload, "{plan:?}");
        assert_eq!(hmr_messages(&core, &plan)[0].1, json!({ "type": "reload" }));
        let plan = plan_changes(&core, &mut graph, &[root.join("islands/Gone.tsx")], false);
        assert!(plan.reload, "{plan:?}");
        // nowaki.config / env.ts / .env (needs_restart) reload whatever else changed.
        let plan = plan_changes(&core, &mut graph, &[root.join("lib/label.ts")], true);
        assert!(plan.reload, "{plan:?}");
    }

    #[test]
    fn hmr_plan_css_swaps_in_place_unless_class_names_change() {
        let (_dir, core) = hmr_app();
        let root = core.root.clone();
        let mut graph = HmrGraph::default();
        // b.css is inlined into a.css (the route links a.css), so both are replaced.
        let plan = plan_changes(&core, &mut graph, &[root.join("styles/b.css")], false);
        assert_eq!(
            plan,
            HmrPlan {
                css: [root.join("styles/a.css"), root.join("styles/b.css")].into(),
                ..HmrPlan::default()
            }
        );
        let (kind, msg) = &hmr_messages(&core, &plan)[0];
        assert_eq!(*kind, "css");
        assert_eq!(msg["files"][1]["file"], "styles/b.css");
        assert_eq!(msg["files"][1]["url"], "/styles/b.css");

        // A CSS Module rule change is CSS; a renamed class re-imports its importers.
        let module = root.join("islands/S.module.css");
        let map = |css: &str| {
            let id = nowaki_core::css::css_scope_id(&root, &module);
            nowaki_core::css::mapping_object(&nowaki_core::css::scope_css(&id, css).1)
        };
        graph
            .css_maps
            .insert(module.clone(), map(".x { color: red; }"));
        std::fs::write(&module, ".x { color: blue; }\n").unwrap();
        let plan = plan_changes(&core, &mut graph, std::slice::from_ref(&module), false);
        assert_eq!(plan.css, [module.clone()].into());
        assert!(plan.modules.is_empty());
        std::fs::write(&module, ".y { color: blue; }\n").unwrap();
        let plan = plan_changes(&core, &mut graph, std::slice::from_ref(&module), false);
        assert!(plan.css.is_empty(), "{plan:?}");
        assert_eq!(plan.islands, [root.join("islands/Counter.tsx")].into());
        assert!(plan.modules.contains(&module));
    }

    #[test]
    fn directory_touches_are_not_changes() {
        use notify::event::{CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode};
        let (_dir, core) = hmr_app();
        let root = core.root.clone();
        let event = |kind: EventKind, path: &Path| notify::Event {
            kind,
            paths: vec![path.to_path_buf()],
            attrs: Default::default(),
        };
        let lib = root.join("lib");
        let label = root.join("lib/label.ts");
        // What Windows reports for a write to lib/label.ts: the file, and lib itself (the CI log
        // had `hmr reload lib, lib/label.ts, styles` for it).
        let batch: Vec<PathBuf> = [
            event(EventKind::Modify(ModifyKind::Any), &lib),
            event(EventKind::Modify(ModifyKind::Any), &label),
            event(EventKind::Modify(ModifyKind::Any), &root.join("styles")),
            event(
                EventKind::Modify(ModifyKind::Data(DataChange::Content)),
                &root.join("islands"),
            ),
        ]
        .iter()
        .flat_map(|e| watched_changes(&root, e))
        .collect();
        assert_eq!(batch, vec![label.clone()]);
        // So the edit stays a hot island update rather than a reload.
        let plan = plan_changes(&core, &mut HmrGraph::default(), &batch, false);
        assert_eq!(plan.islands, [root.join("islands/Counter.tsx")].into());
        assert!(!plan.reload, "{plan:?}");

        // A directory created, renamed or removed still counts (a removed one reloads).
        let created = event(EventKind::Create(CreateKind::Folder), &lib);
        assert_eq!(watched_changes(&root, &created), vec![lib.clone()]);
        let renamed = event(EventKind::Modify(ModifyKind::Name(RenameMode::To)), &lib);
        assert_eq!(watched_changes(&root, &renamed), vec![lib.clone()]);
        let gone = root.join("old");
        let removed = event(EventKind::Remove(RemoveKind::Folder), &gone);
        assert_eq!(watched_changes(&root, &removed), vec![gone.clone()]);
        let plan = plan_changes(&core, &mut HmrGraph::default(), &[gone], false);
        assert!(plan.reload);
        // Ignored places and event kinds stay ignored.
        let dep = event(
            EventKind::Modify(ModifyKind::Any),
            &root.join("node_modules/x/index.js"),
        );
        assert!(watched_changes(&root, &dep).is_empty());
        let access = event(EventKind::Access(notify::event::AccessKind::Any), &label);
        assert!(watched_changes(&root, &access).is_empty());
    }

    /// The real watcher on this OS: a write to a file in a subdirectory gives that file, and no
    /// directory reaches `plan_changes` (on Windows the subdirectory is reported as modified too).
    #[test]
    fn watcher_reports_the_written_file_not_its_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("lib")).unwrap();
        let label = root.join("lib/label.ts");
        std::fs::write(&label, "export const label = 1;\n").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
        let watch_root = root.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                let _ = tx.send(watched_changes(&watch_root, &event));
            }
        })
        .unwrap();
        watcher.watch(&root, RecursiveMode::Recursive).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(&label, "export const label = 2;\n").unwrap();
        let mut seen: Vec<PathBuf> = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !seen.contains(&label) && std::time::Instant::now() < deadline {
            if let Ok(paths) = rx.recv_timeout(Duration::from_millis(100)) {
                seen.extend(paths);
            }
        }
        // Late events for the same write.
        while let Ok(paths) = rx.recv_timeout(Duration::from_millis(500)) {
            seen.extend(paths);
        }
        assert!(seen.contains(&label), "{seen:?}");
        assert!(seen.iter().all(|p| !p.is_dir()), "{seen:?}");
    }
}
