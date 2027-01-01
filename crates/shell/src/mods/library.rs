//! A preview is inert data. Only an explicit install publishes a complete folder.
use super::{
    gallery,
    package::{self, Package},
};
use serde::{Deserialize, Serialize};
use smooth_core::{
    config::Config,
    mods::{valid_id, Manifest, Panel},
    store,
};
use smooth_platform::util;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, String>;
pub type Files = BTreeMap<String, Vec<u8>>;
pub const CONFLICT: &str = "Local changes. Open the mods folder to review the files.";
pub fn allowed(id: &str) -> bool {
    valid_id(id) && !matches!(id, "focus" | "deepl" | package::MUSIC | package::SPOTIFY)
}
pub fn limit(spec: &Manifest, name: &str) -> Option<u64> {
    match name {
        "mod.toml" => Some(32768),
        "main.js" => Some(65536),
        "index.html" if spec.panel == Panel::Html => Some(512 * 1024),
        "LICENSE" | "LICENSE.txt" | "WebView2-LICENSE.txt" | "WebView2-NOTICE.txt" => Some(1024 * 1024),
        _ if name.strip_prefix("bin/").is_some_and(|x| Some(x) == spec.helper.as_deref()) => Some(64 * 1024 * 1024),
        _ => None,
    }
}
fn err(e: impl ToString) -> String {
    e.to_string()
}
fn absent(path: &Path) -> bool {
    matches!(path.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: String,
    pub version: String,
    pub digest: String,
    pub origin: String,
    pub files: BTreeMap<String, (u64, String)>,
}
impl Record {
    /// Permissions use the normalised runtime fingerprint. Documentation is
    /// outside that fingerprint, but a change to it is still a new package.
    pub fn same_content(&self, other: &Self) -> bool {
        let docs = |name: &str| !matches!(name, "mod.toml" | "main.js" | "index.html");
        self.id == other.id && self.digest == other.digest && self.files.iter().filter(|(k, _)| docs(k)).eq(other.files.iter().filter(|(k, _)| docs(k)))
    }
    fn read(root: &Path, origin: &str) -> Result<Self> {
        let p = Package::load(root)?;
        let mut files = BTreeMap::new();
        let mut names = vec![];
        for item in root.read_dir().map_err(err)? {
            let item = item.map_err(err)?;
            let name = item.file_name().into_string().map_err(|_| CONFLICT)?;
            if name == "bin" && p.spec.helper.is_some() {
                package::regular(&item.path(), true)?;
                for child in item.path().read_dir().map_err(err)? {
                    names.push(format!("bin/{}", child.map_err(err)?.file_name().to_str().ok_or(CONFLICT)?));
                }
            } else {
                names.push(name)
            }
        }
        for name in names {
            let bytes = owned_bytes(&root.join(&name), limit(&p.spec, &name).ok_or(CONFLICT)?)?;
            let hash = util::sha256(&bytes);
            if hash.is_empty() {
                return Err("SHA-256".into());
            }
            files.insert(name, (bytes.len() as u64, hash));
        }
        Ok(Self { id: p.spec.id, version: p.spec.version, digest: p.digest, origin: origin.into(), files })
    }
    pub fn verify(&self, path: &Path) -> Result<()> {
        if !allowed(&self.id) || Self::read(path, &self.origin).as_ref() != Ok(self) {
            return Err(CONFLICT.into());
        }
        Ok(())
    }
}
fn owned_bytes(path: &Path, max: u64) -> Result<Vec<u8>> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    };
    let (data, file) = package::bytes(path, max)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(err)?;
    if info.nNumberOfLinks != 1 {
        return Err(CONFLICT.into());
    }
    Ok(data)
}
pub struct Candidate {
    pub spec: Manifest,
    pub record: Record,
    pub archive_hash: String,
    files: Files,
}
impl Candidate {
    pub fn gallery(o: &gallery::Offer) -> Result<Self> {
        let files = o.files.iter().map(|(n, s)| (n.to_string(), s.as_bytes().to_vec())).collect();
        let value = Self::prepare(o.spec.clone(), files, "gallery")?;
        if value.record.digest != o.digest {
            return Err(CONFLICT.into());
        }
        Ok(value)
    }
    pub fn prepare(spec: Manifest, files: Files, origin: &str) -> Result<Self> {
        if !allowed(&spec.id) {
            return Err("Reserved mod ID".into());
        }
        let temp = stage_dir(&std::env::temp_dir())?;
        let root = temp.join(&spec.id);
        let result = write_files(&root, &spec, &files).and_then(|_| Record::read(&root, origin));
        // Never recursively delete a folder with unknown content.
        for name in files.keys().filter(|n| limit(&spec, n).is_some()) {
            if package::regular(&root, true).is_ok() && (!name.starts_with("bin/") || package::regular(&root.join("bin"), true).is_ok()) {
                let _ = fs::remove_file(root.join(name));
            }
        }
        let _ = fs::remove_dir(root.join("bin"));
        let _ = fs::remove_dir(root);
        let _ = fs::remove_dir(temp);
        Ok(Self { spec, record: result?, files, archive_hash: String::new() })
    }
}
pub(super) fn stage_dir(base: &Path) -> Result<PathBuf> {
    let root = base.join(format!("layers-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos()));
    fs::create_dir(&root).map_err(err)?;
    package::regular(&root, true)?;
    Ok(root)
}
fn write_files(root: &Path, spec: &Manifest, files: &Files) -> Result<()> {
    if !allowed(&spec.id) {
        return Err(CONFLICT.into());
    }
    fs::create_dir(root).map_err(err)?;
    package::regular(root, true)?;
    if spec.helper.is_some() {
        package::folder(&root.join("bin"))?
    }
    for (name, data) in files {
        if data.is_empty() || data.len() as u64 > limit(spec, name).ok_or(CONFLICT)? {
            return Err(CONFLICT.into());
        }
        let mut f = File::create_new(root.join(name)).map_err(err)?;
        f.write_all(data).map_err(err)?;
        f.sync_all().map_err(err)?;
    }
    Ok(())
}
const HEADER: &[u8] = b"Layers ModLibrary 1";
fn service(profile: &Path, create: bool) -> Result<PathBuf> {
    package::regular(profile, true)?;
    let base = profile.join("ModLibrary");
    let marker = base.join("schema");
    if absent(&base) && create {
        fs::create_dir(&base).map_err(err)?;
        package::regular(&base, true)?;
        File::create_new(&marker)
            .and_then(|mut f| {
                f.write_all(HEADER)?;
                f.sync_all()
            })
            .map_err(err)?;
    }
    package::regular(&base, true)?;
    if package::bytes(&marker, 64)?.0 != HEADER {
        return Err(CONFLICT.into());
    }
    Ok(base)
}
use smooth_core::mods::Preference;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct History {
    pub current: Option<Record>,
    pub backup: Option<Snapshot>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub record: Record,
    folder: String,
    options: BTreeMap<String, bool>,
    pub permissions: Vec<String>,
}
pub fn rights(s: &Manifest) -> Vec<String> {
    let mut out = vec![];
    if s.media {
        out.push("media".into())
    }
    if s.windows {
        out.push("windows".into())
    }
    if let Some(exe) = &s.helper {
        out.push(format!("bin/{exe}"))
    }
    if s.panel == Panel::Web {
        out.extend(s.domains.iter().cloned());
        out.extend(s.url.clone());
    }
    out
}
impl Snapshot {
    fn path(&self, base: &Path, id: &str) -> Result<PathBuf> {
        if self.record.id != id || !allowed(id) || !self.folder.strip_prefix("layers-").is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit() || b == b'-')) {
            return Err(CONFLICT.into());
        }
        let dir = base.join(&self.folder);
        if !absent(&dir) {
            package::regular(&dir, true)?
        }
        Ok(dir.join(id))
    }
    fn discard(&self, base: &Path, id: &str) -> Result<()> {
        let path = self.path(base, id)?;
        let retired = path.with_file_name(".retiring");
        if !absent(&path) {
            self.record.verify(&path)?;
            if !absent(&retired) {
                return Err(CONFLICT.into());
            }
            fs::rename(&path, &retired).map_err(err)?;
        }
        // A restart may find only part of the retired set. Keep the manifest
        // until last so even a resumed cleanup validates every path and byte.
        if !absent(&retired) {
            package::regular(&retired, true)?;
            let manifest = retired.join("mod.toml");
            if !absent(&manifest) {
                let data = owned_bytes(&manifest, 32768)?;
                if self.record.files.get("mod.toml") != Some(&(data.len() as u64, util::sha256(&data))) {
                    return Err(CONFLICT.into());
                }
                let spec = Manifest::parse(std::str::from_utf8(&data).map_err(err)?, id)?;
                if !absent(&retired.join("bin")) {
                    package::regular(&retired.join("bin"), true)?;
                }
                for (name, expected) in &self.record.files {
                    let max = limit(&spec, name).ok_or(CONFLICT)?;
                    let file = retired.join(name);
                    if name != "mod.toml" && !absent(&file) {
                        let data = owned_bytes(&file, max)?;
                        if &(data.len() as u64, util::sha256(&data)) != expected {
                            return Err(CONFLICT.into());
                        }
                        fs::remove_file(file).map_err(err)?;
                    }
                }
                if !absent(&retired.join("bin")) {
                    fs::remove_dir(retired.join("bin")).map_err(err)?
                }
                fs::remove_file(manifest).map_err(err)?;
            }
            fs::remove_dir(&retired).map_err(err)?;
        }
        let _ = fs::remove_dir(base.join(&self.folder));
        Ok(())
    }
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&package::bytes(path, 256 * 1024)?.0).map_err(err)
}
fn save<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    if !absent(path) {
        package::regular(path, false)?
    }
    let temp = stage_dir(path.parent().ok_or(CONFLICT)?)?;
    let file = temp.join("data.json");
    store::save(&file, v).map_err(err)?;
    fs::rename(file, path).map_err(err)?;
    let _ = fs::remove_dir(temp);
    Ok(())
}
fn history(base: &Path, id: &str) -> Result<History> {
    if !allowed(id) {
        return Err(CONFLICT.into());
    }
    let path = base.join(format!("{id}.json"));
    if absent(&path) {
        return Ok(History::default());
    }
    let h: History = read_json(&path)?;
    if h.current.as_ref().is_some_and(|r| r.id != id) {
        return Err(CONFLICT.into());
    }
    if let Some(b) = &h.backup {
        b.path(base, id)?;
    }
    Ok(h)
}
pub fn inventory(profile: &Path) -> Result<BTreeMap<String, History>> {
    let mut result = BTreeMap::new();
    if absent(&profile.join("ModLibrary")) {
        return Ok(result);
    }
    let base = service(profile, false)?;
    for entry in base.read_dir().map_err(err)? {
        let entry = entry.map_err(err)?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")).filter(|id| allowed(id)) else { continue };
        let h = history(&base, id)?;
        if h.current.is_some() || h.backup.is_some() {
            result.insert(id.into(), h);
        }
    }
    Ok(result)
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Op {
    Install,
    Replace,
    Remove,
    Return,
    Purge,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema: u32,
    id: String,
    op: Op,
    phase: u8,
    before: History,
    after: History,
    incoming: Option<Snapshot>,
    old: Preference,
    new: Preference,
}
const JOURNAL: &str = "pending.operation";
fn lock(base: &Path) -> Result<File> {
    let f = File::options().read(true).write(true).open(base.join("schema")).map_err(err)?;
    f.try_lock().map_err(err)?;
    Ok(f)
}
pub struct Transaction {
    base: PathBuf,
    _guard: File,
    j: Journal,
    #[cfg(test)]
    fail: u8,
}
fn disabled(mut p: Preference) -> Preference {
    p.grant.clear();
    p.enabled = false;
    p.in_profile = true;
    p
}
pub fn begin(profile: &Path, cfg: &Config, id: &str, expected: &History, op: Op, candidate: Option<&Candidate>, count: usize) -> Result<Transaction> {
    if !allowed(id) {
        return Err(CONFLICT.into());
    }
    if absent(profile) {
        fs::create_dir_all(profile).map_err(err)?
    }
    let base = service(profile, true)?;
    let guard = lock(&base)?;
    let before = history(&base, id)?;
    if &before != expected || !absent(&base.join(JOURNAL)) {
        return Err(CONFLICT.into());
    }
    let dir = profile.join("mods");
    package::folder(&dir)?;
    let dest = dir.join(id);
    if let Some(active) = &before.current {
        active.verify(&dest)?;
        if op == Op::Install {
            return Err(CONFLICT.into());
        }
    } else {
        if !absent(&dest) || matches!(op, Op::Replace | Op::Remove) {
            return Err(CONFLICT.into());
        }
        if op != Op::Purge {
            if count >= 96 {
                return Err(smooth_core::i18n::tr("Maximum of 96 mods").into());
            }
            // A manual package may have appeared since the last scan. Count
            // distinct folders including the ones loaded beside the EXE.
            let mut ids = std::collections::BTreeSet::new();
            for root in [&dir, &package::directory()] {
                if absent(root) {
                    continue;
                }
                for entry in root.read_dir().map_err(err)? {
                    let entry = entry.map_err(err)?;
                    if entry.file_type().map_err(err)?.is_dir() {
                        ids.insert(entry.file_name().to_string_lossy().to_ascii_lowercase());
                    }
                    if ids.len() >= 96 {
                        return Err(smooth_core::i18n::tr("Maximum of 96 mods").into());
                    }
                }
            }
        }
    }
    if let Some(b) = &before.backup {
        b.record.verify(&b.path(&base, id)?)?
    }
    let old = disabled(cfg.mods.get(id).cloned().unwrap_or_default());
    let mut new = old.clone();
    let mut after = History::default();
    let incoming = match op {
        Op::Install | Op::Replace => {
            let c = candidate.filter(|c| c.spec.id == id).ok_or(CONFLICT)?;
            let temp = stage_dir(&base)?;
            let staged = temp.join(id);
            write_files(&staged, &c.spec, &c.files)?;
            c.record.verify(&staged)?;
            new.options.retain(|key, _| c.spec.settings.contains_key(key));
            Some(Snapshot { record: c.record.clone(), folder: temp.file_name().unwrap().to_string_lossy().into(), options: new.options.clone(), permissions: rights(&c.spec) })
        }
        Op::Return => {
            let snap = before.backup.clone().ok_or(CONFLICT)?;
            new.options.clone_from(&snap.options);
            Some(snap)
        }
        Op::Remove => None,
        Op::Purge => {
            if before.backup.is_none() {
                return Err(CONFLICT.into());
            }
            after.current = before.current.clone();
            None
        }
    };
    if op != Op::Purge {
        after.current = incoming.as_ref().map(|x| x.record.clone());
        if let Some(r) = &before.current {
            let folder = stage_dir(&base)?.file_name().unwrap().to_string_lossy().into();
            after.backup = Some(Snapshot { record: r.clone(), folder, options: old.options.clone(), permissions: rights(&Package::load(&dest)?.spec) });
        }
    }
    let j = Journal { schema: 1, id: id.into(), op, phase: 0, before, after, incoming, old, new };
    save(&base.join(JOURNAL), &j)?;
    Ok(Transaction {
        base,
        _guard: guard,
        j,
        #[cfg(test)]
        fail: 0,
    })
}
fn set_pref(profile: &Path, cfg: &mut Config, id: &str, p: &Preference) -> Result<()> {
    let mut next = disabled(p.clone());
    if let Some(old) = cfg.mods.get(id) {
        next.slot = old.slot
    }
    cfg.mods.insert(id.into(), next);
    cfg.save(&profile.join("config.toml")).map_err(err)
}
fn relocate(r: &Record, from: &Path, to: &Path) -> Result<()> {
    if !absent(to) {
        return Err(CONFLICT.into());
    }
    r.verify(from)?;
    fs::rename(from, to).map_err(err)?;
    r.verify(to)
}
impl Transaction {
    fn phase(&mut self, n: u8) -> Result<()> {
        self.j.phase = n;
        save(&self.base.join(JOURNAL), &self.j)?;
        #[cfg(test)]
        if self.fail == n {
            return Err("interrupted".into());
        }
        Ok(())
    }
    fn publish(&mut self, cfg: &mut Config) -> Result<()> {
        let profile = self.base.parent().unwrap().to_owned();
        let dest = profile.join("mods").join(&self.j.id);
        if self.j.op != Op::Purge {
            set_pref(&profile, cfg, &self.j.id, &self.j.new)?;
            self.phase(1)?;
            if let Some(b) = &self.j.after.backup {
                relocate(&b.record, &dest, &b.path(&self.base, &self.j.id)?)?
            }
            self.phase(2)?;
            if let Some(i) = &self.j.incoming {
                relocate(&i.record, &i.path(&self.base, &self.j.id)?, &dest)?
            }
            self.phase(3)?;
        }
        save(&self.base.join(format!("{}.json", self.j.id)), &self.j.after)?;
        self.phase(4)
    }
    pub fn commit(mut self, cfg: &mut Config) -> Result<()> {
        let result = self.publish(cfg);
        #[cfg(test)]
        if self.fail != 0 {
            return result;
        }
        // Recovery uses the last durably recorded phase even on write failure.
        let disk: Journal = read_json(&self.base.join(JOURNAL))?;
        finish(&self.base, cfg, &disk, false)?;
        result
    }
}
fn finish(base: &Path, cfg: &mut Config, j: &Journal, restarting: bool) -> Result<()> {
    if j.schema != 1 || j.phase > 4 || !allowed(&j.id) {
        return Err(CONFLICT.into());
    }
    let id = &j.id;
    let profile = base.parent().ok_or(CONFLICT)?;
    let dir = profile.join("mods");
    package::regular(&dir, true)?;
    let live = dir.join(id);
    let saved = history(base, id)?;
    if saved != j.before && saved != j.after {
        return Err(CONFLICT.into());
    }
    for record in [j.before.current.as_ref(), j.after.current.as_ref()].into_iter().flatten() {
        if record.id != *id {
            return Err(CONFLICT.into());
        }
    }
    let done = j.phase == 4;
    let target = if done { &j.after } else { &j.before };
    if j.op != Op::Purge {
        if j.after.backup.as_ref().map(|b| &b.record) != j.before.current.as_ref() || j.incoming.as_ref().map(|b| &b.record) != j.after.current.as_ref() {
            return Err(CONFLICT.into());
        }
        if !done {
            if let Some(i) = &j.incoming {
                let src = i.path(base, id)?;
                if absent(&src) && !absent(&live) && i.record.verify(&live).is_ok() {
                    relocate(&i.record, &live, &src)?
                }
            }
            if let Some(b) = &j.after.backup {
                let path = b.path(base, id)?;
                if !absent(&path) {
                    relocate(&b.record, &path, &live)?
                }
                let _ = fs::remove_dir(base.join(&b.folder));
            }
        }
        if let Some(r) = &target.current {
            r.verify(&live)?
        } else if !absent(&live) {
            return Err(CONFLICT.into());
        }
        if restarting || !done {
            set_pref(profile, cfg, id, if done { &j.new } else { &j.old })?
        }
    }
    if let Some(b) = &target.backup {
        b.record.verify(&b.path(base, id)?)?
    }
    if saved != *target {
        save(&base.join(format!("{id}.json")), target)?
    }
    let discard = if done && j.op != Op::Return {
        j.before.backup.as_ref()
    } else if !done && matches!(j.op, Op::Install | Op::Replace) {
        j.incoming.as_ref()
    } else {
        None
    };
    if let Some(b) = discard {
        if target.backup.as_ref().is_some_and(|x| x.folder == b.folder) {
            return Err(CONFLICT.into());
        }
        b.discard(base, id)?;
    }
    if done {
        if let Some(i) = &j.incoming {
            let path = i.path(base, id)?;
            let _ = fs::remove_dir(path.parent().unwrap());
        }
    }
    fs::remove_file(base.join(JOURNAL)).map_err(err)
}
pub fn recover(profile: &Path, cfg: &mut Config) -> Result<()> {
    if absent(&profile.join("ModLibrary")) {
        return Ok(());
    }
    let base = service(profile, false)?;
    let _guard = lock(&base)?;
    let path = base.join(JOURNAL);
    if absent(&path) {
        return Ok(());
    }
    let j: Journal = read_json(&path)?;
    finish(&base, cfg, &j, true)
}
pub fn blocked_id(profile: &Path) -> Option<String> {
    let path = service(profile, false).ok()?.join(JOURNAL);
    let j: Journal = read_json(&path).ok()?;
    (j.schema == 1 && allowed(&j.id)).then_some(j.id)
}
#[cfg(test)]
pub fn install(profile: &Path, cfg: &mut Config, c: &Candidate, count: usize) -> Result<()> {
    begin(profile, cfg, &c.spec.id, &History::default(), Op::Install, Some(c), count)?.commit(cfg)
}
/// Inert fixtures for the offscreen renderer. No temporary files or profile.
pub fn preview(o: &gallery::Offer, update: bool) -> (History, Option<Box<Candidate>>) {
    let files = o.files.iter().map(|(n, s)| (n.to_string(), (s.len() as u64, util::sha256(s.as_bytes())))).collect();
    let mut record = Record { id: o.spec.id.clone(), version: o.spec.version.clone(), digest: o.digest.clone(), origin: "gallery".into(), files };
    let mut h = History { current: Some(record.clone()), backup: None };
    if update {
        let mut spec = o.spec.clone();
        spec.name = o.name().into();
        spec.description = o.description().into();
        spec.media = true;
        spec.version = "1.1.0".into();
        record.version = spec.version.clone();
        record.digest = "1".repeat(64);
        (h, Some(Box::new(Candidate { spec, record, files: Files::new(), archive_hash: "2".repeat(64) })))
    } else {
        record.version = "0.9.0".into();
        h.backup = Some(Snapshot { record, folder: String::new(), options: Default::default(), permissions: vec![] });
        (h, None)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "demo-clock";
    fn clock(version: &str) -> Candidate {
        let media = version != "1.0.0";
        let m = format!("api=1\nid='{ID}'\nname='Demo'\nversion='{version}'\nplacement='right'\nmedia={media}\n[settings.compact]\nlabel='Compact'\ndefault=false");
        let files = Files::from([
            ("mod.toml".into(), m.as_bytes().into()),
            ("main.js".into(), if media { b"throw new Error('test failure')".to_vec() } else { b"function onEvent(){return {label:'clock'}}".to_vec() }),
        ]);
        Candidate::prepare(Manifest::parse(&m, ID).unwrap(), files, "zip").unwrap()
    }
    fn setup() -> (PathBuf, Config) {
        let dir = stage_dir(&std::env::temp_dir()).unwrap();
        let mut cfg = Config::default();
        install(&dir, &mut cfg, &clock("1.0.0"), 4).unwrap();
        let p = cfg.mods.get_mut(ID).unwrap();
        p.enabled = true;
        p.grant = "never-copy".into();
        p.position = Some(2);
        p.options.insert("compact".into(), true);
        cfg.bar.hidden_mods.push(ID.into());
        cfg.save(&dir.join("config.toml")).unwrap();
        (dir, cfg)
    }
    fn run(dir: &Path, cfg: &mut Config, op: Op, c: Option<&Candidate>) -> Result<()> {
        let state = history(&service(dir, false)?, ID)?;
        begin(dir, cfg, ID, &state, op, c, 96)?.commit(cfg)
    }
    #[test]
    fn mod_recovery_resume_discard_and_check_links() {
        let (dir, mut cfg) = setup();
        let base = service(&dir, false).unwrap();
        let linked = dir.join("personal.js");
        fs::hard_link(dir.join("mods").join(ID).join("main.js"), &linked).unwrap();
        assert!(run(&dir, &mut cfg, Op::Remove, None).is_err());
        fs::remove_file(linked).unwrap();
        run(&dir, &mut cfg, Op::Replace, Some(&clock("1.1.0"))).unwrap();
        let state = history(&base, ID).unwrap();
        let mut tx = begin(&dir, &cfg, ID, &state, Op::Purge, None, 96).unwrap();
        tx.fail = 4;
        assert!(tx.commit(&mut cfg).is_err());
        let path = state.backup.unwrap().path(&base, ID).unwrap();
        let retired = path.with_file_name(".retiring");
        fs::rename(&path, &retired).unwrap();
        fs::remove_file(retired.join("main.js")).unwrap();
        assert_eq!(blocked_id(&dir).as_deref(), Some(ID));
        for _ in 0..2 {
            recover(&dir, &mut cfg).unwrap();
            assert!(!retired.exists() && !base.join(JOURNAL).exists());
            let h = history(&base, ID).unwrap();
            assert!(h.backup.is_none());
            h.current.unwrap().verify(&dir.join("mods").join(ID)).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn mod_library_versions_and_ownership() {
        let (dir, mut cfg) = setup();
        let next = clock("1.1.0");
        let extra = dir.join("mods/demo-clock/personal.txt");
        fs::write(&extra, "keep").unwrap();
        assert!(run(&dir, &mut cfg, Op::Replace, Some(&next)).is_err());
        assert_eq!(fs::read_to_string(&extra).unwrap(), "keep");
        assert!(cfg.mods[ID].enabled);
        fs::remove_file(extra).unwrap();
        run(&dir, &mut cfg, Op::Replace, Some(&next)).unwrap();
        assert!(!cfg.mods[ID].enabled && cfg.mods[ID].grant.is_empty() && cfg.mods[ID].options["compact"]);
        cfg.mods.get_mut(ID).unwrap().options.clear();
        run(&dir, &mut cfg, Op::Return, None).unwrap();
        assert!(cfg.mods[ID].options["compact"]);
        assert_eq!(cfg.mods[ID].position, Some(2));
        assert_eq!(Package::load(&dir.join("mods/demo-clock")).unwrap().spec.version, "1.0.0");
        run(&dir, &mut cfg, Op::Remove, None).unwrap();
        assert!(!dir.join("mods/demo-clock").exists() && cfg.mods[ID].in_profile);
        recover(&dir, &mut cfg).unwrap();
        assert!(begin(&dir, &cfg, ID, &history(&service(&dir, false).unwrap(), ID).unwrap(), Op::Return, None, 4).unwrap().commit(&mut cfg).is_ok());
        assert!(!cfg.mods[ID].enabled && cfg.mods[ID].grant.is_empty());
        assert!(cfg.bar.hidden_mods.contains(&ID.to_string()));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn mod_recovery_lock_conflict_and_invalid_journal() {
        let (dir, mut cfg) = setup();
        let base = service(&dir, false).unwrap();
        let state = history(&base, ID).unwrap();
        let update = clock("1.1.0");
        let mut tx = begin(&dir, &cfg, ID, &state, Op::Replace, Some(&update), 96).unwrap();
        assert!(begin(&dir, &cfg, ID, &state, Op::Remove, None, 96).is_err());
        tx.fail = 2;
        assert!(tx.commit(&mut cfg).is_err());
        let target = dir.join("mods").join(ID);
        fs::create_dir(&target).unwrap();
        fs::write(target.join("personal.txt"), "keep").unwrap();
        assert!(recover(&dir, &mut cfg).is_err());
        assert_eq!(fs::read_to_string(target.join("personal.txt")).unwrap(), "keep");
        fs::remove_dir_all(&target).unwrap();
        recover(&dir, &mut cfg).unwrap();
        let journal = base.join(JOURNAL);
        fs::write(&journal, b"broken").unwrap();
        assert!(recover(&dir, &mut cfg).is_err());
        assert_eq!(fs::read(&journal).unwrap(), b"broken");
        fs::remove_file(journal).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let handle = File::options().read(true).share_mode(0).open(target.join("main.js")).unwrap();
        assert!(run(&dir, &mut cfg, Op::Remove, None).is_err());
        drop(handle);
        state.current.unwrap().verify(&target).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn mod_recovery_after_each_phase() {
        for phase in 1..=4 {
            let (dir, mut cfg) = setup();
            let mut tx = begin(&dir, &cfg, ID, &history(&service(&dir, false).unwrap(), ID).unwrap(), Op::Replace, Some(&clock("1.1.0")), 96).unwrap();
            tx.fail = phase;
            assert!(tx.commit(&mut cfg).is_err());
            for restart in 1..=2 {
                let mut cfg = Config::load(&dir.join("config.toml"));
                recover(&dir, &mut cfg).unwrap();
                let p = &cfg.mods[ID];
                assert!(p.options["compact"] && !p.enabled && p.grant.is_empty() && p.position == Some(2));
                let reg = super::super::Registry::scan(&mut cfg, &dir.join("mods"));
                assert_eq!(reg.worker_pids().count(), 0);
                let version = &reg.find(ID).unwrap().package.spec.version;
                println!("phase {phase}, restart {restart}: {version}, workers=0, grant=empty");
                assert_eq!(version, if phase == 4 { "1.1.0" } else { "1.0.0" });
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
