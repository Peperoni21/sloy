//! Local rollback tool. Build after the release using rustc --edition 2021 -O.
use std::io::{self, Error, Result};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::copy(from, to)?;
    if fs::read(from)? != fs::read(to)? {
        return Err(Error::other("Copy verification failed"));
    }
    Ok(())
}

fn rollback() -> Result<()> {
    let own = env::current_exe()?;
    let root = own.parent().unwrap();
    let backup = root.join("pre-liquid-backup");
    let app = root.join("Smooth-Music");
    let exe = app.join("smooth.exe");
    let zip = "Smooth-Music-x64.zip";
    let profile = Path::new(&env::var_os("LOCALAPPDATA").ok_or_else(|| Error::other("Missing LOCALAPPDATA"))?).join("Smooth");
    let files = ["config.toml", "update.json"];
    if fs::read(&exe)? != include_bytes!("../target/release/smooth.exe").as_slice()
        || fs::read(backup.join("Smooth-Music/smooth.exe"))? != include_bytes!("../out/pre-liquid-backup/Smooth-Music/smooth.exe").as_slice()
    {
        return Err(Error::other("Unexpected release or backup. No changes made."));
    }
    let save = root.join(format!("before-rollback-{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()));
    fs::create_dir(&save)?;
    let ready = save.join("ready");
    fs::create_dir(&ready)?;
    for item in ["LICENSE", "smooth.exe", "WebView2Loader.dll", "source.zip", "YANDEX-MUSIC.md"] {
        copy(&backup.join("Smooth-Music").join(item), &ready.join(item))?;
    }
    copy(&root.join(zip), &save.join(zip))?;
    for path in [backup.join(zip), backup.join("profile/config.toml"), backup.join("profile/update.json")] {
        if fs::metadata(path)?.len() == 0 {
            return Err(Error::other("Incomplete backup"));
        }
    }
    if !Command::new(&exe).env("SMOOTH_HOME", &profile).arg("--quit").status()?.success() {
        return Err(Error::other("Close Smooth first"));
    }
    for file in files {
        copy(&profile.join(file), &save.join(file))?;
    }
    let recent = save.join("Smooth-Music");
    fs::rename(&app, &recent)?;
    let restore = || -> Result<()> {
        copy(&backup.join(zip), &root.join(zip))?;
        for file in files {
            copy(&backup.join("profile").join(file), &profile.join(file))?;
        }
        fs::rename(&ready, &app)
    };
    if let Err(e) = restore() {
        fs::rename(&recent, &app)?;
        copy(&save.join(zip), &root.join(zip))?;
        for file in files {
            copy(&save.join(file), &profile.join(file))?;
        }
        return Err(e);
    }
    println!("Restored Smooth 0.4.1. Previous release saved in {}", save.display());
    if !env::args().any(|a| a == "--no-launch") {
        Command::new(exe).env("SMOOTH_HOME", profile).current_dir(app).spawn()?;
    }
    Ok(())
}

fn main() {
    if let Err(e) = rollback() {
        eprintln!("Rollback failed: {e}. Press Enter to close.");
        let _ = io::stdin().read_line(&mut String::new());
        std::process::exit(1);
    }
}
