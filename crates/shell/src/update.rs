//! GitHub releases are complete Layers distributions. A background download only
//! writes the profile cache. Installation happens between two shell processes.
mod bundle;

use crate::jobs::{Link, Msg};
use crate::{guard, win};
use serde::{Deserialize, Serialize};
use smooth_core::config::Config;
use smooth_core::i18n::tr;
use smooth_core::release::{self, Memory, Release, Version, LARGEST};
use smooth_core::store;
use smooth_platform::util::{sha256, thread};
use smooth_platform::web;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

pub enum Answer {
    Newest(Release),
    Nothing,
    Invalid,
    Silence,
}

pub fn memory_file() -> PathBuf {
    crate::app::file("update.json")
}

pub fn look(link: &Link) {
    let link = link.clone();
    thread("update", move || {
        let url = format!("https://api.github.com/repos/{}/releases/latest", release::REPO);
        let answer = match web::get(&url) {
            Ok(text) => release::read(&text).map_or(Answer::Invalid, Answer::Newest),
            Err(e) if web::missing(&e) => Answer::Nothing,
            Err(_) => Answer::Silence,
        };
        link.send(Msg::Release(answer));
    });
}

/// Different portable copies may share the same profile.
fn cache(exe: &Path) -> PathBuf {
    let id = sha256(exe.to_string_lossy().to_lowercase().as_bytes());
    crate::app::file(&format!("update-{id}.json"))
}

#[derive(Default, Deserialize, Serialize)]
struct Pending {
    version: String,
    size: u64,
    sum: String,
}

impl Pending {
    fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if self.size == bytes.len() as u64 && (1..=LARGEST).contains(&self.size) && self.sum.len() == 64 && sha256(bytes) == self.sum {
            Ok(())
        } else {
            Err(tr("What arrived is not what was published").into())
        }
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        fs::File::open(path.with_extension("zip")).map_err(|e| e.to_string())?.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        self.verify(&bytes)?;
        Ok(bytes)
    }
}

fn discard(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_extension("zip"));
}

pub fn fetch(link: &Link, r: Release, automatic: bool) {
    let link = link.clone();
    thread("update", move || {
        let done = download(&link, &r, automatic);
        link.send(Msg::Updated(done, automatic));
    });
}

fn download(link: &Link, r: &Release, automatic: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = cache(&exe);
    let pending = Pending { version: r.version.to_string(), size: r.size, sum: r.sum.clone() };
    let bytes = if let Ok(bytes) = pending.read(&path) {
        bytes
    } else {
        let mut told = 0;
        let bytes = web::fetch(&r.url, r.size as usize, |n| {
            let percent = (n as u64 * 100 / r.size).min(100);
            if percent >= told + 2 {
                told = percent;
                link.send(Msg::Fetched(percent as f32 / 100.0));
            }
        })
        .map_err(|e| e.message())?;
        pending.verify(&bytes)?;
        bytes
    };
    // Publish the marker last. A partial download can never trigger installation.
    if automatic {
        store::write_atomic(&path.with_extension("zip"), &bytes).map_err(|e| e.to_string())?;
        store::save(&path, &pending).map_err(|e| e.to_string())?;
    } else {
        prepare(&exe, &bytes, r.version)?;
    }
    Ok(())
}

pub fn cancel() {
    if let Ok(exe) = std::env::current_exe() {
        discard(&cache(&exe));
    }
}

/// Only a normal launch, after acquiring the profile's instance lock, can
/// consume a pending update. A second launch just opens the existing shell.
pub fn on_start(trial: bool, setup: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let path = cache(&exe);
    if !path.is_file() {
        return false;
    }
    let pending: Pending = store::load(&path);
    let Some(version) = Version::parse(&pending.version) else {
        discard(&path);
        return false;
    };
    if version <= Version::own() || !Config::load(&crate::app::file("config.toml")).general.auto_update {
        discard(&path);
        return false;
    }
    let result = pending.read(&path).and_then(|bytes| prepare(&exe, &bytes, version)).and_then(|()| launch(&exe, version, trial, setup));
    if result.is_err() {
        discard(&path);
        failed(version);
    }
    result.is_ok()
}

fn prepare(exe: &Path, bytes: &[u8], version: Version) -> Result<(), String> {
    if exe.file_name().is_none_or(|name| !name.eq_ignore_ascii_case("layers.exe")) {
        return Err(tr("The update requires layers.exe").into());
    }
    let work = bundle::work(exe);
    bundle::clean(&work);
    fs::create_dir(&work).map_err(|e| e.to_string())?;
    let result = bundle::prepare(exe, &work, bytes, version);
    if result.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    result
}

pub fn restart(version: Version, trial: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    launch(&exe, version, trial, false)
}

fn launch(exe: &Path, version: Version, trial: bool, setup: bool) -> Result<(), String> {
    let work = bundle::work(exe);
    let mut helper = Command::new(work.join("helper.exe"));
    helper.args(["--handover", &std::process::id().to_string(), &version.to_string()]);
    helper.args(trial.then_some("--try")).args(setup.then_some("--setup"));
    helper.creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0);
    helper.spawn().map(drop).map_err(|e| {
        let _ = fs::remove_dir_all(work);
        e.to_string()
    })?;
    discard(&cache(exe));
    Ok(())
}

fn failed(version: Version) {
    let mut m: Memory = store::load(&memory_file());
    m.failed = version.to_string();
    let _ = store::save(&memory_file(), &m);
}

fn wait(p: &mut Child, time: Duration) -> Option<bool> {
    let since = Instant::now();
    loop {
        if let Ok(Some(status)) = p.try_wait() {
            return Some(status.success());
        }
        if since.elapsed() >= time {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn start(exe: &Path, args: &[String]) -> std::io::Result<Child> {
    Command::new(exe).args(args).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn()
}

/// The helper is a copy of the old shell with its own loader. Its only
/// possible destination is the installation containing the working directory.
pub fn hand_over(pid: u32, version: &str, args: &[String]) {
    let Ok(me) = std::env::current_exe() else { return };
    let Some(work) = me.parent() else { return };
    let Some(dir) = work.parent() else { return };
    let exe = dir.join("layers.exe");
    let Some(version) = Version::parse(version) else { return };
    if me != bundle::work(&exe).join("helper.exe") || pid == 0 || version <= Version::own() || !args.iter().all(|arg| matches!(arg.as_str(), "--try" | "--setup")) {
        return;
    }
    if !guard::ended(pid, Duration::from_secs(30)) {
        return;
    }
    let mut swap = bundle::Swap::new(dir, work);
    let ok = swap.install().is_ok()
        && start(&exe, args).is_ok_and(|mut child| {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                if let Ok(Some(status)) = child.try_wait() {
                    return status.success();
                }
                if win::there(child.id()) {
                    return true;
                }
                if Instant::now() >= until {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    if !ok {
        failed(version);
        if swap.restore().is_err() {
            return;
        }
    }
    // Only completed transactions can be cleaned. Keep backups if restoration
    // itself fails, so a locked file cannot destroy the previous installation.
    let _ = fs::write(work.join("done"), b"");
    if !ok {
        let _ = start(&exe, args);
    }
}

pub fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        bundle::clean(&bundle::work(&exe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_archive_is_rejected_even_with_the_original_size() {
        let bytes = b"original";
        let mut pending = Pending { version: "1.0.0".into(), size: bytes.len() as u64, sum: sha256(bytes) };
        assert!(pending.verify(bytes).is_ok());
        assert!(pending.verify(b"modified").is_err());
        pending.size += 1;
        assert!(pending.verify(bytes).is_err());
    }
}
