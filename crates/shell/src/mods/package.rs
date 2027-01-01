//! Discovery is data-only. Executable packages are re-read before activation.
use smooth_core::mods::{Manifest, Panel};
use smooth_platform::util;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MUSIC: &str = "yandex-music";
pub const SPOTIFY: &str = "layers-spotify";
pub fn is_player(id: &str) -> bool {
    matches!(id, MUSIC | SPOTIFY)
}
pub const MUSIC_SPEC: &str = include_str!("../../../../mods/yandex-music/mod.toml");
const MUSIC_JS: &str = include_str!("../../../../mods/yandex-music/main.js");
const WAVE: &str = include_str!("../../../../mods/yandex-music/wave.js");

pub fn directory() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = std::env::var_os("SMOOTH_TEST_MODS") {
        return dir.into();
    }
    std::env::current_exe().expect("Layers executable").with_file_name("mods")
}
pub fn user_directory() -> PathBuf {
    util::data_dir().join("mods")
}
pub struct Package {
    pub spec: Manifest,
    pub root: PathBuf,
    pub script: String,
    pub html: Option<String>,
    pub digest: String,
}
pub(crate) fn regular(p: &Path, dir: bool) -> Result<(), String> {
    let m = p.symlink_metadata().map_err(|e| format!("{} · {e}", p.file_name().unwrap_or_default().to_string_lossy()))?;
    if m.file_attributes() & 0x400 != 0 || (if dir { !m.is_dir() } else { !m.is_file() }) {
        return Err("Недопустимый путь или ссылка".into());
    }
    Ok(())
}
pub(super) fn bytes(p: &Path, max: u64) -> Result<(Vec<u8>, File), String> {
    regular(p, false)?;
    // Deny writes and replacement while reading and starting the declared image.
    let mut f = OpenOptions::new().read(true).share_mode(1).open(p).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    (&mut f).take(max + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.is_empty() || data.len() as u64 > max {
        return Err("Пустой или слишком большой файл".into());
    }
    Ok((data, f))
}
fn text(p: &Path, max: u64) -> Result<String, String> {
    let s = String::from_utf8(bytes(p, max)?.0).map_err(|_| "Требуется UTF-8")?;
    if s.contains('\0') {
        return Err("NUL".into());
    }
    Ok(s.replace("\r\n", "\n"))
}

pub(super) fn fingerprint(description: &str, script: &str, html: &str, helper: &[u8]) -> String {
    let mut data = format!("{}\0{}\0{}\0", description.replace("\r\n", "\n"), script.replace("\r\n", "\n"), html.replace("\r\n", "\n")).into_bytes();
    data.extend_from_slice(helper);
    util::sha256(&data)
}
impl Package {
    pub fn load(root: &Path) -> Result<Self, String> {
        regular(root, true)?;
        let folder = root.file_name().and_then(|s| s.to_str()).ok_or("ID")?;
        let description = text(&root.join("mod.toml"), 32768)?;
        let spec = Manifest::parse(&description, folder)?;
        let script = text(&root.join("main.js"), 65536)?;
        let html = (spec.panel == Panel::Html).then(|| text(&root.join("index.html"), 512 * 1024)).transpose()?;
        // Never allow an arbitrary package to claim a signed-in profile by ID.
        if spec.id == MUSIC && (description != MUSIC_SPEC.replace("\r\n", "\n") || script != MUSIC_JS.replace("\r\n", "\n") || text(&root.join("wave.js"), 128 * 1024)? != WAVE.replace("\r\n", "\n")) {
            return Err("Изменён пакет Яндекс Музыки. Восстановите файлы из сборки.".into());
        }
        if spec.id == SPOTIFY
            && (description != include_str!("../../../../mods/layers-spotify/mod.toml").replace("\r\n", "\n")
                || script != include_str!("../../../../mods/layers-spotify/main.js").replace("\r\n", "\n"))
        {
            return Err("Изменён пакет Spotifast. Восстановите файлы из сборки.".into());
        }
        let mut helper = Vec::new();
        if let Some(exe) = &spec.helper {
            let bin = root.join("bin");
            regular(&bin, true)?;
            if bin.read_dir().map_err(|e| e.to_string())?.count() != 1 {
                return Err("В bin разрешён один автономный EXE".into());
            }
            helper = bytes(&bin.join(exe), 64 * 1024 * 1024)?.0;
        }
        let digest = fingerprint(&description, &script, html.as_deref().unwrap_or(""), &helper);
        if digest.is_empty() {
            return Err("SHA-256".into());
        }
        Ok(Self { spec, root: root.into(), script, html, digest })
    }
    pub fn helper(&self, grant: &str) -> Result<super::process::Pipe, String> {
        let name = self.spec.helper.as_ref().ok_or("Нет помощника")?;
        let path = self.root.join("bin").join(name);
        let lock = OpenOptions::new().read(true).share_mode(1).open(&path).map_err(|e| e.to_string())?;
        if grant.is_empty() || grant != self.digest || Self::load(&self.root)?.digest != grant {
            return Err("Пакет изменён. Обновите список и подтвердите запуск.".into());
        }
        let result = super::process::Pipe::spawn(Command::new(&path).current_dir(self.root.join("bin")));
        drop(lock);
        result
    }
}

pub(super) fn folder(path: &Path) -> Result<(), String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        std::fs::create_dir(path).map_err(|e| e.to_string())?;
    }
    regular(path, true)
}

