//! CLI integration tests. They run the built binary: `nowaki build` on `examples/hello` and on
//! small apps next to it (output invariants, budgets, hints, content, routing config, Markdoc),
//! `nowaki prerender`, the runtime version check, `PORT` / `--host` handling and `nowaki upgrade`.
//! Tests that build need `examples/hello/node_modules` and are skipped without it.

use std::path::PathBuf;
use std::process::Command;

fn example_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/hello")
        .canonicalize()
        .expect("examples/hello path")
}

fn deps_installed(root: &std::path::Path) -> bool {
    root.join("node_modules/preact").exists()
        && root.join("node_modules/@nowaki-dev/runtime").exists()
}

#[test]
fn build_produces_expected_manifest_and_zero_js_live_island() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let _ = std::fs::remove_dir_all(root.join("dist"));
    let status = Command::new(bin)
        .arg("build")
        .arg(&root)
        .status()
        .expect("run nowaki build");
    assert!(status.success(), "nowaki build failed");

    let client = root.join("dist/client");
    let manifest = std::fs::read_to_string(client.join("manifest.json")).expect("manifest");
    assert!(manifest.contains("\"preload\""), "preload chains expected");

    // Jetstream island: registered, but no client chunk is emitted (zero added JS).
    let parsed: serde_json::Value = serde_json::from_str(&manifest).expect("manifest is JSON");
    let live_list = &parsed["liveIslands"];
    assert!(
        live_list
            .as_array()
            .is_some_and(|l| l.iter().any(|n| n == "LiveCounter")),
        "LiveCounter should be a live island: {live_list}"
    );
    assert!(
        manifest.contains("\"liveRuntime\""),
        "liveRuntime (live.js) expected"
    );
    let names: Vec<String> = std::fs::read_dir(&client)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|n| n.starts_with("LiveCounter.")),
        "live island must not ship a client chunk"
    );
    // Scope hoisting: the cyclic lib (cycle-a) is concatenated into Cycle, not its own chunk.
    assert!(
        !names.iter().any(|n| n.starts_with("cycle-a.")),
        "cyclic lib should be hoisted, not a separate chunk"
    );
    // Live islands are still emitted as server modules (needed for re-rendering).
    assert!(
        root.join("dist/server/islands/LiveCounter.js").exists(),
        "live island server module expected"
    );

    // Server functions: the allowlist (dist/server/functions.json) lists actions/todos' exports.
    let functions =
        std::fs::read_to_string(root.join("dist/server/functions.json")).expect("functions.json");
    for export in ["addTodo", "listTodos", "whoami"] {
        assert!(
            functions.contains(&format!("\"export\": \"{export}\"")),
            "server function {export} should be in functions.json"
        );
    }
    assert!(
        functions.contains("\"module\": \"actions/todos.js\""),
        "functions.json module should point at the built server module"
    );

    // The implementation never reaches the client (no server-only secret/store in the bundle).
    for chunk in &names {
        if chunk.ends_with(".js") {
            let body = std::fs::read_to_string(client.join(chunk)).unwrap_or_default();
            assert!(
                !body.contains("nowaki-server-only-secret"),
                "server secret leaked into client chunk {chunk}"
            );
        }
    }

    // The island chunk imports a proxy in a separate chunk (todos.*.js), not the server function
    // body.
    let todos_proxy = names
        .iter()
        .find(|n| n.starts_with("todos.") && n.ends_with(".js"))
        .expect("server-fn proxy chunk (todos.*.js) expected");
    let proxy = std::fs::read_to_string(client.join(todos_proxy)).unwrap();
    assert!(
        proxy.contains("__nowakiCall(") && proxy.contains("/__nowaki/fn"),
        "proxy chunk should be the fetch shim, not the impl"
    );
    // The proxy's ids match functions.json (computed independently for client and server).
    for id in ["675f80133a1699f8", "6c90d7dc921a9a3f", "781de5a7f5ba2469"] {
        assert!(functions.contains(id), "functions.json missing id {id}");
        assert!(proxy.contains(id), "proxy missing id {id}");
    }

    // `<form action={fn}>`: the proxy's toString returns "__nowaki_action:<id>" for form
    // interception to pick up.
    assert!(
        functions.contains("\"export\": \"addTodoForm\""),
        "addTodoForm (form-action server fn) should be in functions.json"
    );
    assert!(
        proxy.contains("__nowaki_action:"),
        "proxy should expose a form-action sentinel via toString"
    );
    // The islands runtime chunk bundles form interception.
    assert!(
        names.iter().any(|n| {
            n.starts_with("islands.")
                && n.ends_with(".js")
                && std::fs::read_to_string(client.join(n))
                    .map(|s| s.contains("__nowaki_action:"))
                    .unwrap_or(false)
        }),
        "islands runtime should ship the <form action> interceptor"
    );

    // Virtual modules (plugin resolveId / load): on the client the generated source is
    // concatenated into the island chunk, and no bare `virtual:` specifier remains.
    let vbadge = names
        .iter()
        .find(|n| n.starts_with("VirtualBadge.") && n.ends_with(".js"))
        .expect("VirtualBadge client chunk expected");
    let vbody = std::fs::read_to_string(client.join(vbadge)).unwrap();
    assert!(
        vbody.contains("VIRTUAL_OK"),
        "virtual module source should be bundled into the island chunk"
    );
    assert!(
        !vbody.contains("virtual:build-info"),
        "bare virtual specifier should be inlined, not left as an import"
    );
    // SSR: inlined as a data: module (Node can import it directly).
    let vserver =
        std::fs::read_to_string(root.join("dist/server/islands/VirtualBadge.js")).unwrap();
    assert!(
        vserver.contains("data:text/javascript,"),
        "virtual module should be inlined as a data: module for SSR"
    );
    assert!(
        !vserver.contains("\"virtual:build-info\""),
        "no raw virtual specifier should remain in the server module"
    );

    let _ = std::fs::remove_dir_all(root.join("dist"));
}

