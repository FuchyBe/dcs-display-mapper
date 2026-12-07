//! Time-stamped zip copies of Saved Games\DCS\Config\Input, restore, export, import, operation log.

use super::scan::input_dir;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub path: PathBuf,
    /// "2026-12-06 00:41:07"
    pub time: String,
    /// manual | before_restore | imported | before_repair …
    pub reason: String,
    pub files: usize,
    pub bytes: u64,
}

pub fn dir(saved: &Path) -> PathBuf {
    saved.join("Config").join("DCS-Display-Mapper").join("input-snapshots")
}

fn log_path(saved: &Path) -> PathBuf {
    dir(saved).join("log.txt")
}

/// One line in the operation log: `time|kind|arg|arg…` (the app shows it translated).
pub fn log(saved: &Path, stamp: &str, kind: &str, args: &[&str]) {
    let _ = fs::create_dir_all(dir(saved));
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path(saved)) {
        let clean = |a: &str| a.replace(['\n', '|'], " ");
        let _ = writeln!(f, "{}|{kind}|{}", clean(stamp), args.iter().map(|a| clean(a)).collect::<Vec<_>>().join("|"));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    pub time: String,
    pub kind: String,
    pub args: Vec<String>,
}

/// Newest first.
pub fn read_log(saved: &Path) -> Vec<LogLine> {
    let mut v: Vec<LogLine> = fs::read_to_string(log_path(saved))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split('|');
            LogLine { time: it.next().unwrap_or("").to_string(), kind: it.next().unwrap_or("").to_string(), args: it.map(String::from).collect() }
        })
        .collect();
    v.reverse();
    v
}

fn file_stamp(stamp: &str) -> String {
    stamp.chars().filter(|c| c.is_ascii_digit()).collect::<String>().chars().enumerate().flat_map(|(i, c)| if i == 8 { vec!['-', c] } else { vec![c] }).collect()
}

fn pretty(fs_stamp: &str) -> String {
    // 20261206-004107 -> 2026-12-06 00:41:07
    let d: Vec<char> = fs_stamp.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() < 14 {
        return fs_stamp.to_string();
    }
    let s: String = d.iter().collect();
    format!("{}-{}-{} {}:{}:{}", &s[0..4], &s[4..6], &s[6..8], &s[8..10], &s[10..12], &s[12..14])
}

fn walk(base: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Res<()> {
    let rd = fs::read_dir(base.join(rel)).map_err(|e| e.to_string())?;
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let r = rel.join(e.file_name());
        let ft = e.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            walk(base, &r, out)?;
        } else if ft.is_file() {
            out.push(r);
        }
    }
    Ok(())
}