// Install only the runtime files of valid packages. Preserve any pre-existing
// third-party directories and never follow a junction in a destination package.
pub fn install(from: &Path, to: &Path) -> Result<(), String> {
    let (packages, errors) = discover(from);
    if packages.is_empty() && errors.is_empty() {
        return Ok(());
    }
    folder(to)?;
    for m in packages {
        let id = m.spec.id.as_str();
        let target = to.join(id);
        if target.exists() && !is_player(id) {
            continue;
        }
        copy_runtime(&m, &target)?;
    }
    Ok(())
}

fn copy_runtime(m: &Package, target: &Path) -> Result<(), String> {
    let id = &m.spec.id;
    folder(target)?;
    let mut files = vec![PathBuf::from("main.js")];
    if m.html.is_some() {
        files.push("index.html".into())
    }
    if id == MUSIC {
        files.push("wave.js".into())
    }
    if id == SPOTIFY && m.root.join("spotifast.exe").exists() {
        files.extend([PathBuf::from("spotifast.exe"), PathBuf::from("LICENSE")]);
    }
    if let Some(exe) = &m.spec.helper {
        folder(&target.join("bin"))?;
        files.push(Path::new("bin").join(exe));
    }
    files.push("mod.toml".into());
    for file in files {
        let path = target.join(&file);
        let tmp = path.with_extension(format!("install-{}", std::process::id()));
        if path.symlink_metadata().is_ok() {
            regular(&path, false)?;
        }
        let (data, _lock) = bytes(&m.root.join(&file), 64 * 1024 * 1024)?;
        use std::io::Write;
        let mut out = File::create_new(&tmp).map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(tmp, path).map_err(|e| e.to_string())?;
    }
    if Package::load(target)?.digest != m.digest {
        return Err(format!("Invalid installed package {id}"));
    }
    Ok(())
}