/// A small app next to examples/hello (sharing its node_modules) with one island page.
fn budget_app(budget: &str) -> tempfile::TempDir {
    let root = example_root();
    let dir = tempfile::Builder::new()
        .prefix("budget-app-")
        .tempdir_in(root.parent().unwrap())
        .expect("tempdir");
    let app = dir.path();
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::create_dir_all(app.join("islands")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("node_modules"), app.join("node_modules")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(root.join("node_modules"), app.join("node_modules")).unwrap();
    std::fs::write(app.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(
        app.join("islands/Clock.tsx"),
        "import { useState } from \"preact/hooks\";\nexport default function Clock() { const [n, set] = useState(0); return <button onClick={() => set(n + 1)}>{n}</button>; }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("routes/index.tsx"),
        format!("import Clock from \"../islands/Clock.tsx\";\nexport const budget = {budget};\nexport default function Home() {{ return <Clock />; }}\n"),
    )
    .unwrap();
    std::fs::write(
        app.join("routes/about.tsx"),
        "export const budget = { js: 0.1 };\nexport default function About() { return <p>about</p>; }\n",
    )
    .unwrap();
    dir
}

#[test]
fn build_reports_route_js_and_fails_over_budget() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");

    let ok = budget_app("{ js: 100 }");
    let out = Command::new(bin)
        .arg("build")
        .arg(ok.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "within budget must build: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("first-load JS per route"),
        "the report is always printed:\n{stdout}"
    );
    let report = std::fs::read_to_string(ok.path().join("dist/route-js.json")).unwrap();
    assert!(
        report.contains("\"url\": \"/\"") && report.contains("\"Clock\""),
        "{report}"
    );
    // A page with no islands ships no JS, so even a tiny budget passes.
    assert!(report.contains("\"url\": \"/about\""), "{report}");

    let over = budget_app("{ js: 0.5 }");
    let out = Command::new(bin)
        .arg("build")
        .arg(over.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "over budget must fail the build");
    assert!(stderr.contains("over their JS budget"), "{stderr}");

    let typo = budget_app("{ js: \"8\" }");
    let out = Command::new(bin)
        .arg("build")
        .arg(typo.path())
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "an unreadable budget must fail, not be ignored"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("budget.js"));
}