/// Zip the whole Config\Input folder. Returns the new snapshot.
pub fn create(saved: &Path, reason: &str, stamp: &str) -> Res<Snapshot> {
    let src = input_dir(saved);
    let mut files = vec![];
    if src.is_dir() {
        walk(&src, Path::new(""), &mut files)?;
    }
    let d = dir(saved);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let base = format!("{}_{}", file_stamp(stamp), reason);
    let mut path = d.join(format!("{base}.zip"));
    let mut n = 2;
    while path.exists() {
        path = d.join(format!("{base}_{n}.zip"));
        n += 1;
    }
    let tmp = path.with_extension("zip.tmp");
    {
        let f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut z = zip::ZipWriter::new(f);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for r in &files {
            let name = r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            z.start_file(name, opt).map_err(|e| e.to_string())?;
            let b = fs::read(src.join(r)).map_err(|e| e.to_string())?;
            z.write_all(&b).map_err(|e| e.to_string())?;
        }
        z.set_comment(format!("DCS Display Mapper input snapshot|{reason}|{stamp}")).map_err(|e| e.to_string())?;
        let f = z.finish().map_err(|e| e.to_string())?;
        f.sync_all().ok();
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    log(saved, stamp, "snapshot", &[reason, &path.file_name().unwrap().to_string_lossy(), &files.len().to_string()]);
    info(&path)
}

/// Limits for a snapshot zip (a real Config\Input is a few MB; these only stop zip bombs).
const MAX_ENTRIES: usize = 20_000;
const MAX_ENTRY: u64 = 16 << 20;
const MAX_TOTAL: u64 = 512 << 20;

fn bad_component(c: &str) -> bool {
    let stem = c.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    reserved || c.ends_with('.') || c.ends_with(' ') || c.chars().any(|ch| ch < ' ' || "<>:\"|?*".contains(ch))
}

/// Entries of a snapshot zip, refusing anything that would land outside the Input folder,
/// links, and archives whose size does not look like a bindings folder.
fn safe_entries(z: &mut zip::ZipArchive<fs::File>) -> Res<Vec<(usize, PathBuf)>> {
    if z.len() > MAX_ENTRIES {
        return Err("err_zip_big".into());
    }
    let mut out = vec![];
    let mut total = 0u64;
    for i in 0..z.len() {
        let e = z.by_index(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let p = PathBuf::from(&name);
        if name.is_empty() || p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) || name.split('/').any(bad_component) {
            return Err(format!("err_zip_path:{name}"));
        }
        if e.is_symlink() || !e.is_file() {
            return Err(format!("err_zip_path:{name}"));
        }
        if e.size() > MAX_ENTRY {
            return Err("err_zip_big".into());
        }
        total += e.size();
        if total > MAX_TOTAL {
            return Err("err_zip_big".into());
        }
        out.push((i, p));
    }
    Ok(out)
}

fn read_entry(z: &mut zip::ZipArchive<fs::File>, i: usize) -> Res<Vec<u8>> {
    let e = z.by_index(i).map_err(|e| e.to_string())?;
    let mut b = vec![];
    // never trust the declared size alone
    e.take(MAX_ENTRY + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_ENTRY {
        return Err("err_zip_big".into());
    }
    Ok(b)
}

/// A backup coming from elsewhere may only bring DCS bindings files: Lua data tables, no code
/// (DCS runs the .lua files of Config\Input when it starts). Returns the kept entries with their
/// bytes, and the names of the files left out.
fn data_only(z: &mut zip::ZipArchive<fs::File>, entries: &[(usize, PathBuf)]) -> Res<(Vec<(String, Vec<u8>)>, Vec<String>)> {
    let (mut keep, mut skip) = (vec![], vec![]);
    for (i, p) in entries {
        let name = p.to_string_lossy().replace('\\', "/");
        if p.extension().is_none_or(|x| !x.eq_ignore_ascii_case("lua")) {
            skip.push(name);
            continue;
        }
        let b = read_entry(z, *i)?;
        if super::lua_table::parse(&String::from_utf8_lossy(&b)).is_ok() {
            keep.push((name, b));
        } else {
            skip.push(name);
        }
    }
    Ok((keep, skip))
}

pub fn info(path: &Path) -> Res<Snapshot> {
    let f = fs::File::open(path).map_err(|e| e.to_string())?;
    let bytes = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut z = zip::ZipArchive::new(f).map_err(|_| "err_not_zip".to_string())?;
    let files = safe_entries(&mut z)?.len();
    let comment = String::from_utf8_lossy(z.comment()).into_owned();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (time, mut reason) = match comment.split('|').collect::<Vec<_>>()[..] {
        ["DCS Display Mapper input snapshot", r, t] => (t.to_string(), r.to_string()),
        _ => {
            let (a, b) = stem.split_once('_').unwrap_or((stem.as_str(), "imported"));
            (pretty(a), b.to_string())
        }
    };
    if stem.ends_with("_imported") {
        reason = "imported".into();
    }
    Ok(Snapshot { path: path.to_path_buf(), time, reason, files, bytes })
}

/// Newest first.
pub fn list(saved: &Path) -> Vec<Snapshot> {
    let Ok(rd) = fs::read_dir(dir(saved)) else { return vec![] };
    let mut v: Vec<Snapshot> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "zip")).filter_map(|p| info(&p).ok()).collect();
    v.sort_by(|a, b| b.path.file_name().cmp(&a.path.file_name()));
    v
}

