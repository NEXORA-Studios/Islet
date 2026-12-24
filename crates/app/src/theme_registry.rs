//! Process-wide theme package registry with live reload support.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

use islet_config::{Config, Paths};
use islet_protocol::{ThemeId, ThemeMeta};
use islet_theme_pack::{ThemePackage, ThemeRegistry};

static REGISTRY: OnceLock<RwLock<Arc<ThemeRegistry>>> = OnceLock::new();

fn user_dir() -> PathBuf {
    Paths::current().themes_dir
}

fn load() -> Arc<ThemeRegistry> {
    let registry = ThemeRegistry::load(Some(user_dir().as_path()));
    for error in registry.errors() {
        eprintln!("Islet themes: {error}");
    }
    Arc::new(registry)
}

fn slot() -> &'static RwLock<Arc<ThemeRegistry>> {
    REGISTRY.get_or_init(|| RwLock::new(load()))
}

pub fn current() -> Arc<ThemeRegistry> {
    slot().read().expect("theme registry lock poisoned").clone()
}

/// Re-scan the user theme directory and replace the process-wide registry.
pub fn reload() -> Arc<ThemeRegistry> {
    let fresh = load();
    let mut guard = slot().write().expect("theme registry lock poisoned");
    *guard = fresh.clone();
    fresh
}

pub fn fingerprint() -> u64 {
    islet_theme_pack::directory_fingerprint(&user_dir())
}

pub fn metas() -> Vec<&'static ThemeMeta> {
    current().metas()
}

pub fn meta(id: ThemeId) -> Option<&'static ThemeMeta> {
    current().get(id).map(|package| package.meta)
}

pub fn package(id: ThemeId) -> Option<Arc<ThemePackage>> {
    current().get_owned(id)
}

/// Assign stable seeds to newly seen themes. Built-in package manifests carry their
/// historical seeds (42 / 7); custom themes get a deterministic id-derived seed.
pub fn ensure_seeds(config: &mut Config) {
    let registry = current();
    for package in registry.packages() {
        let id = package.id();
        if config.seed_of(id).unwrap_or(0) == 0 {
            config.set_seed(id, package.default_seed);
        }
    }
}