#[test]
fn build_hints_at_islands_that_could_ship_no_js() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    // Its own app: tests run in parallel, and another one rebuilds examples/hello.
    let app = budget_app("{ js: 100 }");
    std::fs::write(
        app.path().join("islands/Tag.tsx"),
        "export default function Tag() { return <span>v1</span>; }\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("islands/Width.tsx"),
        "import { useEffect, useState } from \"preact/hooks\";\nexport default function Width() { const [w, set] = useState(0); useEffect(() => set(innerWidth), []); return <b onClick={() => set(0)}>{w}</b>; }\n",
    )
    .unwrap();
    let out = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .expect("run nowaki build");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("islands/Clock.tsx could be a live island (useState, onClick)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("islands/Tag.tsx has no state or event handlers"),
        "{stdout}"
    );
    // An island that needs the browser (useEffect) gets no hint.
    assert!(!stdout.contains("islands/Width.tsx"), "{stdout}");

    let quiet = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .env("NOWAKI_HINTS", "0")
        .output()
        .expect("run nowaki build");
    assert!(!String::from_utf8_lossy(&quiet.stdout).contains("could be a live island"));
}

#[test]
fn build_fails_on_an_invalid_content_entry() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    let c = app.path().join("content");
    std::fs::create_dir_all(c.join("posts")).unwrap();
    std::fs::write(
        c.join("config.ts"),
        r#"import { defineCollection } from "@nowaki-dev/runtime/content";
const post = { "~standard": { version: 1, vendor: "test", validate: (v: any) =>
  typeof v?.title === "string" ? { value: v } : { issues: [{ message: "is required", path: ["title"] }] } } };
export const posts = defineCollection({ schema: post });
"#,
    )
    .unwrap();
    std::fs::write(c.join("posts/good.md"), "---\ntitle: Good\n---\n# Good\n").unwrap();
    let ok = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ok.stdout).contains("content: 1 entries checked"));

    std::fs::write(c.join("posts/bad.md"), "---\nauthor: x\n---\nno title\n").unwrap();
    let bad = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        !bad.status.success(),
        "an invalid entry must fail the build"
    );
    assert!(
        stderr.contains("content/posts/bad.md: title: is required"),
        "{stderr}"
    );
}

#[test]
fn build_writes_routing_json_and_rejects_an_invalid_config_first() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    let config = app.path().join("nowaki.config.mjs");
    std::fs::write(
        &config,
        r#"export default {
  basePath: "/app/",
  redirects: async () => [{ source: "/old/[...rest]", destination: "/new/[...rest]", permanent: true }],
  headers: [{ source: "/api/[...rest]", headers: { "Cache-Control": "no-store" } }],
};
"#,
    )
    .unwrap();
    let ok = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let routing: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(app.path().join("dist/server/routing.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        routing,
        serde_json::json!({
            "basePath": "/app",
            "redirects": [{ "source": "/old/[...rest]", "destination": "/new/[...rest]", "status": 308 }],
            "headers": [{ "source": "/api/[...rest]", "headers": [{ "key": "cache-control", "value": "no-store" }] }]
        })
    );

    std::fs::write(
        &config,
        r#"export default { redirects: [{ source: "/a", destination: "//evil.example" }] };
"#,
    )
    .unwrap();
    std::fs::remove_dir_all(app.path().join("dist")).unwrap();
    let bad = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        !bad.status.success(),
        "an unsafe destination must fail the build"
    );
    assert!(stderr.contains("redirects[0].destination"), "{stderr}");
    assert!(
        !app.path().join("dist").exists(),
        "the config is checked before anything is built"
    );

    // Without routing keys there's no routing.json, so servers skip the rules entirely.
    std::fs::write(
        &config,
        "export default { site: \"https://example.com\" };\n",
    )
    .unwrap();
    let plain = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    assert!(
        plain.status.success(),
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert!(!app.path().join("dist/server/routing.json").exists());
}

