//! The v1 package contract. Paths and commands are never supplied by a script.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    pub enabled: bool,
    pub grant: String,
    pub options: BTreeMap<String, bool>,
    pub position: Option<usize>,
    /// Once imported, deleting the profile copy must not resurrect the old one.
    pub in_profile: bool,
    /// Runtime slots never go into bar.order or onto disk.
    #[serde(skip)]
    pub slot: Option<u16>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub api: u16,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub placement: Placement,
    #[serde(default)]
    pub panel: Panel,
    pub panel_width: Option<u16>,
    pub panel_height: Option<u16>,
    #[serde(default)]
    pub activation: Activation,
    #[serde(default)]
    pub windows: bool,
    #[serde(default)]
    pub settings: BTreeMap<String, Setting>,
    #[serde(default)]
    pub interval_ms: u64,
    pub helper: Option<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub media: bool,
    #[serde(default)]
    pub icon: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub label: String,
    pub default: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Placement {
    Left,
    Right,
    Pill,
    Home,
    Both,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Panel {
    #[default]
    Native,
    Html,
    Web,
    None,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activation {
    #[default]
    Enable,
    Hover,
}

/// Only used by shell-rendered, user-activated native buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowAction {
    SnapLeft,
    SnapRight,
    Center,
    Minimize,
    Maximize,
    Restore,
}

/// Only canonical three-part versions have a direction in API 1.
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    fn parse(s: &str) -> Option<[u128; 3]> {
        let mut parts = s.split('.');
        let mut result = [0; 3];
        for value in &mut result {
            let part = parts.next()?;
            if !part.bytes().all(|b| b.is_ascii_digit()) || part.len() > 1 && part.starts_with('0') {
                return None;
            }
            *value = part.parse().ok()?;
        }
        parts.next().is_none().then_some(result)
    }
    Some(parse(a)?.cmp(&parse(b)?))
}
#[test]
fn mod_library_numeric_versions() {
    use std::cmp::Ordering;
    assert_eq!(compare_versions("1.9.0", "1.10.0"), Some(Ordering::Less));
    assert_eq!(compare_versions("1.10.0", "1.9.0"), Some(Ordering::Greater));
    for v in ["v1.0.0", "01.1.1", "1.0", "nightly", "1.2.3-beta"] {
        assert_eq!(compare_versions(v, "1.0.0"), None)
    }
}
pub fn valid_id(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !matches!(s, "aux" | "prn" | "con" | "nul")
        && !(s.len() == 4 && (s.starts_with("com") || s.starts_with("lpt")) && s.as_bytes()[3].is_ascii_digit())
}
pub fn web_allowed(url: &str, hosts: &[String]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && hosts.iter().any(|d| d == host) && !url.contains(['\\', '\r', '\n', '\t'])
}
impl Manifest {
    pub fn parse(text: &str, folder: &str) -> Result<Self, String> {
        Self::parse_package(text, Some(folder))
    }
    pub fn parse_package(text: &str, folder: Option<&str>) -> Result<Self, String> {
        let v: Self = toml::from_str(text).map_err(|e| e.message().chars().take(120).collect::<String>())?;
        let id = v.id.clone();
        v.validate(folder.unwrap_or(&id))
    }