/// Put Config\Input back exactly as in the snapshot (a snapshot of the current state is taken first).
pub fn restore(saved: &Path, snap: &Path, dcs_running: bool, stamp: &str) -> Res<Snapshot> {
    if dcs_running {
        return Err("err_dcs_running".into());
    }
    let f = fs::File::open(snap).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "err_not_zip".to_string())?;
    let entries = safe_entries(&mut z)?;
    let before = create(saved, "before_restore", stamp)?;
    let cfg = saved.join("Config");
    let tmp = cfg.join("Input.ddm-restore");
    let old = cfg.join("Input.ddm-old");
    for d in [&tmp, &old] {
        if d.exists() {
            fs::remove_dir_all(d).map_err(|e| e.to_string())?;
        }
    }
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    for (i, rel) in &entries {
        let b = read_entry(&mut z, *i)?;
        let p = tmp.join(rel);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(&p, &b).map_err(|e| e.to_string())?;
    }
    let input = input_dir(saved);
    let had = input.exists();
    if had {
        fs::rename(&input, &old).map_err(|e| format!("err_input_busy:{e}"))?;
    }
    if let Err(e) = fs::rename(&tmp, &input) {
        if had {
            let _ = fs::rename(&old, &input); // roll back
        }
        return Err(e.to_string());
    }
    if had {
        let _ = fs::remove_dir_all(&old);
    }
    log(saved, stamp, "restore", &[&snap.file_name().unwrap_or_default().to_string_lossy(), &entries.len().to_string(), &before.path.file_name().unwrap_or_default().to_string_lossy()]);
    Ok(before)
}

pub fn export(saved: &Path, snap: &Path, to: &Path, stamp: &str) -> Res<()> {
    fs::copy(snap, to).map_err(|e| e.to_string())?;
    log(saved, stamp, "export", &[&snap.file_name().unwrap_or_default().to_string_lossy(), &to.display().to_string()]);
    Ok(())
}