#[test]
fn build_compiles_markdoc_through_the_official_plugin() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    if !root.join("node_modules/@nowaki-dev/markdoc").exists() {
        eprintln!("skip: @nowaki-dev/markdoc not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    std::fs::create_dir_all(app.path().join("markdoc")).unwrap();
    std::fs::write(
        app.path().join("nowaki.config.mjs"),
        r#"import { markdoc } from "@nowaki-dev/markdoc";
export default { plugins: [markdoc()] };
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("markdoc/page.mdoc"),
        "---\ntitle: Doc\n---\n\n# Hello Markdoc\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("routes/doc.tsx"),
        r#"import Doc from "../markdoc/page.mdoc";
export default function Page() { return <Doc />; }
"#,
    )
    .unwrap();
    let ok = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&ok.stderr);
    assert!(ok.status.success(), "{stderr}");
    let compiled = std::fs::read_to_string(app.path().join("dist/server/markdoc/page.js")).unwrap();
    assert!(
        compiled.contains("renderMarkdoc") && compiled.contains("Hello Markdoc"),
        "{compiled}"
    );
    let route = std::fs::read_to_string(app.path().join("dist/server/routes/doc.js")).unwrap();
    assert!(route.contains("markdoc/page"), "{route}");

    std::fs::write(app.path().join("markdoc/page.mdoc"), "{% nope /%}\n").unwrap();
    std::fs::remove_dir_all(app.path().join("dist")).unwrap();
    let bad = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(!bad.status.success(), "invalid Markdoc must fail the build");
    assert!(
        err.contains("Markdoc validation failed") || err.contains("Undefined tag"),
        "{err}"
    );
}

#[test]
fn prerender_refuses_an_out_that_is_the_build() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    let built = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    assert!(built.status.success());
    for out in ["dist", "dist/", "dist/server"] {
        let run = Command::new(bin)
            .arg("prerender")
            .arg(app.path())
            .args(["--out", out])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success(), "--out {out} must be refused");
        assert!(
            stderr.to_lowercase().contains("choose another directory"),
            "{stderr}"
        );
        // The earlier build is untouched.
        assert!(
            app.path().join("dist/server/routes/index.js").is_file(),
            "--out {out}"
        );
        assert!(app.path().join("dist/client").is_dir(), "--out {out}");
    }
}

#[test]
fn prerender_skip_build_requires_dist() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    let run = Command::new(bin)
        .arg("prerender")
        .arg(app.path())
        .arg("--skip-build")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "{stderr}");
    assert!(
        stderr.contains("Not built yet"),
        "must refuse without dist/: {stderr}"
    );
}

#[test]
fn prerender_skip_build_reuses_dist() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    let built = Command::new(bin)
        .arg("build")
        .arg(app.path())
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let out = app.path().join("dist/static-skip");
    let run = Command::new(bin)
        .arg("prerender")
        .arg(app.path())
        .args(["--out", out.to_str().unwrap()])
        .arg("--skip-build")
        .output()
        .unwrap();
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.status.success(), "{combined}");
    assert!(combined.contains("--skip-build"), "{combined}");
    assert!(out.join("index.html").is_file(), "{combined}");
    assert!(out.join("about/index.html").is_file(), "{combined}");
}

