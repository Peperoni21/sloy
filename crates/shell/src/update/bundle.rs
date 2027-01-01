use crate::mods::package;
use smooth_core::i18n::tr;
use smooth_core::release::Version;
use std::fs;
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

// Keep the executable last. Files belonging to other mods, including user
// files inside a bundled mod, are outside the transaction.
const LOADER: &str = "WebView2Loader.dll";
const FILES: &[&str] = &[
    "mods/focus/mod.toml",
    "mods/focus/main.js",
    "mods/yandex-music/mod.toml",
    "mods/yandex-music/main.js",
    "mods/yandex-music/wave.js",
    "mods/layers-spotify/mod.toml",
    "mods/layers-spotify/main.js",
    "mods/layers-spotify/spotifast.exe",
    "mods/layers-spotify/LICENSE",
    LOADER,
    "layers.exe",
];

pub fn work(exe: &Path) -> PathBuf {
    exe.with_file_name("sloy.update")
}

/// Remove only files the updater owns. A completed handover may still have
/// its helper open, so leave the marker for another cleanup attempt then.
pub fn clean(work: &Path) {
    let done = work.join("done");
    if !done.is_file() || package::regular(work, true).is_err() {
        return;
    }
    for folder in ["backup", "next"] {
        let root = work.join(folder);
        for name in FILES {
            let path = root.join(name);
            if path.parent().unwrap().ancestors().take_while(|p| *p != work).all(|p| package::regular(p, true).is_ok()) {
                let _ = fs::remove_file(path);
            }
        }
        for sub in ["mods/focus", "mods/yandex-music", "mods/layers-spotify", "mods", ""] {
            let dir = root.join(sub);
            if dir.ancestors().take_while(|p| *p != work).all(|p| package::regular(p, true).is_ok()) {
                let _ = fs::remove_dir(dir);
            }
        }
    }
    let _ = fs::remove_file(work.join("helper.exe"));
    let _ = fs::remove_file(work.join(LOADER));
    if !work.join("helper.exe").exists() && !work.join(LOADER).exists() {
        let _ = fs::remove_file(done);
        let _ = fs::remove_dir(work);
    }
}

fn unpack(next: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut system = [0u16; 512];
    let length = unsafe { GetSystemDirectoryW(Some(&mut system)) } as usize;
    if length == 0 || length >= system.len() {
        return Err(io::Error::last_os_error().to_string());
    }
    let powershell = PathBuf::from(String::from_utf16_lossy(&system[..length])).join(r"WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("unpack.ps1")])
        .env("SLOY_UPDATE_DIR", next)
        .env("SLOY_UPDATE_FILES", FILES.join("|"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = child.stdin.take().unwrap().write_all(bytes);
    let status = child.wait().map_err(|e| e.to_string())?;
    if sent.is_err() || !status.success() {
        return Err(tr("The Layers archive is incomplete or damaged").into());
    }
    Ok(())
}

fn check(exe: &Path, arg: &str) -> Option<String> {
    let mut child = Command::new(exe).arg(arg).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let result = super::wait(&mut child, Duration::from_secs(20));
    if result.is_none() {
        let _ = child.kill();
    }
    let out = child.wait_with_output().ok()?;
    result.filter(|ok| *ok).map(|_| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn prepare(exe: &Path, work: &Path, bytes: &[u8], version: Version) -> Result<(), String> {
    let next = work.join("next");
    unpack(&next, bytes)?;
    let candidate = next.join("layers.exe");
    // Run the candidate's own checks. Its embedded Yandex Music files may
    // legitimately differ from the files embedded in the running shell.
    if check(&candidate, "--version").as_deref() != Some(&format!("{} {version}", smooth_core::APP)) || check(&candidate, "--check-mods").is_none() {
        return Err(tr("The new version does not start on this computer").into());
    }
    fs::copy(exe, work.join("helper.exe")).map_err(|e| e.to_string())?;
    let loader = exe.with_file_name(LOADER);
    if loader.is_file() {
        fs::copy(loader, work.join(LOADER)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub struct Swap<'a> {
    dir: &'a Path,
    next: PathBuf,
    backup: PathBuf,
    changed: Vec<&'static str>,
}

impl<'a> Swap<'a> {
    pub fn new(dir: &'a Path, work: &Path) -> Self {
        Self { dir, next: work.join("next"), backup: work.join("backup"), changed: Vec::new() }
    }

    pub fn install(&mut self) -> io::Result<()> {
        // Check all destinations before touching the first file. In particular
        // a junction under mods must never redirect an update outside Layers.
        for name in FILES {
            let path = self.dir.join(name);
            for parent in path.ancestors().take_while(|p| *p != self.dir) {
                if parent.try_exists()? {
                    package::regular(parent, parent != path).map_err(io::Error::other)?;
                }
            }
            if *name != LOADER && !self.next.join(name).is_file() {
                return Err(io::Error::new(io::ErrorKind::NotFound, *name));
            }
        }
        for &name in FILES {
            let target = self.dir.join(name);
            let source = self.next.join(name);
            let old = self.backup.join(name);
            if target.try_exists()? {
                fs::create_dir_all(old.parent().unwrap())?;
                fs::rename(&target, &old)?;
            }
            self.changed.push(name);
            if source.try_exists()? {
                fs::create_dir_all(target.parent().unwrap())?;
                fs::rename(source, target)?;
            }
        }
        Ok(())
    }

    pub fn restore(&mut self) -> io::Result<()> {
        while let Some(&name) = self.changed.last() {
            let target = self.dir.join(name);
            let old = self.backup.join(name);
            if target.try_exists()? {
                fs::remove_file(&target)?;
            }
            if old.try_exists()? {
                fs::rename(old, target)?;
            }
            self.changed.pop();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_and_rollback_preserve_local_files() {
        let dir = std::env::temp_dir().join(format!("sloy-swap-{}", std::process::id()));
        let work = work(&dir.join("layers.exe"));
        let mut swap = Swap::new(&dir, &work);
        for &name in FILES {
            for (root, content) in [(&dir, "old"), (&swap.next, "new")] {
                let path = root.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
        }
        let local = dir.join("mods/local/main.js");
        fs::create_dir_all(local.parent().unwrap()).unwrap();
        fs::write(&local, "custom").unwrap();
        fs::remove_file(swap.next.join(LOADER)).unwrap();
        swap.install().unwrap();
        assert!(!dir.join(LOADER).exists());
        assert_eq!(fs::read_to_string(&local).unwrap(), "custom");
        for &name in FILES.iter().filter(|&&name| name != LOADER) {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "new");
        }
        swap.restore().unwrap();
        for &name in FILES {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "old");
        }
        assert_eq!(fs::read_to_string(local).unwrap(), "custom");
        fs::remove_dir_all(dir).unwrap();
    }
}