/// Add a backup made elsewhere. Only clean bindings files are kept (rewritten into a new zip);
/// the second value lists what was left out.
pub fn import(saved: &Path, from: &Path, stamp: &str) -> Res<(Snapshot, Vec<String>)> {
    let f = fs::File::open(from).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "err_not_zip".to_string())?;
    let entries = safe_entries(&mut z)?;
    let (keep, skip) = data_only(&mut z, &entries)?;
    if keep.is_empty() {
        return Err(if skip.is_empty() { "err_zip_empty".into() } else { format!("err_zip_code:{}", skip.join(", ")) });
    }
    let d = dir(saved);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let to = d.join(format!("{}_imported.zip", file_stamp(stamp)));
    let tmp = to.with_extension("zip.tmp");
    {
        let mut w = zip::ZipWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, b) in &keep {
            w.start_file(name.as_str(), opt).map_err(|e| e.to_string())?;
            w.write_all(b).map_err(|e| e.to_string())?;
        }
        w.set_comment(format!("DCS Display Mapper input snapshot|imported|{stamp}")).map_err(|e| e.to_string())?;
        w.finish().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
    log(saved, stamp, "import", &[&from.display().to_string(), &keep.len().to_string()]);
    Ok((info(&to)?, skip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_restore_import() {
        let d = std::env::temp_dir().join(format!("ddm-snap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let saved = d.join("SG");
        let inp = input_dir(&saved);
        fs::create_dir_all(inp.join("F-14B/joystick")).unwrap();
        fs::write(inp.join("F-14B/joystick/Stick {AAAAAAAA-0000-0000-0000-000000000001}.diff.lua"), "local diff = {}\nreturn diff\n").unwrap();
        fs::write(inp.join("F-14B/modifiers.lua"), "local modifiers = {}\nreturn modifiers\n").unwrap();
        let s = create(&saved, "manual", "2026-12-06 00:41:07").unwrap();
        assert_eq!((s.files, s.reason.as_str(), s.time.as_str()), (2, "manual", "2026-12-06 00:41:07"));
        // change things, then restore
        fs::write(inp.join("F-14B/modifiers.lua"), "changed").unwrap();
        fs::write(inp.join("F-14B/extra.lua"), "new").unwrap();
        assert!(restore(&saved, &s.path, true, "t").is_err(), "DCS running");
        let before = restore(&saved, &s.path, false, "2026-12-06 00:42:00").unwrap();
        assert_eq!(before.files, 3);
        assert_eq!(fs::read_to_string(inp.join("F-14B/modifiers.lua")).unwrap(), "local modifiers = {}\nreturn modifiers\n");
        assert!(!inp.join("F-14B/extra.lua").exists());
        assert!(!saved.join("Config/Input.ddm-old").exists());
        assert_eq!(list(&saved).len(), 2);
        // export / import
        let out = d.join("share.zip");
        export(&saved, &s.path, &out, "t").unwrap();
        let im = import(&saved, &out, "2026-12-06 00:43:00").unwrap().0;
        assert_eq!(im.files, 2);
        assert_eq!(list(&saved).len(), 3);
        // zip-slip refused
        let bad = d.join("bad.zip");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&bad).unwrap());
            z.start_file("../evil.lua", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        assert!(import(&saved, &bad, "t").unwrap_err().starts_with("err_zip_path"));
        let lg = read_log(&saved);
        assert!(lg.len() >= 5 && lg.iter().any(|x| x.kind == "restore" && x.args.len() == 3));
        assert_eq!(list(&saved).iter().filter(|s| s.reason == "imported").count(), 1);
    }
}

#[cfg(test)]
mod hardening {
    use super::*;

    fn mk_zip(p: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap());
        for (n, c) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn import_refuses_code_and_odd_files() {
        let d = std::env::temp_dir().join(format!("ddm-hard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let saved = d.join("SG");
        let ok = "local diff = {\n\t[\"keyDiffs\"] = {\n\t},\n}\nreturn diff\n";
        // (name, files, expected: Ok(kept files) or Err(prefix))
        let cases: &[(&str, &[(&str, &str)], Result<usize, &str>)] = &[
            ("good", &[("F-14B/joystick/A {X}.diff.lua", ok)], Ok(1)),
            ("exe", &[("F-14B/joystick/A.diff.lua", ok), ("evil.exe", "MZ")], Ok(1)),
            ("call", &[("F-14B/joystick/A.diff.lua", ok), ("F-14B/modifiers.lua", "os.execute('calc')\nlocal diff = {}\nreturn diff\n")], Ok(1)),
            ("tail", &[("F-14B/modifiers.lua", "local diff = {}\nos.execute('calc')\nreturn diff\n")], Err("err_zip_code")),
            ("func", &[("F-14B/modifiers.lua", "local diff = { [\"a\"] = (function() os.exit() end)() }\nreturn diff\n")], Err("err_zip_code")),
            ("dots", &[("../evil.lua", ok)], Err("err_zip_path")),
            ("ads", &[("F-14B/a.lua:stream", ok)], Err("err_zip_path")),
            ("con", &[("F-14B/CON.lua", ok)], Err("err_zip_path")),
            ("abs", &[("C:/Windows/evil.lua", ok)], Err("err_zip_path")),
        ];
        for (i, (name, files, want)) in cases.iter().enumerate() {
            let z = d.join(format!("{name}.zip"));
            mk_zip(&z, files);
            let r = import(&saved, &z, &format!("2026-12-07 08:00:{i:02}"));
            match want {
                Ok(n) => {
                    let (s, skipped) = r.unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(s.files, *n, "{name}");
                    assert_eq!(skipped.len(), files.len() - n, "{name}");
                    // the kept zip holds no code: restoring it cannot bring anything else
                    let mut zz = zip::ZipArchive::new(fs::File::open(&s.path).unwrap()).unwrap();
                    let e = safe_entries(&mut zz).unwrap();
                    assert!(data_only(&mut zz, &e).unwrap().1.is_empty(), "{name}");
                }
                Err(w) => assert!(r.as_ref().is_err_and(|e| e.starts_with(w)), "{name}: {:?}", r.map(|x| x.1)),
            }
        }
    }
}