/// An app that logs ~1 MiB to stdout per render: Node's pipe writes are synchronous on Linux,
/// so prerender has to keep reading the server's stdout after READY or every request hangs. (On
/// macOS Node buffers instead; there the test still checks that the logs are passed through.)
#[test]
fn prerender_keeps_reading_a_chatty_servers_stdout() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let app = budget_app("{ js: 100 }");
    std::fs::write(
        app.path().join("routes/about.tsx"),
        "export default function About() {\n  const line = \"x\".repeat(4096);\n  for (let i = 0; i < 256; i++) console.log(line);\n  return <p>about</p>;\n}\n",
    )
    .unwrap();
    let log = app.path().join("prerender.log");
    let mut child = Command::new(bin)
        .arg("prerender")
        .arg(app.path())
        .stdout(std::fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("prerender hung (the server's stdout isn't being drained)");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let out = std::fs::read_to_string(&log).unwrap();
    let tail = &out[out.len().saturating_sub(2000)..];
    assert!(status.success(), "{tail}");
    assert!(out.contains("prerender done"), "{tail}");
    assert!(app.path().join("dist/static/about/index.html").is_file());
    // The app's logs are passed through.
    assert!(out.contains(&"x".repeat(4096)));
}

fn prerender_multi_page_app(extra_routes: usize) -> tempfile::TempDir {
    let app = budget_app("{ js: 100 }");
    std::fs::write(
        app.path().join("routes/index.tsx"),
        "export default function Home() { return <p>home</p>; }\n",
    )
    .unwrap();
    for i in 0..extra_routes {
        std::fs::write(
            app.path().join(format!("routes/p{i}.tsx")),
            format!("export default function P{i}() {{ return <p>{i}</p>; }}\n"),
        )
        .unwrap();
    }
    app
}

/// Every file under `dir`, keyed by its path relative to `dir`, with its contents.
fn dir_snapshot(dir: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    fn walk(
        base: &std::path::Path,
        root: &std::path::Path,
        out: &mut std::collections::BTreeMap<String, Vec<u8>>,
    ) {
        let read_dir = match std::fs::read_dir(base) {
            Ok(d) => d,
            Err(_) => return,
        };
        for ent in read_dir.flatten() {
            let path = ent.path();
            let meta = ent.metadata().expect("metadata");
            if meta.is_dir() {
                walk(&path, root, out);
            } else if meta.is_file() {
                let rel = path.strip_prefix(root).expect("under root");
                out.insert(
                    rel.to_string_lossy().into_owned(),
                    std::fs::read(&path).expect("read file"),
                );
            }
        }
    }
    walk(dir, dir, &mut out);
    out
}

/// With `NOWAKI_PRERENDER_POOL_THRESHOLD=1`, a pool of workers writes the same files as a single
/// worker.
#[test]
fn prerender_worker_pool_matches_single_worker_output() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let bin = env!("CARGO_BIN_EXE_nowaki");
    // index, about and p0..p2: with threshold 1 and NOWAKI_PRERENDER_WORKERS=2 the pool uses 2
    // workers.
    let app = prerender_multi_page_app(3);
    let single_out = app.path().join("dist/static-single");
    let pool_out = app.path().join("dist/static-pool");
    let _ = std::fs::remove_dir_all(single_out.parent().unwrap());

    let single = Command::new(bin)
        .arg("prerender")
        .arg(app.path())
        .arg("--out")
        .arg(&single_out)
        .env("NOWAKI_PRERENDER_POOL_THRESHOLD", "0")
        .output()
        .unwrap();
    let single_stdout = String::from_utf8_lossy(&single.stdout);
    assert!(
        single.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&single.stderr),
        single_stdout
    );
    assert!(
        !single_stdout.contains("Node render workers"),
        "threshold 0 must not start a pool:\n{single_stdout}"
    );

    let pool = Command::new(bin)
        .arg("prerender")
        .arg(app.path())
        .arg("--out")
        .arg(&pool_out)
        .env("NOWAKI_PRERENDER_POOL_THRESHOLD", "1")
        .env("NOWAKI_PRERENDER_WORKERS", "2")
        .output()
        .unwrap();
    let pool_stdout = String::from_utf8_lossy(&pool.stdout);
    let pool_stderr = String::from_utf8_lossy(&pool.stderr);
    assert!(pool.status.success(), "{pool_stderr}\n{pool_stdout}");
    assert!(
        pool_stdout.contains("2 Node render workers"),
        "expected a 2-worker pool:\n{pool_stdout}"
    );
    assert!(pool_stdout.contains("prerender done"), "{pool_stdout}");

    let a = dir_snapshot(&single_out);
    let b = dir_snapshot(&pool_out);
    assert_eq!(a.len(), b.len(), "file count differs");
    for (path, bytes) in &a {
        assert_eq!(b.get(path), Some(bytes), "mismatch at {path}");
    }
}