// Publish only a complete, verified package. Never replace a user's directory.
fn import(m: &Package, to: &Path) -> Result<Package, String> {
    folder(to)?;
    let dest = to.join(&m.spec.id);
    if dest.symlink_metadata().is_ok() {
        return Err("Папка мода уже существует".into());
    }
    let stage = to.with_file_name(format!(".sloy-import-{}-{}", std::process::id(), &m.digest[..12]));
    std::fs::create_dir(&stage).map_err(|e| e.to_string())?;
    let staged = stage.join(&m.spec.id);
    let copied = copy_runtime(m, &staged).and_then(|_| {
        for name in ["LICENSE", "LICENSE.txt", "WebView2-LICENSE.txt", "WebView2-NOTICE.txt"] {
            let src = m.root.join(name);
            if src.is_file() {
                let (data, _lock) = bytes(&src, 1024 * 1024)?;
                std::fs::write(staged.join(name), data).map_err(|e| e.to_string())?;
            }
        }
        std::fs::rename(&staged, &dest).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_dir(&stage);
    copied?;
    Package::load(&dest)
}

/// The application and the profile have independent lifetimes. The shell's
/// signed-in music integration always comes from beside its matching EXE.
pub fn catalog(cfg: &mut smooth_core::config::Config, bundled: &Path, profile: &Path) -> (Vec<Package>, Vec<String>) {
    catalog_except(cfg, bundled, profile, None)
}
pub(super) fn catalog_except(cfg: &mut smooth_core::config::Config, bundled: &Path, profile: &Path, blocked: Option<&String>) -> (Vec<Package>, Vec<String>) {
    let user = profile.join("mods");
    let (builtins, mut errors) = discover(bundled);
    let (local, issues) = discover(&user);
    errors.extend(issues);
    let mut by_id = std::collections::BTreeMap::new();
    for m in local {
        let id = m.spec.id.clone();
        if blocked == Some(&id) {
            continue;
        }
        if is_player(&id) {
            errors.push(format!("{id} · встроенный мод загружается из папки Layers"));
            continue;
        }
        cfg.mods.entry(id.clone()).or_default().in_profile = true;
        by_id.insert(id, m);
    }
    for mut m in builtins {
        let id = m.spec.id.clone();
        if blocked == Some(&id) {
            continue;
        }
        match id.as_str() {
            MUSIC | SPOTIFY => {}
            _ if by_id.contains_key(&id) || cfg.mods.get(&id).is_some_and(|p| p.in_profile) || user.join(&id).symlink_metadata().is_ok() => continue,
            "focus"
                if m.script == include_str!("../../../../mods/focus/main.js").replace("\r\n", "\n")
                    && text(&m.root.join("mod.toml"), 32768).is_ok_and(|s| s == include_str!("../../../../mods/focus/mod.toml").replace("\r\n", "\n")) => {}
            _ => match import(&m, &user) {
                Ok(saved) => {
                    m = saved;
                    cfg.mods.entry(id.clone()).or_default().in_profile = true;
                }
                Err(e) => errors.push(format!("{id} · Не удалось перенести мод в профиль · {e}")),
            },
        }
        by_id.insert(id, m);
    }
    if by_id.len() > 96 {
        errors.push("Максимум 96 модов".into());
        let mut budget = 96 - by_id.keys().filter(|id| is_player(id)).count();
        by_id.retain(|id, _| {
            is_player(id)
                || if budget > 0 {
                    budget -= 1;
                    true
                } else {
                    false
                }
        });
    }
    (by_id.into_values().collect(), errors)
}

pub fn discover(dir: &Path) -> (Vec<Package>, Vec<String>) {
    let mut packages = Vec::new();
    let mut errors = Vec::new();
    if !dir.exists() {
        return (packages, errors);
    }
    if let Err(e) = regular(dir, true) {
        return (packages, vec![e]);
    }
    let entries = match dir.read_dir() {
        Ok(list) => list,
        Err(e) => return (packages, vec![e.to_string()]),
    };
    let mut paths = entries.flatten().map(|d| d.path()).filter(|p| p.is_dir()).take(97).collect::<Vec<_>>();
    paths.sort_unstable();
    if paths.len() > 96 {
        errors.push("Максимум 96 модов".into());
        paths.truncate(96)
    }
    for path in paths {
        match Package::load(&path) {
            Ok(m) => packages.push(m),
            Err(e) => errors.push(format!("{} · {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    (packages, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_keeps_local_content_and_copies_only_runtime_files() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dest = std::env::temp_dir().join(format!("smooth-install-{}", std::process::id()));
        install(&src.join("examples/mods"), &dest).unwrap();
        assert!(Package::load(&dest.join("counter")).unwrap().html.is_some());
        let custom = dest.join("counter/main.js");
        std::fs::write(&custom, "my local changes").unwrap();
        install(&src.join("examples/mods"), &dest).unwrap();
        install(&src.join("mods"), &dest).unwrap();
        assert_eq!(std::fs::read_to_string(custom).unwrap(), "my local changes");
        assert!(Package::load(&dest.join(MUSIC)).is_ok());
        assert!(!dest.join(MUSIC).join("native").exists());
    }
    #[test]
    fn permission_is_invalid_after_changing_the_exe_or_script() {
        let root = std::env::temp_dir().join(format!("mod-grant-test-{}", std::process::id())).join("sensor");
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(root.join("mod.toml"), "api=1\nid='sensor'\nversion='1'\nname='Sensor'\nplacement='right'\nhelper='sensor.exe'\n").unwrap();
        std::fs::write(root.join("main.js"), "function onEvent(e){}").unwrap();
        let image = bin.join("sensor.exe");
        std::fs::write(&image, b"fixture").unwrap();
        let original = Package::load(&root).unwrap();
        for change in ["main.js", "sensor.exe"] {
            if change == "main.js" {
                std::fs::write(root.join("main.js"), "function onEvent(event){}").unwrap();
            } else {
                std::fs::write(root.join("main.js"), "function onEvent(e){}").unwrap();
                std::fs::write(&image, b"changed").unwrap();
            }
            assert_ne!(original.digest, Package::load(&root).unwrap().digest);
            assert!(matches!(original.helper(&original.digest),Err(e) if e.starts_with("Пакет изменён")));
        }
    }
    #[test]
    fn stock_music_assets_match_and_untrusted_copy_is_rejected() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/yandex-music");
        let p = Package::load(&src).unwrap();
        assert_eq!(p.spec.panel, Panel::Web);
        let root = std::env::temp_dir().join(format!("music-mod-test-{}", std::process::id())).join(MUSIC);
        std::fs::create_dir_all(&root).unwrap();
        for file in ["mod.toml", "wave.js"] {
            std::fs::copy(src.join(file), root.join(file)).unwrap();
        }
        std::fs::write(root.join("main.js"), "changed").unwrap();
        assert!(Package::load(&root).is_err());
    }
}