    pub fn validate(mut self, folder: &str) -> Result<Self, String> {
        let v = &mut self;
        if v.api != 1 {
            return Err(format!("API {} · supported: 1", v.api));
        }
        if !valid_id(&v.id) || v.id != folder {
            return Err("Invalid mod ID or folder name".into());
        }
        if v.windows && v.panel != Panel::Native {
            return Err("Window actions require a native panel".into());
        }
        if (v.panel_width.is_some() || v.panel_height.is_some()) && !matches!(v.panel, Panel::Html | Panel::Web) {
            return Err("Custom dimensions require an html or web panel".into());
        }
        if v.panel_width.is_some_and(|w| !(320..=1200).contains(&w)) || v.panel_height.is_some_and(|h| !(220..=900).contains(&h)) {
            return Err("Expected panel_width 320..1200 and panel_height 220..900".into());
        }
        if v.activation == Activation::Hover {
            v.settings.entry("preload".into()).or_insert_with(|| Setting { label: "Load on hover".into(), default: true });
        }
        let label = |s: &str, n| !s.trim().is_empty() && s.chars().count() <= n && !s.chars().any(char::is_control);
        if !label(&v.name, 40)
            || !label(&v.version, 24)
            || v.description.len() > 512
            || v.icon.chars().count() > 3
            || v.settings.len() > 16
            || v.settings.iter().any(|(k, s)| !valid_id(k) || !label(&s.label, 48))
        {
            return Err("Invalid name, version or settings".into());
        }
        if v.interval_ms != 0 && !(500..=3_600_000).contains(&v.interval_ms) {
            return Err("Invalid interval_ms".into());
        }
        if v.helper.as_ref().is_some_and(|s| !s.strip_suffix(".exe").is_some_and(valid_id)) {
            return Err("Expected a file name such as bridge.exe".into());
        }
        if v.panel == Panel::Web {
            if v.domains.is_empty()
                || v.domains.len() > 24
                || v.domains.iter().any(|d| d.len() > 253 || d.split('.').any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')))
                || !v.url.as_deref().is_some_and(|s| s.len() <= 1024 && web_allowed(s, &v.domains))
            {
                return Err("Invalid HTTPS origin".into());
            }
        } else if v.url.is_some() || !v.domains.is_empty() {
            return Err("Only web panels can navigate".into());
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Island};
    const OK: &str = "api=1\nid='clock'\nversion='1'\nname='Clock'\nplacement='right'\n";
    #[test]
    fn custom_dimensions_are_bounded_and_only_for_webviews() {
        let parse = |fields: &str| Manifest::parse(&format!("{OK}{fields}"), "clock");
        let v = parse("panel='html'\npanel_width=320\npanel_height=900").unwrap();
        assert_eq!((v.panel_width, v.panel_height), (Some(320), Some(900)));
        for field in ["panel_width=319", "panel_height=219", "panel_width=1201", "panel_height=901"] {
            assert!(parse(&format!("panel='html'\n{field}")).is_err());
        }
        assert!(parse("panel_width=650").is_err());
        assert!(parse("panel='none'\npanel_height=420").is_err());
    }
    #[test]
    fn checks_package_boundary() {
        assert!(Manifest::parse(OK, "clock").is_ok());
        assert!(Manifest::parse(OK, "other").is_err());
        let m = Manifest::parse(&format!("{OK}activation='hover'\nwindows=true"), "clock").unwrap();
        assert!(m.settings["preload"].default && m.windows);
        assert_eq!(Manifest::parse(OK, "clock").unwrap().activation, Activation::Enable);
        let custom = Manifest::parse(&format!("{OK}activation='hover'\n[settings.preload]\nlabel='Warm up'\ndefault=false"), "clock").unwrap();
        assert!(!custom.settings["preload"].default);
        for line in ["helper='../other.exe'", "helper='C:/cmd.exe'", "interval_ms=1", "panel='web'", "bad=true", "activation='idle'", "panel='html'\nwindows=true"] {
            assert!(Manifest::parse(&format!("{OK}{line}"), "clock").is_err());
        }
        let domains = vec!["music.yandex.ru".to_owned()];
        assert!(web_allowed("https://music.yandex.ru/path", &domains));
        for url in ["http://music.yandex.ru", "https://music.yandex.ru.attacker", "https://music.yandex.ru@host", "file:///local", "https://music.yandex.ru\\@host"] {
            assert!(!web_allowed(url, &domains));
        }
    }
    #[test]
    fn saved_slots_are_not_anonymous_islands() {
        let mut c = Config::parse("[bar]\norder=['apps','pill','status']");
        c.mods.insert("clock".into(), Preference { enabled: true, slot: Some(7), ..Default::default() });
        c.bar.order.insert(1, Island::Mod(7));
        let p = std::env::temp_dir().join(format!("smooth-mod-order-{}.toml", std::process::id()));
        c.save(&p).unwrap();
        let reread = Config::load(&p);
        std::fs::remove_file(p).unwrap();
        assert_eq!(reread.bar.order, [Island::Apps, Island::Pill, Island::Status]);
        assert_eq!(reread.mods["clock"].position, Some(1));
        assert!(reread.mods["clock"].enabled);
    }
}