#[test]
fn every_server_command_refuses_a_runtime_older_than_the_cli_supports() {
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let dir = tempfile::tempdir().expect("tempdir");
    let app = dir.path();
    std::fs::create_dir_all(app.join("routes")).unwrap();
    std::fs::write(
        app.join("routes/index.tsx"),
        "export default function Home() { return <p>hi</p>; }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("nowaki.config.mjs"),
        "export default { basePath: \"/app\" };\n",
    )
    .unwrap();
    let runtime = app.join("node_modules/@nowaki-dev/runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::write(
        runtime.join("package.json"),
        r#"{"name":"@nowaki-dev/runtime","version":"0.16.3"}"#,
    )
    .unwrap();
    // The ports matter only if a command got past the check (it must not).
    for args in [
        &["dev", "--port", "5420"][..],
        &["build"],
        &["start", "--port", "5421"],
        &["prerender"],
    ] {
        let out = Command::new(bin)
            .args(&args[..1])
            .arg(app)
            .args(&args[1..])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?} must fail:\n{stderr}");
        assert!(
            stderr.contains("@nowaki-dev/runtime 0.16.3 is too old")
                && stderr.contains(env!("CARGO_PKG_VERSION"))
                && stderr.contains("npm i @nowaki-dev/runtime@^"),
            "{args:?}:\n{stderr}"
        );
    }
    assert!(!app.join("dist").exists(), "nothing is built");
}

#[test]
fn every_server_command_refuses_a_runtime_of_a_newer_major() {
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let dir = tempfile::tempdir().expect("tempdir");
    let runtime = dir.path().join("node_modules/@nowaki-dev/runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::write(
        runtime.join("package.json"),
        r#"{"name":"@nowaki-dev/runtime","version":"99.0.0"}"#,
    )
    .unwrap();
    for cmd in ["dev", "build", "start", "prerender"] {
        let out = Command::new(bin).arg(cmd).arg(dir.path()).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{cmd} must fail:\n{stderr}");
        assert!(
            stderr.contains("@nowaki-dev/runtime 99.0.0 is a newer major than nowaki")
                && stderr.contains(env!("CARGO_PKG_VERSION"))
                && stderr.contains("npm i -D nowaki@99.0.0"),
            "{cmd}:\n{stderr}"
        );
    }
}

/// An app that `nowaki start` gets far enough in to bind its port (it would then fail on the
/// fake sidecar; the bind comes first).
fn startable_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = dir.path();
    std::fs::create_dir_all(app.join("dist/client")).unwrap();
    std::fs::write(app.join("dist/client/manifest.json"), "{}").unwrap();
    let server = app.join("node_modules/@nowaki-dev/runtime/server");
    std::fs::create_dir_all(&server).unwrap();
    std::fs::write(server.join("prod-sidecar.mjs"), "process.exit(1);\n").unwrap();
    dir
}

