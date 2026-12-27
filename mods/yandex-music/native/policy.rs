//! Only the trusted build of this package may reuse the legacy authenticated
//! profile or run the Music-specific page and lighting scripts.
use smooth_core::mods::{web_allowed, Manifest};
use std::sync::LazyLock;
static SPEC: LazyLock<Manifest> = LazyLock::new(|| Manifest::parse(include_str!("../mod.toml"), "yandex-music").expect("bundled music manifest"));
pub const WIDGET_SCRIPT: &str = include_str!("../main.js");
pub fn home() -> &'static str {
    SPEC.url.as_deref().expect("music url")
}
pub fn allowed(uri: &str) -> bool {
    uri == "about:blank" || web_allowed(uri, &SPEC.domains)
}
pub fn on_music(uri: &str) -> bool {
    uri.starts_with("https://music.yandex.ru/") || uri.starts_with("https://music.yandex.com/")
}
