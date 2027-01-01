//! Two bounded passes. Archive paths are compared, never joined to a destination.
use super::library::{self, Candidate, Files};
use smooth_core::i18n::tr;
use smooth_core::mods::Manifest;
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use zip::{CompressionMethod, ZipArchive};
const MAX: u64 = 72 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;
fn invalid() -> String {
    tr("Invalid or unsupported ZIP. Installed mods were not changed.").into()
}
fn size() -> String {
    tr("ZIP exceeds a size or entry limit.").into()
}
fn shape() -> String {
    tr("Choose a ZIP containing one mod with no extra files.").into()
}
pub fn read(path: &Path, cancel: &AtomicBool) -> Result<Candidate> {
    if path.metadata().map_err(|e| e.to_string())?.len() > MAX {
        return Err(size());
    }
    let (bytes, _) = super::package::bytes(path, MAX)?;
    decode(&bytes, cancel)
}
fn word(bytes: &[u8], pos: usize) -> Result<usize> {
    let pair = bytes.get(pos..pos + 2).ok_or_else(invalid)?;
    Ok(u16::from_le_bytes([pair[0], pair[1]]) as usize)
}
// Check the original directory before zip can coalesce identical names.
// This small-package format does not need ZIP64, split disks or self-extractors.
fn directory(bytes: &[u8]) -> Result<usize> {
    let n = bytes.len();
    if n < 22 {
        return Err(invalid());
    }
    let end = (n.saturating_sub(65557)..=n - 22).rev().find(|&i| &bytes[i..i + 4] == b"PK\x05\x06" && word(bytes, i + 20) == Ok(n - i - 22)).ok_or_else(invalid)?;
    let count = word(bytes, end + 10)?;
    if count > 16 {
        return Err(size());
    }
    if count == 0 || word(bytes, end + 4)? != 0 || word(bytes, end + 6)? != 0 || word(bytes, end + 8)? != count {
        return Err(invalid());
    }
    let mut pos = word(bytes, end + 16)? + 65536 * word(bytes, end + 18)?;
    if pos + word(bytes, end + 12)? + 65536 * word(bytes, end + 14)? != end {
        return Err(invalid());
    }
    for _ in 0..count {
        if bytes.get(pos..pos + 4) != Some(b"PK\x01\x02") || word(bytes, pos + 34)? != 0 || word(bytes, pos + 38)? & 0x400 != 0 || word(bytes, pos + 8)? & 0x2041 != 0 {
            return Err(invalid());
        }
        let names = word(bytes, pos + 28)?;
        if names > 128 {
            return Err(shape());
        }
        let local = word(bytes, pos + 42)? + 65536 * word(bytes, pos + 44)?;
        if bytes.get(local..local + 4) != Some(b"PK\x03\x04")
            || word(bytes, local + 6)? != word(bytes, pos + 8)?
            || word(bytes, local + 8)? != word(bytes, pos + 10)?
            || word(bytes, local + 26)? != names
            || bytes.get(local + 30..local + 30 + names) != bytes.get(pos + 46..pos + 46 + names)
        {
            return Err(invalid());
        }
        if word(bytes, local + 6)? & 8 == 0 && bytes.get(local + 14..local + 26) != bytes.get(pos + 16..pos + 28) {
            return Err(invalid());
        }
        pos += 46 + names + word(bytes, pos + 30)? + word(bytes, pos + 32)?;
    }
    if pos != end {
        return Err(invalid());
    }
    Ok(count)
}
fn decode(bytes: &[u8], cancel: &AtomicBool) -> Result<Candidate> {
    let check = || if cancel.load(Ordering::Relaxed) { Err(tr("Cancel").to_string()) } else { Ok(()) };
    check()?;
    if bytes.len() as u64 > MAX {
        return Err(size());
    }
    let count = directory(bytes)?;
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid())?;
    if zip.len() != count || zip.has_overlapping_files().map_err(|_| invalid())? {
        return Err(invalid());
    }
    let mut entries = vec![];
    let mut names = std::collections::HashSet::new();
    let mut total = 0;
    for i in 0..count {
        let f = zip.by_index_raw(i).map_err(|_| invalid())?;
        if f.encrypted() || !matches!(f.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) || !matches!(f.unix_mode().unwrap_or_default() & 0o170000, 0 | 0o100000 | 0o040000) {
            return Err(invalid());
        }
        let raw = f.name_raw();
        if !raw.is_ascii() || raw != f.name().as_bytes() {
            return Err(shape());
        }
        let path = f.name().replace('\\', "/");
        let dir = path.ends_with('/');
        let name = path.strip_suffix('/').unwrap_or(&path);
        if !names.insert(name.to_ascii_lowercase()) || name.split('/').any(|p| matches!(p, "" | "." | "..") || p.ends_with('.') || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)))
        {
            return Err(shape());
        }
        if f.size() > MAX - total || dir && f.size() != 0 {
            return Err(size());
        }
        total += f.size();
        entries.push((i, path, f.size()));
    }
    let mut manifests = entries.iter().filter(|(_, path, _)| path.rsplit('/').next() == Some("mod.toml"));
    let (idx, name, _) = manifests.next().ok_or_else(shape)?;
    if manifests.next().is_some() || name.matches('/').count() > 1 {
        return Err(shape());
    }
    let prefix = name.strip_suffix("mod.toml").ok_or_else(shape)?;
    let mut remaining = MAX;
    let mut extract = |index, limit| -> Result<Vec<u8>> {
        check()?;
        let mut f = zip.by_index(index).map_err(|_| invalid())?;
        if f.size() > limit || f.size() > remaining {
            return Err(size());
        }
        let mut data = Vec::new();
        let mut buf = [0; 32768];
        loop {
            check()?;
            let n = f.read(&mut buf).map_err(|_| invalid())?;
            if n == 0 {
                break;
            }
            if n as u64 > remaining || (data.len() + n) as u64 > f.size() {
                return Err(size());
            }
            remaining -= n as u64;
            data.extend_from_slice(&buf[..n]);
        }
        if data.len() as u64 != f.size() {
            return Err(invalid());
        }
        Ok(data)
    };
    let manifest = extract(*idx, 32768)?;
    let text = std::str::from_utf8(&manifest).map_err(|_| invalid())?;
    let spec = Manifest::parse_package(text, prefix.strip_suffix('/'))?;
    if !library::allowed(&spec.id) {
        return Err(tr("Reserved mod ID").into());
    }
    let mut files = Files::new();
    for (i, path, _) in &entries {
        let file = path.strip_prefix(prefix).ok_or_else(shape)?;
        if file.is_empty() || file == "mod.toml" || file == "bin/" && spec.helper.is_some() {
            continue;
        }
        files.insert(file.into(), extract(*i, library::limit(&spec, file).ok_or_else(shape)?)?);
    }
    files.insert("mod.toml".into(), manifest);
    check()?;
    let mut value = Candidate::prepare(spec, files, "zip")?;
    value.archive_hash = smooth_platform::util::sha256(bytes);
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
    fn sample() -> (&'static [u8], &'static [u8]) {
        let o = super::super::gallery::find("window-tools").unwrap();
        (o.files[0].1.as_bytes(), o.files[1].1.as_bytes())
    }
    #[test]
    fn mod_archive_flat_and_nested() {
        let (m, j) = sample();
        for prefix in ["", "window-tools/", "window-tools\\"] {
            let data = zip_bytes(&[(&(prefix.to_owned() + "mod.toml"), m), (&(prefix.to_owned() + "main.js"), j)]);
            let v = decode(&data, &AtomicBool::new(false)).unwrap();
            assert_eq!(v.record.digest, super::super::gallery::find("window-tools").unwrap().digest);
            assert!(decode(&data, &AtomicBool::new(true)).is_err());
            assert!(decode(&data[..data.len() - 10], &AtomicBool::new(false)).is_err());
        }
    }
    #[test]
    fn mod_archive_reimport_preserves_runtime_identity() {
        let (m, j) = sample();
        let flag = AtomicBool::new(false);
        let read = |script: &[u8], license: &[u8]| decode(&zip_bytes(&[("mod.toml", m), ("main.js", script), ("LICENSE", license)]), &flag).unwrap().record;
        let lf = std::str::from_utf8(j).unwrap().replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        let a = read(lf.as_bytes(), b"license");
        let b = read(crlf.as_bytes(), b"license");
        assert!(a.same_content(&b));
        assert_ne!(a.files, b.files);
        assert!(!b.same_content(&read(crlf.as_bytes(), b"new license")));
    }
    #[test]
    fn mod_archive_untrusted_inputs() {
        let (m, j) = sample();
        let bad = |files: &[(&str, &[u8])]| assert!(decode(&zip_bytes(files), &AtomicBool::new(false)).is_err());
        bad(&[("mod.toml", m)]);
        bad(&[("a/mod.toml", m), ("b/mod.toml", m)]);
        bad(&[("mod.toml", b"api=2"), ("main.js", j)]);
        for extra in ["main.JS", "main.js.", "..\\x", "C:/x", "//host/file", "x:stream", "./a", "bin/tool.exe", "app.exe", "index.html", "a//b", "NUL", "bin/../x"] {
            bad(&[("mod.toml", m), ("main.js", j), (extra, j)]);
        }
        for (name, size) in [("mod.toml", 32768), ("main.js", 65536), ("LICENSE", 1048576)] {
            let data = vec![b'a'; size + 1];
            match name {
                "main.js" => bad(&[("mod.toml", m), ("main.js", &data)]),
                "mod.toml" => bad(&[("mod.toml", &data), ("main.js", j)]),
                _ => bad(&[("mod.toml", m), ("main.js", j), (name, &data)]),
            }
        }
    }
    #[test]
    fn mod_archive_limits_and_cyrillic_path() {
        let root = library::stage_dir(&std::env::temp_dir()).unwrap();
        let path = root.join("Окна и тест.zip");
        let (m, j) = sample();
        let flag = AtomicBool::new(false);
        let bytes = zip_bytes(&[("mod.toml", m), ("main.js", j)]);
        std::fs::write(&path, &bytes).unwrap();
        let c = read(&path, &flag).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut cfg = smooth_core::config::Config::default();
        assert!(library::install(&root, &mut cfg, &c, 96).is_err());
        library::install(&root, &mut cfg, &c, 95).unwrap();
        for off in [6, 8, 18, 22] {
            let mut b = bytes.clone();
            b[off] = 0xff;
            assert!(decode(&b, &flag).is_err());
        }
        let mut b = bytes.clone();
        let end = b.len() - 22;
        b[end + 10] = 17;
        assert!(decode(&b, &flag).is_err());
        let mut b = bytes.clone();
        let central = b.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        b[central + 24..central + 28].copy_from_slice(&((MAX + 1) as u32).to_le_bytes());
        assert!(decode(&b, &flag).is_err());
        std::fs::File::create(&path).unwrap().set_len(MAX + 1).unwrap();
        assert!(read(&path, &flag).is_err());
        for (panel, name, limit) in [("panel='html'", "index.html", 512 * 1024), ("helper='demo.exe'", "bin/demo.exe", 64 * 1024 * 1024)] {
            let spec = format!("api=1\nid='demo'\nversion='1'\nname='Demo'\nplacement='right'\n{panel}");
            let data = zip_bytes(&[("mod.toml", spec.as_bytes()), ("main.js", j), (name, &vec![1; limit + 1])]);
            assert!(decode(&data, &flag).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "uses the local fixture executable, never runs it"]
    fn mod_archive_measure() {
        let (m, j) = sample();
        let helper = std::fs::read(std::env::var_os("SMOOTH_TEST_BRIDGE").unwrap()).unwrap();
        let spec = b"api=1\nid='demo'\nversion='1'\nname='Demo'\nplacement='right'\nhelper='demo.exe'";
        let dir = library::stage_dir(&std::env::temp_dir()).unwrap();
        let path = dir.join("Проверка ZIP.zip");
        for data in [zip_bytes(&[("mod.toml", m), ("main.js", j)]), zip_bytes(&[("mod.toml", spec), ("main.js", j), ("bin/demo.exe", &helper)])] {
            std::fs::write(&path, &data).unwrap();
            let mut times = vec![];
            for _ in 0..34 {
                let t = std::time::Instant::now();
                let _ = read(&path, &AtomicBool::new(false)).unwrap();
                times.push(t.elapsed().as_secs_f64() * 1000.);
            }
            times.drain(0..4);
            times.sort_by(f64::total_cmp);
            println!("ZIP {} B {:.3} {:.3}", data.len(), (times[14] + times[15]) / 2., times[28]);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn mod_permission_reserved_and_dormant() {
        let (m, j) = sample();
        for id in ["focus", "deepl", "yandex-music", "layers-spotify"] {
            let spec = std::str::from_utf8(m).unwrap().replace("window-tools", id);
            assert!(decode(&zip_bytes(&[("mod.toml", spec.as_bytes()), ("main.js", j)]), &AtomicBool::new(false)).is_err());
        }
        let mut cfg = smooth_core::config::Config::default();
        let dir = library::stage_dir(&std::env::temp_dir()).unwrap();
        let v = decode(&zip_bytes(&[("mod.toml", m), ("main.js", j)]), &AtomicBool::new(false)).unwrap();
        let pref = cfg.mods.entry(v.spec.id.clone()).or_default();
        pref.enabled = true;
        pref.grant = v.record.digest.clone();
        library::install(&dir, &mut cfg, &v, 0).unwrap();
        let pref = &cfg.mods[&v.spec.id];
        assert!(!pref.enabled && pref.grant.is_empty() && pref.in_profile);
        assert!(library::install(&dir, &mut cfg, &v, 1).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