/// Runs `nowaki <args>` with `env`, without PORT / NOWAKI_HOST from the outer environment.
fn run_with_env(args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nowaki"));
    cmd.args(args).env_remove("PORT").env_remove("NOWAKI_HOST");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn dev_and_start_read_port_and_host_with_the_flags_winning() {
    let app = startable_app();
    let dir = app.path().to_str().unwrap();
    // Each case holds the port, so the server's bind fails and names what it tried.
    let taken = |host: &str, port: u16| std::net::TcpListener::bind((host, port)).unwrap();
    for cmd in ["dev", "start"] {
        let held = taken("127.0.0.1", 5860);
        let (ok, out) = run_with_env(&[cmd, dir], &[("PORT", "5860")]);
        assert!(
            !ok && out.contains("port 5860 is already in use on 127.0.0.1"),
            "{cmd} PORT:\n{out}"
        );
        let (ok, out) = run_with_env(&[cmd, dir, "--port", "5860"], &[("PORT", "1")]);
        assert!(
            !ok && out.contains("port 5860 is already in use"),
            "{cmd} --port wins:\n{out}"
        );
        let (ok, out) = run_with_env(
            &[cmd, dir, "--port", "5860", "--host", "127.0.0.1"],
            &[("NOWAKI_HOST", "0.0.0.0")],
        );
        assert!(
            !ok && out.contains("in use on 127.0.0.1"),
            "{cmd} --host <addr> wins:\n{out}"
        );
        drop(held);

        let held = taken("0.0.0.0", 5861);
        let (ok, out) = run_with_env(&[cmd, dir, "--port", "5861", "--host"], &[]);
        assert!(
            !ok && out.contains("port 5861 is already in use on 0.0.0.0"),
            "{cmd} bare --host:\n{out}"
        );
        let (ok, out) = run_with_env(&[cmd, dir, "--port", "5861"], &[("NOWAKI_HOST", "0.0.0.0")]);
        assert!(
            !ok && out.contains("in use on 0.0.0.0"),
            "{cmd} NOWAKI_HOST:\n{out}"
        );
        drop(held);

        let (ok, out) = run_with_env(&[cmd, dir], &[("PORT", "web")]);
        assert!(
            !ok && out.contains("PORT=\"web\" is not a port number"),
            "{cmd} bad PORT:\n{out}"
        );
        // `--host <dir>`: the directory would be read as the address.
        let (ok, out) = run_with_env(&[cmd, "--host", dir], &[]);
        assert!(
            !ok && out.contains("is not an address"),
            "{cmd} --host <dir>:\n{out}"
        );
    }
}

#[test]
fn upgrade_to_a_new_major_reports_what_to_change_and_installs_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = dir.path();
    let pkg = r#"{"dependencies":{"@nowaki-dev/runtime":"^0.19.3"},"devDependencies":{"nowaki":"^0.19.3"}}"#;
    std::fs::write(app.join("package.json"), pkg).unwrap();
    std::fs::create_dir_all(app.join("routes/api")).unwrap();
    std::fs::write(
        app.join("routes/_error.tsx"),
        "export default () => null;\n",
    )
    .unwrap();
    std::fs::write(
        app.join("routes/api/hello.ts"),
        "export function get() {\n  return { ok: true };\n}\n",
    )
    .unwrap();
    std::fs::write(
        app.join("nowaki.config.mjs"),
        "export default {\n  basepath: \"/x\",\n};\n",
    )
    .unwrap();
    let dir_s = app.to_str().unwrap();
    for args in [
        &["upgrade", dir_s, "--to", "1.0.0"][..],
        &["upgrade", dir_s, "--to", "1.0.0", "--check"],
    ] {
        let (ok, out) = run_with_env(args, &[]);
        assert!(!ok, "{args:?}:\n{out}");
        for want in [
            "Readiness for 1.0.0",
            "routes/_error.tsx:1",
            "routes/api/hello.ts:1",
            "nowaki.config.mjs:2",
            "Did you mean `basePath`?",
            "nothing was installed",
        ] {
            assert!(out.contains(want), "{args:?}: {want}\n{out}");
        }
    }
    assert_eq!(
        std::fs::read_to_string(app.join("package.json")).unwrap(),
        pkg,
        "read-only"
    );
    assert!(!app.join("node_modules").exists() && !app.join("package-lock.json").exists());

    // Fixed: --check passes (exit 0) and still installs nothing.
    std::fs::rename(app.join("routes/_error.tsx"), app.join("routes/_500.tsx")).unwrap();
    std::fs::write(
        app.join("routes/api/hello.ts"),
        "export function GET() {}\n",
    )
    .unwrap();
    std::fs::write(
        app.join("nowaki.config.mjs"),
        "export default { basePath: \"/x\" };\n",
    )
    .unwrap();
    let (ok, out) = run_with_env(&["upgrade", dir_s, "--to", "1.0.0", "--check"], &[]);
    assert!(ok && out.contains("nothing must change"), "{out}");
    assert_eq!(
        std::fs::read_to_string(app.join("package.json")).unwrap(),
        pkg
    );

    let (ok, out) = run_with_env(&["upgrade", dir_s, "--to", "^1"], &[]);
    assert!(!ok && out.contains("neither a version"), "{out}");
}

