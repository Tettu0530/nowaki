//! `nowaki openapi` and the dev document at `/__nowaki/openapi.json`.
//!
//! Both read `openapi: { title, version }` from nowaki.config. Without that key nothing is
//! written and the dev URL is 404. Production (`nowaki start` and the adapters) does not serve
//! the document: publishing the API's shape is the app's choice, made with the file this command
//! writes.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use nowaki_core::NowakiCore;
use serde_json::Value;

use nowaki_core::openapi::{Generated, OpenApiOptions};

/// The config's `openapi` key, plus the routing facts the paths are built with.
pub struct Spec {
    pub title: String,
    pub version: String,
    pub base_path: String,
    pub trailing_slash: String,
    pub server: Option<String>,
    pub i18n: bool,
}

impl Spec {
    fn options(&self) -> OpenApiOptions<'_> {
        OpenApiOptions {
            title: &self.title,
            version: &self.version,
            base_path: &self.base_path,
            trailing_slash: &self.trailing_slash,
            server: self.server.as_deref(),
            i18n: self.i18n,
        }
    }
}

const MISSING: &str = "\
nowaki.config has no `openapi` key, so no document is generated.
Add `openapi: { title: \"…\", version: \"…\" }` (defineConfig from @nowaki-dev/runtime/config).
`nowaki dev` serves the document at /__nowaki/openapi.json only when that key is set.
Production does not serve it.";

/// `Some` when nowaki.config has a usable `openapi` object.
pub fn spec_from_config(config: &Value) -> Result<Option<Spec>> {
    let Some(o) = config.get("openapi") else {
        return Ok(None);
    };
    if !o.is_object() {
        bail!("openapi must be an object");
    }
    let title = o
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let version = o
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() || version.is_empty() {
        bail!("openapi.title and openapi.version must be non-empty strings");
    }
    Ok(Some(Spec {
        title,
        version,
        base_path: config
            .pointer("/routing/basePath")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        trailing_slash: config
            .pointer("/routing/trailingSlash")
            .and_then(Value::as_str)
            .unwrap_or("ignore")
            .to_string(),
        server: config
            .get("site")
            .and_then(Value::as_str)
            .map(str::to_string),
        i18n: config.pointer("/routing/i18n").is_some(),
    }))
}

/// The document for `routes/`, read through `core` so plugin transforms apply.
pub fn render(core: &NowakiCore, spec: &Spec) -> Result<Generated> {
    nowaki_core::openapi::generate(
        &core.root.join("routes"),
        |p| core.read_source(p),
        &spec.options(),
    )
}

/// `nowaki openapi`. Fails without `routes/` or without `openapi` in nowaki.config.
pub fn run(root: PathBuf, out: String) -> Result<()> {
    if !root.join("routes").is_dir() {
        bail!("routes/ not found ({}).", root.display());
    }
    crate::runtime::check(&root)?;
    let spawned = crate::plugins::spawn(&root, true)?;
    let (host, config) = spawned.finish()?;
    let config = config?;
    let Some(spec) = spec_from_config(&config)? else {
        bail!("{MISSING}");
    };
    let mut core = NowakiCore::new(root.clone());
    if let Some(host) = &host {
        core.set_plugins(host.bridge.clone());
    }
    let doc = render(&core, &spec)?;
    drop(host);
    drop(core);
    if out == "-" {
        print!("{}", doc.json);
        return Ok(());
    }
    let path = output_path(&root, &out);
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("failed to create: {}", dir.display()))?;
        }
    }
    std::fs::write(&path, &doc.json)
        .with_context(|| format!("failed to write: {}", path.display()))?;
    println!(
        "{} {} path(s), {} operation(s) → {}",
        crate::ui::green("✓ openapi"),
        doc.paths,
        doc.operations,
        crate::ui::dim(&path.display().to_string())
    );
    Ok(())
}

fn output_path(root: &Path, out: &str) -> PathBuf {
    let path = PathBuf::from(out);
    if path.is_absolute() {
        path
    } else {
        root.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spec_reads_title_version_and_routing() {
        let config = json!({
            "openapi": { "title": " Shop ", "version": "1.0.0" },
            "site": "https://shop.example",
            "routing": { "basePath": "/app", "trailingSlash": "always", "i18n": { "locales": ["en"] } }
        });
        let spec = spec_from_config(&config).unwrap().unwrap();
        assert_eq!(spec.title, "Shop");
        assert_eq!(spec.version, "1.0.0");
        assert_eq!(spec.base_path, "/app");
        assert_eq!(spec.trailing_slash, "always");
        assert_eq!(spec.server.as_deref(), Some("https://shop.example"));
        assert!(spec.i18n);
        assert!(spec_from_config(&json!({})).unwrap().is_none());
        assert!(spec_from_config(&json!({"openapi": {"title": "A"}})).is_err());
    }
}