#[test]
fn openapi_writes_api_routes_and_refuses_a_config_without_the_key() {
    let root = example_root();
    if !deps_installed(&root) {
        eprintln!("skip: examples/hello deps not installed");
        return;
    }
    let dir = tempfile::Builder::new()
        .prefix("openapi-app-")
        .tempdir_in(root.parent().unwrap())
        .expect("tempdir");
    let app = dir.path();
    std::fs::create_dir_all(app.join("routes/api/posts")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("node_modules"), app.join("node_modules")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(root.join("node_modules"), app.join("node_modules")).unwrap();
    std::fs::write(app.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(
        app.join("nowaki.config.mjs"),
        "export default { openapi: { title: \"Shop\", version: \"1.0.0\" }, basePath: \"/app\", site: \"https://shop.example\" };\n",
    )
    .unwrap();
    std::fs::write(
        app.join("routes/index.tsx"),
        "export default function Page() { return null; }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("routes/feed.xml.ts"),
        "export function GET() { return \"\"; }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("routes/api/posts/[id].ts"),
        "export function GET() {}\nexport function POST() {}\n",
    )
    .unwrap();
    let dir_s = app.to_str().unwrap();
    let bin = env!("CARGO_BIN_EXE_nowaki");
    let printed = Command::new(bin)
        .args(["openapi", dir_s, "-o", "-"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&printed.stdout);
    let stderr = String::from_utf8_lossy(&printed.stderr);
    assert!(
        printed.status.success(),
        "stdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(&stdout).expect(&stdout);
    assert_eq!(v["openapi"], "3.1.0");
    assert_eq!(v["info"]["title"], "Shop");
    assert_eq!(v["servers"][0]["url"], "https://shop.example");
    assert!(v["paths"].get("/app/api/posts/{id}").is_some(), "{v}");
    assert!(v["paths"].get("/app/feed.xml").is_none());
    assert!(v["paths"].get("/app").is_none());

    let wrote = Command::new(bin).args(["openapi", dir_s]).output().unwrap();
    assert!(
        wrote.status.success(),
        "{}",
        String::from_utf8_lossy(&wrote.stderr)
    );
    let file = std::fs::read_to_string(app.join("openapi.json")).expect("openapi.json");
    assert!(file.contains("\"/app/api/posts/{id}\""));

    std::fs::write(
        app.join("nowaki.config.mjs"),
        "export default { site: \"https://shop.example\" };\n",
    )
    .unwrap();
    let missing = Command::new(bin)
        .args(["openapi", dir_s, "-o", "-"])
        .output()
        .unwrap();
    let err = format!(
        "{}{}",
        String::from_utf8_lossy(&missing.stdout),
        String::from_utf8_lossy(&missing.stderr)
    );
    assert!(
        !missing.status.success() && err.contains("no `openapi` key"),
        "{err}"
    );
}
