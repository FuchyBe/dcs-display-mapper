//! Everything that touches DCS files: module scan, Monitor Setup files, options.lua,
//! appSettings.lua, and the backup journal. No UI code here.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub type Res<T> = Result<T, String>;

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

// ---------------------------------------------------------------- files

/// Write via a temp file + rename so a crash never leaves a half-written file.
pub fn write_atomic(p: &Path, data: &[u8]) -> Res<()> {
    let tmp = p.with_extension(format!(
        "{}.ddm-tmp",
        p.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    fs::write(&tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", p.display())
    })
}

pub fn is_dir(p: &Path) -> bool {
    p.is_dir()
}

pub fn looks_like_install(p: &Path) -> bool {
    !p.as_os_str().is_empty() && (p.join("Mods").join("aircraft").is_dir() || p.join("bin").is_dir())
}

/// DCS picks its Saved Games folder from <install>\dcs_variant.txt (first line), default "DCS".
pub fn variant_saved(install: &Path, saved_root: &Path) -> Option<PathBuf> {
    let v = fs::read_to_string(install.join("dcs_variant.txt")).ok()?;
    let first = v.lines().next()?.trim();
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    Some(saved_root.join(format!("DCS.{first}")))
}

// ---------------------------------------------------------------- Lua helpers

/// Replace Lua comments by spaces (keeps strings, offsets and line breaks).
pub fn strip_lua_comments(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, a: usize, z: usize| {
        for c in out.iter_mut().take(z).skip(a) {
            if *c != b'\n' && *c != b'\r' {
                *c = b' ';
            }
        }
    };
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c && b[i] != b'\n' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == b'[' && i + 1 < b.len() && (b[i + 1] == b'[' || b[i + 1] == b'=') {
            // long string [[ ... ]] / [==[ ... ]==]
            if let Some(end) = long_bracket_end(b, i) {
                i = end;
                continue;
            }
        }
        if c == b'-' && i + 1 < b.len() && b[i + 1] == b'-' {
            let start = i;
            if i + 2 < b.len() && b[i + 2] == b'[' {
                if let Some(end) = long_bracket_end(b, i + 2) {
                    blank(&mut out, start, end);
                    i = end;
                    continue;
                }
            }
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            blank(&mut out, start, i);
            continue;
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn long_bracket_end(b: &[u8], i: usize) -> Option<usize> {
    // b[i] == '['
    let mut j = i + 1;
    let mut level = 0;
    while j < b.len() && b[j] == b'=' {
        level += 1;
        j += 1;
    }
    if j >= b.len() || b[j] != b'[' {
        return None;
    }
    let mut close = vec![b']'];
    close.extend(std::iter::repeat_n(b'=', level));
    close.push(b']');
    let rest = &b[j + 1..];
    rest.windows(close.len()).position(|w| w == close.as_slice()).map(|p| j + 1 + p + close.len()).or(Some(b.len()))
}

/// Brace depth at byte offset `pos`, ignoring braces inside strings.
fn depth_at(s: &str, pos: usize) -> i32 {
    let b = s.as_bytes();
    let (mut d, mut instr, mut j) = (0, 0u8, 0);
    while j < pos.min(b.len()) {
        let c = b[j];
        if instr != 0 {
            if c == b'\\' {
                j += 1;
            } else if c == instr {
                instr = 0;
            }
        } else {
            match c {
                b'"' | b'\'' => instr = c,
                b'{' => d += 1,
                b'}' => d -= 1,
                _ => {}
            }
        }
        j += 1;
    }
    d
}

/// Range [start,end) of the table that follows `key`, only where the key sits at depth <= 1.
pub fn find_block(s: &str, key: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(rel) = s[from..].find(key) {
        let i = from + rel;
        from = i + key.len();
        if depth_at(s, i) > 1 {
            continue;
        }
        let open = i + s[i..].find('{')?;
        let b = s.as_bytes();
        let (mut d, mut instr, mut j) = (0, 0u8, open);
        while j < b.len() {
            let c = b[j];
            if instr != 0 {
                if c == b'\\' {
                    j += 1;
                } else if c == instr {
                    instr = 0;
                }
            } else {
                match c {
                    b'"' | b'\'' => instr = c,
                    b'{' => d += 1,
                    b'}' => {
                        d -= 1;
                        if d == 0 {
                            return Some((open, j + 1));
                        }
                    }
                    _ => {}
                }
            }
            j += 1;
        }
        return None;
    }
    None
}

fn key_re(key: &str) -> Regex {
    Regex::new(&format!(r#"(?:\["{k}"\]|\b{k}\b)\s*=\s*("[^"]*"|[^,;\r\n}}]+)"#, k = regex::escape(key))).unwrap()
}

/// Remove a top-level `["key"] = value,` entry (and its line) from a table block.
pub fn remove_opt(block: &str, key: &str) -> String {
    for c in key_re(key).captures_iter(block) {
        let m = c.get(0).unwrap();
        if depth_at(block, m.start()) == 1 {
            let line_start = block[..m.start()].rfind('\n').map(|i| i + 1).unwrap_or(m.start());
            let mut end = m.end();
            let rest = &block[end..];
            let trimmed = rest.trim_start_matches([' ', '\t']);
            end += rest.len() - trimmed.len();
            if block[end..].starts_with(',') || block[end..].starts_with(';') {
                end += 1;
            }
            if block[end..].starts_with("\r\n") {
                end += 2;
            } else if block[end..].starts_with('\n') {
                end += 1;
            }
            let only_ws_before = block[line_start..m.start()].chars().all(|c| c == ' ' || c == '\t');
            let start = if only_ws_before { line_start } else { m.start() };
            return format!("{}{}", &block[..start], &block[end..]);
        }
    }
    block.to_string()
}

/// Read a top-level key of a table block.
pub fn get_opt(block: &str, key: &str) -> Option<String> {
    for c in key_re(key).captures_iter(block) {
        let m = c.get(0).unwrap();
        if depth_at(block, m.start()) == 1 {
            return Some(c[1].trim().trim_matches('"').to_string());
        }
    }
    None
}

/// Set a top-level key of a table block (nested tables untouched); inserts it if missing.
pub fn set_opt(block: &str, key: &str, val: &str) -> String {
    for c in key_re(key).captures_iter(block) {
        let m = c.get(0).unwrap();
        if depth_at(block, m.start()) == 1 {
            let v = c.get(1).unwrap();
            return format!("{}{}{}", &block[..v.start()], val, &block[v.end()..]);
        }
    }
    let nl = if block.contains("\r\n") { "\r\n" } else { "\n" };
    format!("{{{nl}\t\t[\"{key}\"] = {val},{}", &block[1..])
}

// ---------------------------------------------------------------- module scan

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Viewport {
    pub name: String,
    pub sure: bool, // false = guessed in a compiled script
    pub file: String,
    pub line: usize,
    /// width / height ED gives the display in its script (None = not written as a number)
    #[serde(default)]
    pub aspect: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub source: String,
    pub viewports: Vec<Viewport>,
    pub dynamic: usize,
    pub lua_files: usize,
    pub compiled: usize,
}

pub fn is_compiled_lua(b: &[u8]) -> bool {
    if b.starts_with(b"\x1bLua") || b.starts_with(b"\x1bLJ") {
        return true;
    }
    let n = b.len().min(4096);
    let bin = b[..n].iter().filter(|&&c| c == 0 || c < 9 || (c > 13 && c < 32)).count();
    n > 0 && bin * 20 > n
}

fn bin_strings(b: &[u8], min: usize) -> Vec<String> {
    let mut out = vec![];
    let mut start: Option<usize> = None;
    for (i, &c) in b.iter().enumerate() {
        if (32..127).contains(&c) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            if i - s >= min {
                out.push(String::from_utf8_lossy(&b[s..i]).into_owned());
            }
        }
    }
    if let Some(s) = start {
        if b.len() - s >= min {
            out.push(String::from_utf8_lossy(&b[s..]).into_owned());
        }
    }
    out
}

static RE_CALL: OnceLock<Regex> = OnceLock::new();
static RE_LIT: OnceLock<Regex> = OnceLock::new();
static RE_DECL: OnceLock<Regex> = OnceLock::new();
static RE_DISP: OnceLock<Regex> = OnceLock::new();
static RE_UPPER: OnceLock<Regex> = OnceLock::new();
static RE_PREFIXED: OnceLock<Regex> = OnceLock::new();
static RE_DISPLAYISH: OnceLock<Regex> = OnceLock::new();
static RE_SHAPE: OnceLock<Regex> = OnceLock::new();

fn looks_like_display_const(s: &str) -> bool {
    let upper = re(&RE_UPPER, r"^[A-Z][A-Z0-9_]{2,40}$");
    let prefixed = re(&RE_PREFIXED, r"^[A-Z][A-Z0-9]{1,6}_[A-Za-z0-9_]{2,40}$");
    let disp = re(
        &RE_DISPLAYISH,
        r"(?i)MFCD|MFD|DDI|AMPCD|MPCD|IFEI|UFC|DED|VDI|HSD|TID|DDD|ECMD|HUD|CDU|RWR|EHSI|ODU|SCREEN|DISPLAY|ABRIS|SHKVAL|EKRAN|PCN|PVI|TGP|CMFD|PAD|TSD|IHADSS|DSCG|EUFD|CMSP|ARC1|HEADUP",
    );
    (upper.is_match(s) || prefixed.is_match(s)) && disp.is_match(s)
}

fn walk_lua(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk_lua(&p, out),
            Ok(t) if t.is_file() => {
                if p.extension().map(|x| x.eq_ignore_ascii_case("lua")).unwrap_or(false) {
                    out.push(p)
                }
            }
            _ => {}
        }
    }
}

/// Viewport names passed as literals to try_find_assigned_viewport in this (comment-free) text.
pub fn viewport_calls(text: &str) -> Vec<String> {
    let call = re(&RE_CALL, r"try_find_assigned_viewport\s*\(([^)]*)\)");
    let lit = re(&RE_LIT, r#"["']([^"']+)["']"#);
    let mut out: Vec<String> = vec![];
    for c in call.captures_iter(text) {
        for l in lit.captures_iter(&c[1]) {
            if !out.contains(&l[1].to_string()) {
                out.push(l[1].to_string());
            }
        }
    }
    out
}

pub fn scan_module(dir: &Path, source: &str) -> Module {
    let base = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut m = Module { id: base.clone(), name: base, folder: dir.display().to_string(), source: source.into(), ..Default::default() };
    if let Ok(b) = fs::read(dir.join("entry.lua")) {
        if !is_compiled_lua(&b) {
            let s = strip_lua_comments(&String::from_utf8_lossy(&b));
            if let Some(c) = re(&RE_DECL, r#"declare_plugin\s*\(\s*["']([^"']+)["']"#).captures(&s) {
                m.id = c[1].to_string();
            }
            if let Some(c) = re(&RE_DISP, r#"displayName\s*=\s*_?\(?\s*["']([^"']+)["']"#).captures(&s) {
                m.name = c[1].to_string();
            }
        }
    }
    let mut files = vec![];
    walk_lua(dir, &mut files);
    files.sort();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let call = re(&RE_CALL, r"try_find_assigned_viewport\s*\(([^)]*)\)");
    let lit = re(&RE_LIT, r#"["']([^"']+)["']"#);
    let shape = re(&RE_SHAPE, r"update_screenspace_diplacement\s*\(([^)]*)\)");
    for p in files {
        let Ok(b) = fs::read(&p) else { continue };
        if b.len() > 8 << 20 {
            continue;
        }
        m.lua_files += 1;
        let rel = p.strip_prefix(dir).unwrap_or(&p).display().to_string();
        if is_compiled_lua(&b) {
            m.compiled += 1;
            if !b.windows(26).any(|w| w == b"try_find_assigned_viewport") {
                continue;
            }
            for s in bin_strings(&b, 3) {
                let s = s.trim().to_string();
                if looks_like_display_const(&s) && !seen.contains_key(&s) {
                    seen.insert(s.clone(), m.viewports.len());
                    m.viewports.push(Viewport { name: s, sure: false, file: rel.clone(), line: 0, aspect: None });
                }
            }
            continue;
        }
        let text = strip_lua_comments(&String::from_utf8_lossy(&b));
        for c in call.captures_iter(&text) {
            let whole = c.get(0).unwrap();
            let pre = &text[whole.start().saturating_sub(12)..whole.start()];
            if pre.contains("function") {
                continue;
            }
            let line = text[..whole.start()].matches('\n').count() + 1;
            let lits: Vec<String> = lit.captures_iter(&c[1]).map(|x| x[1].to_string()).collect();
            if lits.is_empty() {
                m.dynamic += 1;
                continue;
            }
            // the shape set just before this call in the same script
            let aspect = shape.captures_iter(&text[..whole.start()]).last().and_then(|c| crate::aspects::from_script_call(&c[1]));
            for name in lits {
                let v = Viewport { name: name.clone(), sure: true, file: rel.clone(), line, aspect };
                match seen.get(&name) {
                    Some(&i) => {
                        if !m.viewports[i].sure {
                            m.viewports[i] = v;
                        }
                    }
                    None => {
                        seen.insert(name, m.viewports.len());
                        m.viewports.push(v);
                    }
                }
            }
        }
    }
    m.viewports.sort_by(|a, b| a.name.cmp(&b.name));
    m
}

pub fn scan_all(install: &Path, saved: &Path) -> Vec<Module> {
    let mut roots: Vec<(PathBuf, &str)> = vec![];
    if !install.as_os_str().is_empty() {
        roots.push((install.join("Mods").join("aircraft"), "Mods"));
        roots.push((install.join("CoreMods").join("aircraft"), "CoreMods"));
    }
    if !saved.as_os_str().is_empty() {
        roots.push((saved.join("Mods").join("aircraft"), "Saved Games"));
    }
    let mut mods = vec![];
    for (r, src) in roots {
        let Ok(rd) = fs::read_dir(&r) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
        dirs.sort();
        for d in dirs {
            mods.push(scan_module(&d, src));
        }
    }
    mods.sort_by_key(|m| (m.viewports.is_empty(), m.name.to_lowercase()));
    mods
}

// ---------------------------------------------------------------- Monitor Setup files

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// a cockpit view (Center, Left, Right…): its viewDx, the turn of the view in screen widths
    #[serde(default)]
    pub dx: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct SetupFile {
    pub file: String,
    pub path: PathBuf,
    pub in_saved: bool,
    pub name: String,
    pub viewports: Vec<Rect>,
    /// Some(reason) when the file cannot be taken over (formulas, extra cameras, per-aircraft logic)
    pub not_importable: Option<&'static str>,
}

static RE_NAME: OnceLock<Regex> = OnceLock::new();
static RE_TOPBLOCK: OnceLock<Regex> = OnceLock::new();
static RE_ALIAS: OnceLock<Regex> = OnceLock::new();
static RE_NUMKV: OnceLock<Regex> = OnceLock::new();

fn parse_rect_body(name: &str, body: &str) -> (Option<Rect>, bool) {
    let kv = re(&RE_NUMKV, r"(\w+)\s*=\s*([^,;\n}]+)");
    let (mut r, mut got, mut exact) = (Rect { name: name.into(), x: 0., y: 0., w: 0., h: 0., dx: None }, 0, true);
    for c in kv.captures_iter(body) {
        let k = c[1].to_lowercase();
        let v = c[2].trim();
        let f = v.parse::<f64>();
        let slot = match k.as_str() {
            "x" => &mut r.x,
            "y" => &mut r.y,
            "width" => &mut r.w,
            "height" => &mut r.h,
            _ => continue,
        };
        got += 1;
        match f {
            Ok(f) => *slot = f,
            Err(_) => exact = false,
        }
    }
    if got >= 4 {
        (Some(r), exact)
    } else {
        (None, exact)
    }
}

/// Names DDM gives the cockpit views: Center, then Left / Right, Left2 / Right2… outwards.
pub fn is_view_name(n: &str) -> bool {
    if n == "Center" {
        return true;
    }
    let rest = n.strip_prefix("Left").or_else(|| n.strip_prefix("Right"));
    match rest {
        Some("") => true,
        Some(d) => d.parse::<u8>().is_ok_and(|k| (2..=9).contains(&k)),
        None => false,
    }
}

/// View name for a monitor `offset` places from the centre one (−1 = Left, 2 = Right2).
pub fn view_name(offset: i32) -> String {
    let k = offset.unsigned_abs();
    let side = if offset < 0 { "Left" } else { "Right" };
    match k {
        0 => "Center".into(),
        1 => side.into(),
        _ => format!("{side}{k}"),
    }
}

static RE_VIEWDX: OnceLock<Regex> = OnceLock::new();

pub fn parse_setup(path: &Path, in_saved: bool) -> SetupFile {
    let mut sf = SetupFile { file: path.file_name().unwrap_or_default().to_string_lossy().into(), path: path.into(), in_saved, ..Default::default() };
    let Ok(b) = fs::read(path) else {
        sf.not_importable = Some("unreadable");
        return sf;
    };
    let s = strip_lua_comments(&String::from_utf8_lossy(&b));
    if let Some(c) = re(&RE_NAME, r#"(?m)^\s*name\s*=\s*_?\(?\s*['"]([^'"]+)['"]"#).captures(&s) {
        sf.name = c[1].to_string();
    }
    if s.contains("reconfigure_for_unit") || s.contains("displays[") || s.contains("displays [") {
        sf.not_importable = Some("per_aircraft");
    }
    let mut exact = true;
    let vp_range = find_block(&s, "Viewports");
    if let Some((a, z)) = vp_range {
        let inner = &s[a + 1..z - 1];
        let mut count = 0;
        for c in re(&RE_TOPBLOCK, r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*\{([^{}]*)\}").captures_iter(inner) {
            // Center and the side views DDM writes (Left, Right…) are read; any other camera is not
            if !is_view_name(&c[1]) {
                count += 1;
                continue;
            }
            let (r, e) = parse_rect_body(&c[1], &c[2]);
            exact &= e;
            if let Some(mut r) = r {
                let dx = re(&RE_VIEWDX, r"viewDx\s*=\s*(-?[0-9]+(?:\.[0-9]+)?)\b").captures(&c[2]).and_then(|d| d[1].parse::<f64>().ok());
                // no viewDx written: the side the name says (Left = −1, Right2 = 2)
                let by_name = || {
                    let (sign, rest) = if let Some(r) = c[1].strip_prefix("Left") { (-1.0, r) } else if let Some(r) = c[1].strip_prefix("Right") { (1.0, r) } else { (0.0, "") };
                    sign * rest.parse::<f64>().unwrap_or(1.0)
                };
                r.dx = Some(dx.unwrap_or_else(by_name));
                sf.viewports.push(r);
            }
        }
        if count > 0 && sf.not_importable.is_none() {
            sf.not_importable = Some("cameras");
        }
    }
    let mut tables: BTreeMap<String, Rect> = BTreeMap::new();
    let mut order: Vec<String> = vec![];
    for c in re(&RE_TOPBLOCK, r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*\{([^{}]*)\}").captures_iter(&s) {
        let pos = c.get(0).unwrap().start();
        if let Some((a, z)) = vp_range {
            if pos >= a && pos < z {
                continue;
            }
        }
        if depth_at(&s, pos) != 0 {
            continue;
        }
        let name = c[1].to_string();
        if name == "Viewports" || name == "Center" {
            continue;
        }
        let (r, e) = parse_rect_body(&name, &c[2]);
        if let Some(r) = r {
            exact &= e;
            order.push(name.clone());
            tables.insert(name, r);
        }
    }
    // aliases: RIGHT_MFCD = Shkval
    for c in re(&RE_ALIAS, r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*([A-Za-z_][A-Za-z0-9_]*)\s*;?\s*$").captures_iter(&s) {
        let (a, b) = (c[1].to_string(), c[2].to_string());
        if ["UIMainView", "GU_MAIN_VIEWPORT", "_", "name", "Description"].contains(&a.as_str()) {
            continue;
        }
        if let Some(r) = tables.get(&b).cloned() {
            order.push(a.clone());
            tables.insert(a.clone(), Rect { name: a, ..r });
        }
    }
    for n in order {
        if let Some(r) = tables.remove(&n) {
            sf.viewports.push(r);
        }
    }
    if !exact && sf.not_importable.is_none() {
        sf.not_importable = Some("formulas");
    }
    if !sf.viewports.iter().any(|v| v.name == "Center") && sf.not_importable.is_none() {
        sf.not_importable = Some("no_center");
    }
    sf
}

pub fn list_setups(install: &Path, saved: &Path) -> Vec<SetupFile> {
    let mut out = vec![];
    for (dir, in_saved) in [(saved.join("Config").join("MonitorSetup"), true), (install.join("Config").join("MonitorSetup"), false)] {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("lua")).unwrap_or(false)).collect();
        v.sort();
        for p in v {
            out.push(parse_setup(&p, in_saved));
        }
    }
    out
}

static RE_IDENT: OnceLock<Regex> = OnceLock::new();
pub fn is_ident(s: &str) -> bool {
    re(&RE_IDENT, r"^[A-Za-z_][A-Za-z0-9_]*$").is_match(s)
}

/// Lua keywords and globals a viewport name must never overwrite in the MonitorSetup file.
const LUA_TAKEN: [&str; 46] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    "_", "_G", "_ENV", "name", "Description", "Viewports", "UIMainView", "GU_MAIN_VIEWPORT", "os", "io", "string", "table", "math", "debug", "package", "require", "dofile", "load", "loadstring", "loadfile", "print", "pairs", "ipairs", "setmetatable",
];

/// A name usable as a DCS viewport in a MonitorSetup file.
pub fn is_viewport_name(s: &str) -> bool {
    is_ident(s) && s.len() <= 64 && !LUA_TAKEN.contains(&s)
}

fn lua_str(s: &str) -> String {
    let s: String = s.chars().map(|c| if c == '\r' || c == '\n' { ' ' } else { c }).collect();
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

pub const MAX_DIM: i64 = 16384; // D3D11 texture limit

/// Size the DCS window must have to contain every viewport (origin = primary monitor top-left).
pub fn required_size(rects: &[Rect]) -> (i64, i64) {
    let w = rects.iter().map(|r| (r.x + r.w).round() as i64).max().unwrap_or(0);
    let h = rects.iter().map(|r| (r.y + r.h).round() as i64).max().unwrap_or(0);
    (w, h)
}

pub fn generate_setup(name: &str, rects: &[Rect], stamp: &str) -> Res<String> {
    let center = rects.iter().find(|r| r.name == "Center").ok_or("err_no_center")?;
    let ri = |v: f64| v.round() as i64;
    for r in rects {
        if !is_viewport_name(&r.name) {
            return Err(format!("err_bad_name:{}", r.name));
        }
        if ri(r.x) < 0 || ri(r.y) < 0 {
            return Err(format!("err_negative:{}", r.name));
        }
        if ri(r.w) <= 0 || ri(r.h) <= 0 {
            return Err(format!("err_zero:{}", r.name));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for r in rects {
        if !seen.insert(r.name.as_str()) {
            return Err(format!("err_duplicate:{}", r.name));
        }
    }
    let (w, h) = required_size(rects);
    if w > MAX_DIM || h > MAX_DIM {
        return Err("err_too_big".into());
    }
    let mut o = String::new();
    o += &format!("-- Generated by DCS Display Mapper {} — {}\n", env!("CARGO_PKG_VERSION"), stamp);
    o += "_ = function(p) return p end\n";
    o += &format!("name = _({})\n", lua_str(name));
    o += &format!("Description = {}\n\n", lua_str("Generated by DCS Display Mapper"));
    // cockpit views: Center, plus Left / Right… when the cockpit spans several monitors
    let _ = center;
    let mut views: Vec<&Rect> = rects.iter().filter(|r| r.name == "Center" || (r.dx.is_some() && is_view_name(&r.name))).collect();
    views.sort_by(|a, b| a.dx.unwrap_or(0.0).total_cmp(&b.dx.unwrap_or(0.0)));
    o += "Viewports = {\n";
    for v in &views {
        let (vw, vh) = (ri(v.w), ri(v.h));
        let dx = v.dx.unwrap_or(0.0);
        let dx = if dx == dx.round() { format!("{}", dx as i64) } else { format!("{dx:.4}") };
        o += &format!("  {} = {{\n    x = {},\n    y = {},\n    width = {vw},\n    height = {vh},\n    viewDx = {dx},\n    viewDy = 0,\n    aspect = {vw} / {vh},\n  }},\n", v.name, ri(v.x), ri(v.y));
    }
    o += "}\n\n";
    let mut extra: Vec<Rect> = vec![];
    // Heatblur F-4E: the DSCG exports need a companion F4E_Dscg_Tv viewport (1x1 is enough)
    if !rects.iter().any(|r| r.name == "F4E_Dscg_Tv") {
        if let Some(r) = rects.iter().find(|r| r.name.starts_with("F4E_Dscg_")) {
            extra.push(Rect { name: "F4E_Dscg_Tv".into(), x: r.x, y: r.y + r.h - 1.0, w: 1.0, h: 1.0, dx: None });
        }
    }
    for r in rects.iter().filter(|r| !views.iter().any(|v| v.name == r.name)).chain(extra.iter()) {
        o += &format!("{} = {{ x = {}, y = {}, width = {}, height = {} }}\n", r.name, ri(r.x), ri(r.y), ri(r.w), ri(r.h));
    }
    o += "\nUIMainView = Viewports.Center\nGU_MAIN_VIEWPORT = Viewports.Center\n";
    Ok(o)
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// File stem allowed for our setup file. Refuses Windows device names and ED's stock presets.
pub fn sanitize_stem(stem: &str, install: &Path) -> Res<String> {
    let s: String = stem.trim().trim_end_matches(".lua").chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if s.is_empty() || s.chars().all(|c| c == '_') {
        return Err("err_bad_file".into());
    }
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&s)) {
        return Err("err_reserved_file".into());
    }
    let stock = install.join("Config").join("MonitorSetup");
    if let Ok(rd) = fs::read_dir(stock) {
        for e in rd.flatten() {
            if let Some(n) = e.path().file_stem() {
                if n.to_string_lossy().eq_ignore_ascii_case(&s) {
                    return Err("err_stock_file".into());
                }
            }
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------- options.lua / appSettings.lua

#[derive(Clone, Debug, Default)]
pub struct DcsOptions {
    pub found: bool,
    pub monitor_setup: String,
    pub width: i64,
    pub height: i64,
    pub full_screen: String,
}

pub fn options_path(saved: &Path) -> PathBuf {
    saved.join("Config").join("options.lua")
}
pub fn app_settings_path(saved: &Path) -> PathBuf {
    saved.join("Config").join("appSettings.lua")
}

pub fn read_options(saved: &Path) -> DcsOptions {
    let mut o = DcsOptions::default();
    let Ok(s) = fs::read_to_string(options_path(saved)) else { return o };
    let Some((a, z)) = find_block(&s, r#"["graphics"]"#) else { return o };
    let blk = &s[a..z];
    o.found = true;
    o.monitor_setup = get_opt(blk, "multiMonitorSetup").unwrap_or_default();
    o.width = get_opt(blk, "width").and_then(|v| v.parse().ok()).unwrap_or(0);
    o.height = get_opt(blk, "height").and_then(|v| v.parse().ok()).unwrap_or(0);
    o.full_screen = get_opt(blk, "fullScreen").unwrap_or_default();
    o
}

/// DCS window position and size remembered in appSettings.lua (x, y, w, h), DCS 2.8+.
pub fn read_placement(saved: &Path) -> Option<(i64, i64, i64, i64)> {
    let s = fs::read_to_string(app_settings_path(saved)).ok()?;
    let (a, z) = find_block(&s, "windowPlacement")?;
    let blk = &s[a..z];
    let g = |k: &str| get_opt(blk, k).and_then(|v| v.parse::<i64>().ok());
    Some((g("x")?, g("y")?, g("w")?, g("h")?))
}

/// Keys of options.lua["graphics"] owned by the app (restores only touch these).
pub const OPTION_KEYS: [&str; 5] = ["multiMonitorSetup", "width", "height", "fullScreen", "aspect"];
pub const PLACEMENT_KEYS: [&str; 4] = ["x", "y", "w", "h"];

fn fmt_aspect(w: i64, h: i64) -> String {
    let a = w as f64 / h as f64;
    let s = format!("{a:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn options_values(stem: &str, w: i64, h: i64) -> Vec<(&'static str, String)> {
    vec![
        ("multiMonitorSetup", format!("\"{stem}\"")),
        ("width", w.to_string()),
        ("height", h.to_string()),
        ("fullScreen", "false".into()),
        ("aspect", fmt_aspect(w, h)),
    ]
}

/// Apply key/values inside the block that follows `block_key` of file content `s`.
pub fn patch_block(s: &str, block_key: &str, vals: &[(&str, String)]) -> Option<String> {
    let (a, z) = find_block(s, block_key)?;
    let mut blk = s[a..z].to_string();
    for (k, v) in vals {
        blk = set_opt(&blk, k, v);
    }
    Some(format!("{}{}{}", &s[..a], blk, &s[z..]))
}

/// Values (raw Lua text) of `keys` in the block of `s`.
pub fn block_values(s: &str, block_key: &str, keys: &[&'static str]) -> Vec<(&'static str, String)> {
    let Some((a, z)) = find_block(s, block_key) else { return vec![] };
    let blk = &s[a..z];
    let mut out = vec![];
    for k in keys {
        for c in key_re(k).captures_iter(blk) {
            if depth_at(blk, c.get(0).unwrap().start()) == 1 {
                out.push((*k, c[1].trim().to_string()));
                break;
            }
        }
    }
    out
}

/// Monitors as DCS itself measured them (appSettings.lua "monitors" table, DCS 2.8+): (left, top, width, height).
pub fn dcs_monitors(saved: &Path) -> Vec<(i64, i64, i64, i64)> {
    let Ok(s) = fs::read_to_string(app_settings_path(saved)) else { return vec![] };
    let mut out = vec![];
    let mut from = 0;
    while let Some(rel) = s[from..].find("rcMonitor") {
        let i = from + rel;
        from = i + 9;
        let Some(open) = s[i..].find('{').map(|o| o + i) else { break };
        let Some(close) = s[open..].find('}').map(|c| c + open) else { break };
        let blk = format!("{{{}}}", &s[open + 1..close]);
        let g = |k: &str| get_opt(&blk, k).and_then(|v| v.parse::<i64>().ok());
        if let (Some(l), Some(t), Some(r), Some(b)) = (g("left"), g("top"), g("right"), g("bottom")) {
            out.push((l, t, r - l, b - t));
        }
    }
    out
}

// ---------------------------------------------------------------- backup journal

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JournalEntry {
    pub id: u64,
    pub group: u64,
    pub time: String,
    pub kind: String,   // setup | options | appSettings
    pub action: String, // save | apply | restore
    pub target: String,
    pub backup: String,
    pub created: bool,
}

pub fn journal_dir(saved: &Path) -> PathBuf {
    saved.join("Config").join("DCS-Display-Mapper")
}

pub fn load_journal(saved: &Path) -> Res<Vec<JournalEntry>> {
    let p = journal_dir(saved).join("journal.json");
    match fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("err_journal:{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("err_journal:{}: {e}", p.display())),
    }
}

fn save_journal(saved: &Path, j: &[JournalEntry]) -> Res<()> {
    let d = journal_dir(saved);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    write_atomic(&d.join("journal.json"), serde_json::to_string_pretty(j).unwrap().as_bytes())
}

pub fn new_group(saved: &Path) -> Res<u64> {
    Ok(load_journal(saved)?.iter().map(|e| e.group).max().unwrap_or(0) + 1)
}

/// Copy `target` (if it exists) into the backup folder and record it. Call before writing.
pub fn backup_before(saved: &Path, target: &Path, kind: &str, action: &str, group: u64, stamp: &str) -> Res<JournalEntry> {
    let mut j = load_journal(saved)?;
    let dir = journal_dir(saved).join("backups");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let id = j.last().map(|e| e.id + 1).unwrap_or(1);
    let mut e = JournalEntry { id, group, time: stamp.into(), kind: kind.into(), action: action.into(), target: target.display().to_string(), backup: String::new(), created: false };
    match fs::read(target) {
        Ok(b) => {
            let fname = format!("{id:04}_{}", target.file_name().unwrap_or_default().to_string_lossy());
            let bp = dir.join(fname);
            write_atomic(&bp, &b)?;
            e.backup = bp.display().to_string();
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => e.created = true,
        Err(err) => return Err(err.to_string()),
    }
    j.push(e.clone());
    save_journal(saved, &j)?;
    Ok(e)
}

fn block_key_for(kind: &str) -> Option<(&'static str, &'static [&'static str])> {
    match kind {
        "options" => Some((r#"["graphics"]"#, &OPTION_KEYS)),
        "appSettings" => Some(("windowPlacement", &PLACEMENT_KEYS)),
        _ => None,
    }
}

/// Put `e.target` back as it was before entry `e`. DCS settings files only get the app's own keys back.
fn restore_entry(saved: &Path, e: &JournalEntry, group: u64, stamp: &str) -> Res<String> {
    let target = Path::new(&e.target);
    if e.created {
        backup_before(saved, target, &e.kind, "restore", group, stamp)?;
        match fs::remove_file(target) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.to_string()),
        }
        return Ok(format!("deleted:{}", e.target));
    }
    let old = fs::read(&e.backup).map_err(|_| format!("err_backup_missing:{}", e.backup))?;
    if let Some((bk, keys)) = block_key_for(&e.kind) {
        let old_s = String::from_utf8_lossy(&old).into_owned();
        let cur = fs::read_to_string(target).unwrap_or_default();
        let vals = block_values(&old_s, bk, keys);
        let new = if cur.is_empty() || find_block(&old_s, bk).is_none() {
            Some(old_s.clone())
        } else {
            // keys the app added (absent before) are removed, the others get their old value back
            patch_block(&cur, bk, &vals).and_then(|patched| {
                let (a, z) = find_block(&patched, bk)?;
                let mut blk = patched[a..z].to_string();
                for k in keys.iter().filter(|k| !vals.iter().any(|(vk, _)| vk == *k)) {
                    blk = remove_opt(&blk, k);
                }
                Some(format!("{}{}{}", &patched[..a], blk, &patched[z..]))
            })
        };
        let new = new.ok_or_else(|| format!("err_block:{}", e.target))?;
        backup_before(saved, target, &e.kind, "restore", group, stamp)?;
        write_atomic(target, new.as_bytes())?;
        return Ok(format!("restored:{}", e.target));
    }
    backup_before(saved, target, &e.kind, "restore", group, stamp)?;
    write_atomic(target, &old)?;
    Ok(format!("restored:{}", e.target))
}

pub fn restore_group(saved: &Path, group: u64, stamp: &str) -> Res<Vec<String>> {
    let j = load_journal(saved)?;
    let entries: Vec<JournalEntry> = j.into_iter().filter(|e| e.group == group).collect();
    if entries.is_empty() {
        return Err("err_nothing".into());
    }
    let g = new_group(saved)?;
    let mut done = vec![];
    for e in entries {
        done.push(restore_entry(saved, &e, g, stamp)?);
    }
    Ok(done)
}

/// Every file the app ever touched back to its state before the first change.
pub fn restore_originals(saved: &Path, stamp: &str) -> Res<Vec<String>> {
    let j = load_journal(saved)?;
    let mut first: BTreeMap<String, JournalEntry> = BTreeMap::new();
    for e in j {
        first.entry(e.target.to_lowercase()).or_insert(e);
    }
    if first.is_empty() {
        return Err("err_nothing".into());
    }
    let g = new_group(saved)?;
    let mut done = vec![];
    for e in first.values() {
        done.push(restore_entry(saved, e, g, stamp)?);
    }
    Ok(done)
}

/// Copy of the DCS configuration as it was before this app ever touched it, made at the first launch
/// in `dest_root` (%APPDATA%\DCS-Display-Mapper). Files the app already changed are taken from the
/// journal's first backup (their true original). Returns (folder, files copied).
pub fn original_backup(saved: &Path, dest_root: &Path, stamp: &str) -> Res<(PathBuf, usize)> {
    let cfg = saved.join("Config");
    if !cfg.is_dir() {
        return Err("err_no_saved".into());
    }
    let digits: String = stamp.chars().filter(|c| c.is_ascii_digit()).collect();
    let dest = dest_root.join(format!("DCS-original-config_{}", digits.get(..14).unwrap_or(&digits)));
    // the journal knows the original content of the files the app already changed
    let mut first: BTreeMap<String, JournalEntry> = BTreeMap::new();
    for e in load_journal(saved).unwrap_or_default() {
        first.entry(e.target.to_lowercase()).or_insert(e);
    }
    let mut files: Vec<PathBuf> = vec![cfg.join("options.lua"), app_settings_path(saved)];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
    }
    walk(&cfg.join("MonitorSetup"), &mut files);
    walk(&cfg.join("Input"), &mut files);
    let mut n = 0;
    let mut notes = vec![];
    for f in &files {
        let rel = f.strip_prefix(&cfg).unwrap_or(f);
        let to = dest.join("Config").join(rel);
        let original = match first.get(&f.display().to_string().to_lowercase()) {
            Some(e) if e.created => {
                notes.push(format!("{} : created by DCS Display Mapper (did not exist before) / créé par DCS Display Mapper (n'existait pas avant)", rel.display()));
                continue;
            }
            Some(e) => fs::read(&e.backup).ok(),
            None => None,
        };
        let bytes = match original {
            Some(b) => b,
            None => match fs::read(f) {
                Ok(b) => b,
                Err(_) => continue,
            },
        };
        fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        write_atomic(&to, &bytes)?;
        n += 1;
    }
    let readme = format!(
        "DCS Display Mapper — {stamp}\r\n\r\n\
FR : copie de ta configuration DCS d'origine (avant toute modification par DCS Display Mapper).\r\n\
Source : {src}\r\n\
Contenu : Config\\options.lua, Config\\appSettings.lua, Config\\MonitorSetup, Config\\Input ({n} fichiers).\r\n\
Pour tout remettre à la main : ferme DCS, copie le dossier Config d'ici par-dessus {src}.\r\n\
Plus simple : dans l'application, Fichier > Sauvegardes et restauration > Revenir à la configuration d'origine de DCS.\r\n\r\n\
EN: copy of your original DCS configuration (before any change by DCS Display Mapper).\r\n\
Source: {src}\r\n\
Content: Config\\options.lua, Config\\appSettings.lua, Config\\MonitorSetup, Config\\Input ({n} files).\r\n\
To put everything back by hand: close DCS, copy the Config folder from here over {src}.\r\n\
Easier: in the app, File > Backups and restore > Revert DCS to its original configuration.\r\n{extra}",
        src = cfg.display(),
        extra = if notes.is_empty() { String::new() } else { format!("\r\n{}\r\n", notes.join("\r\n")) }
    );
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    write_atomic(&dest.join("LISEZMOI - README.txt"), readme.as_bytes())?;
    Ok((dest, n))
}

// ---------------------------------------------------------------- save / apply

pub struct ApplyResult {
    pub setup_path: PathBuf,
    pub width: i64,
    pub height: i64,
    pub group: u64,
    pub app_settings_patched: bool,
}

/// Write the Monitor Setup file; with `apply`, also options.lua and appSettings.lua.
/// Everything is validated before anything is written.
/// `rects` are relative to the DCS window, `origin` is where that window starts on the Windows desktop
/// (primary monitor = 0,0; negative when pictures sit left of / above it), `size` its size.
#[allow(clippy::too_many_arguments)]
pub fn save_or_apply(saved: &Path, install: &Path, stem: &str, name: &str, rects: &[Rect], origin: (i64, i64), size: (i64, i64), apply: bool, dcs_running: bool, stamp: &str) -> Res<ApplyResult> {
    if saved.as_os_str().is_empty() || !saved.is_dir() {
        return Err("err_no_saved".into());
    }
    if apply && dcs_running {
        return Err("err_dcs_running".into());
    }
    let stem = sanitize_stem(stem, install)?;
    let lua = generate_setup(name, rects, stamp)?;
    let (rw, rh) = required_size(rects);
    let (w, h) = (size.0.max(rw), size.1.max(rh));
    if rects.iter().any(|r| r.x.round() < 0.0 || r.y.round() < 0.0) {
        return Err("err_negative".into());
    }
    if apply {
        let s = fs::read_to_string(options_path(saved)).map_err(|_| "err_no_options".to_string())?;
        if find_block(&s, r#"["graphics"]"#).is_none() {
            return Err("err_no_graphics".into());
        }
    }
    let group = new_group(saved)?;
    let dir = saved.join("Config").join("MonitorSetup");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(format!("{stem}.lua"));
    backup_before(saved, &p, "setup", if apply { "apply" } else { "save" }, group, stamp)?;
    write_atomic(&p, lua.replace('\n', "\r\n").as_bytes())?;
    let mut app_settings_patched = false;
    if apply {
        let op = options_path(saved);
        let s = fs::read_to_string(&op).map_err(|e| e.to_string())?;
        let new = patch_block(&s, r#"["graphics"]"#, &options_values(&stem, w, h)).ok_or("err_no_graphics")?;
        backup_before(saved, &op, "options", "apply", group, stamp)?;
        write_atomic(&op, new.as_bytes())?;
        // DCS 2.8+ remembers its window position: put it where the layout starts
        let ap = app_settings_path(saved);
        if let Ok(s) = fs::read_to_string(&ap) {
            let vals = vec![("x", origin.0.to_string()), ("y", origin.1.to_string()), ("w", w.to_string()), ("h", h.to_string())];
            if let Some(new) = patch_block(&s, "windowPlacement", &vals) {
                if new != s {
                    backup_before(saved, &ap, "appSettings", "apply", group, stamp)?;
                    write_atomic(&ap, new.as_bytes())?;
                    app_settings_patched = true;
                }
            }
        }
    }
    Ok(ApplyResult { setup_path: p, width: w, height: h, group, app_settings_patched })
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ddm-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn w(p: &Path, s: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }
    const OPT: &str = "options = {\r\n\t[\"VR\"] = {\r\n\t\t[\"width\"] = 111,\r\n\t},\r\n\t[\"graphics\"] = {\r\n\t\t[\"aspect\"] = 1.7777777777778,\r\n\t\t[\"fullScreen\"] = true,\r\n\t\t[\"height\"] = 2160,\r\n\t\t[\"nested\"] = {\r\n\t\t\t[\"width\"] = 5,\r\n\t\t},\r\n\t\t[\"multiMonitorSetup\"] = \"1camera\",\r\n\t\t[\"visibRange\"] = \"High\",\r\n\t\t[\"width\"] = 3840,\r\n\t},\r\n\t[\"sound\"] = {\r\n\t\t[\"name\"] = \"a}b\",\r\n\t},\r\n}\r\n";
    const APPSET: &str = "settings = {\n\t[\"windowPlacement\"] = {\n\t\t[\"h\"] = 1080,\n\t\t[\"w\"] = 1920,\n\t\t[\"x\"] = -32000,\n\t\t[\"y\"] = -32000,\n\t},\n\t[\"monitors\"] = {\n\t\t[1] = {\n\t\t\t[\"rcMonitor\"] = {\n\t\t\t\t[\"bottom\"] = 1440,\n\t\t\t\t[\"left\"] = 0,\n\t\t\t\t[\"right\"] = 2560,\n\t\t\t\t[\"top\"] = 0,\n\t\t\t},\n\t\t},\n\t},\n}\n";

    #[test]
    fn comments_are_ignored_by_scan() {
        let d = tmp("scan");
        w(&d.join("M/entry.lua"), b"declare_plugin(\"M1\", { displayName = _(\"My Jet\"), })");
        w(&d.join("M/Cockpit/a.lua"), b"try_find_assigned_viewport(\"LEFT_MFCD\") -- try_find_assigned_viewport(\"OLD\")\n--[[ try_find_assigned_viewport(\"BLOCK\") ]]\nlocal s = \"-- not a comment\"\ntry_find_assigned_viewport(\"F14_VDI\", \"CENTER_MFCD\")\ntry_find_assigned_viewport(vp)\nfunction try_find_assigned_viewport(a,b) end\n");
        w(&d.join("M/Cockpit/b.lua"), b"try_find_assigned_viewport(\"LEFT_MFCD\")\n");
        w(&d.join("M/Cockpit/s1.lua"), b"update_screenspace_diplacement(115/78,true)\ntry_find_assigned_viewport(\"ED_KA50_Shkval\")\n");
        w(&d.join("M/Cockpit/s2.lua"), b"update_screenspace_diplacement(SelfWidth/SelfHeight,false)\ntry_find_assigned_viewport(\"ED_KA50_ABRIS\")\n");
        let mut bc = b"\x1bLJ\x02\x00\x00".to_vec();
        bc.extend_from_slice(b"\x00try_find_assigned_viewport\x00\x07F4E_Dscg_Pilot\x00\x02LOCAL_CONST\x00F14_DDD\x00");
        w(&d.join("M/Cockpit/c.lua"), &bc);
        let m = scan_module(&d.join("M"), "Mods");
        let names: Vec<_> = m.viewports.iter().map(|v| (v.name.as_str(), v.sure)).collect();
        assert_eq!(m.id, "M1");
        assert_eq!(m.name, "My Jet");
        assert_eq!(names, vec![("CENTER_MFCD", true), ("ED_KA50_ABRIS", true), ("ED_KA50_Shkval", true), ("F14_DDD", false), ("F14_VDI", true), ("F4E_Dscg_Pilot", false), ("LEFT_MFCD", true)]);
        let asp = |n: &str| m.viewports.iter().find(|v| v.name == n).unwrap().aspect;
        assert_eq!(asp("ED_KA50_Shkval"), Some(115.0 / 78.0));
        assert_eq!(asp("ED_KA50_ABRIS"), None);
        assert_eq!(asp("F14_VDI"), None);
        assert_eq!(m.viewports.iter().find(|v| v.name == "F14_VDI").unwrap().line, 4);
        assert_eq!(m.dynamic, 1);
    }

    #[test]
    fn original_backup_uses_journal_originals() {
        let d = std::env::temp_dir().join(format!("ddm-orig-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let saved = d.join("SG");
        let cfg = saved.join("Config");
        fs::create_dir_all(cfg.join("Input/F-14B/joystick")).unwrap();
        fs::create_dir_all(cfg.join("MonitorSetup")).unwrap();
        fs::write(cfg.join("options.lua"), "ORIGINAL").unwrap();
        fs::write(cfg.join("Input/F-14B/joystick/Stick {AAAAAAAA-0000-0000-0000-000000000001}.diff.lua"), "x").unwrap();
        // the app changed options.lua and created a setup file
        let g = new_group(&saved).unwrap();
        backup_before(&saved, &cfg.join("options.lua"), "options", "apply", g, "t").unwrap();
        backup_before(&saved, &cfg.join("MonitorSetup/DDM_cockpit.lua"), "setup", "apply", g, "t").unwrap();
        fs::write(cfg.join("options.lua"), "CHANGED").unwrap();
        fs::write(cfg.join("MonitorSetup/DDM_cockpit.lua"), "ddm").unwrap();
        let (dest, n) = original_backup(&saved, &d.join("APPDATA"), "2026-12-06 22:40:00").unwrap();
        assert_eq!(fs::read_to_string(dest.join("Config/options.lua")).unwrap(), "ORIGINAL");
        assert!(!dest.join("Config/MonitorSetup/DDM_cockpit.lua").exists());
        assert!(dest.join("Config/Input/F-14B/joystick/Stick {AAAAAAAA-0000-0000-0000-000000000001}.diff.lua").exists());
        assert_eq!(n, 2);
        assert!(fs::read_to_string(dest.join("LISEZMOI - README.txt")).unwrap().contains("DDM_cockpit.lua"));
    }

    #[test]
    fn options_patch_and_owned_key_restore() {
        let d = tmp("opt");
        let saved = d.join("SG");
        w(&options_path(&saved), OPT.as_bytes());
        w(&app_settings_path(&saved), APPSET.as_bytes());
        let install = d.join("I");
        w(&install.join("Config/MonitorSetup/1Camera.lua"), b"x");
        let rects = vec![
            Rect { name: "Center".into(), x: 0., y: 0., w: 3840., h: 2160., dx: None },
            Rect { name: "LEFT_MFCD".into(), x: 456., y: 2160., w: 799.6, h: 800., dx: None },
        ];
        // stock preset name refused, nothing written
        assert_eq!(save_or_apply(&saved, &install, "1camera", "n", &rects, (0, 0), (0, 0), true, false, "t").err().unwrap(), "err_stock_file");
        assert!(load_journal(&saved).unwrap().is_empty());
        assert!(save_or_apply(&saved, &install, "x", "n", &rects, (0, 0), (0, 0), true, true, "t").is_err(), "DCS running");
        let r = save_or_apply(&saved, &install, "DDM_cockpit", "Cockpit\r\n+ exports", &rects, (0, 0), (0, 0), true, false, "t").unwrap();
        assert_eq!((r.width, r.height), (3840, 2960));
        assert!(r.app_settings_patched);
        let lua = fs::read_to_string(&r.setup_path).unwrap();
        assert!(lua.contains("LEFT_MFCD = { x = 456, y = 2160, width = 800, height = 800 }"), "rounded");
        assert!(lua.contains("name = _('Cockpit  + exports')"));
        let o = fs::read_to_string(options_path(&saved)).unwrap();
        for want in ["[\"multiMonitorSetup\"] = \"DDM_cockpit\"", "[\"width\"] = 3840,", "[\"height\"] = 2960,", "[\"fullScreen\"] = false,", "[\"aspect\"] = 1.297297,", "[\"width\"] = 111", "[\"width\"] = 5,", "\"a}b\""] {
            assert!(o.contains(want), "missing {want}\n{o}");
        }
        let a = fs::read_to_string(app_settings_path(&saved)).unwrap();
        assert!(a.contains("[\"x\"] = 0,") && a.contains("[\"y\"] = 0,") && a.contains("[\"h\"] = 2960,"));
        assert_eq!(dcs_monitors(&saved), vec![(0, 0, 2560, 1440)]);
        // the user changes another DCS setting afterwards; restoring must keep it
        let o2 = o.replace("\"High\"", "\"Ultra\"");
        fs::write(options_path(&saved), &o2).unwrap();
        let done = restore_originals(&saved, "t2").unwrap();
        assert_eq!(done.len(), 3);
        let o3 = fs::read_to_string(options_path(&saved)).unwrap();
        assert!(o3.contains("\"Ultra\""), "foreign setting kept");
        assert!(o3.contains("[\"multiMonitorSetup\"] = \"1camera\"") && o3.contains("[\"fullScreen\"] = true") && o3.contains("[\"height\"] = 2160,") && o3.contains("1.7777777777778"));
        assert!(!r.setup_path.exists(), "created file removed");
        assert!(fs::read_to_string(app_settings_path(&saved)).unwrap().contains("-32000"));
        // monitor left of the primary: window placed at the origin, size from the layout
        let r = save_or_apply(&saved, &install, "DDM_cockpit", "n", &rects, (-600, -100), (4440, 3060), true, false, "t3").unwrap();
        assert_eq!((r.width, r.height), (4440, 3060));
        assert_eq!(read_placement(&saved), Some((-600, -100, 4440, 3060)));
        let neg = vec![Rect { name: "Center".into(), x: -1., y: 0., w: 10., h: 10., dx: None }];
        assert_eq!(save_or_apply(&saved, &install, "DDM_cockpit", "n", &neg, (0, 0), (0, 0), false, false, "t4").err().unwrap().starts_with("err_negative"), true);
    }

    #[test]
    fn restore_removes_keys_added_by_the_app() {
        let d = tmp("addedkeys");
        let saved = d.join("SG");
        let orig = "options = {\n\t[\"graphics\"] = {\n\t\t[\"fullScreen\"] = true,\n\t\t[\"height\"] = 1080,\n\t\t[\"multiMonitorSetup\"] = \"1camera\",\n\t\t[\"width\"] = 1920,\n\t},\n}\n";
        w(&options_path(&saved), orig.as_bytes());
        let rects = vec![Rect { name: "Center".into(), x: 0., y: 0., w: 1920., h: 1080., dx: None }];
        save_or_apply(&saved, &d, "a", "n", &rects, (0, 0), (0, 0), true, false, "t").unwrap();
        assert!(fs::read_to_string(options_path(&saved)).unwrap().contains("aspect"));
        restore_originals(&saved, "t").unwrap();
        assert_eq!(fs::read_to_string(options_path(&saved)).unwrap(), orig);
    }

    #[test]
    fn corrupt_journal_blocks_writes() {
        let d = tmp("journal");
        let saved = d.join("SG");
        w(&options_path(&saved), OPT.as_bytes());
        w(&journal_dir(&saved).join("journal.json"), b"{broken");
        let rects = vec![Rect { name: "Center".into(), x: 0., y: 0., w: 10., h: 10., dx: None }];
        assert!(save_or_apply(&saved, &d, "a", "n", &rects, (0, 0), (0, 0), false, false, "t").err().unwrap().starts_with("err_journal"));
        assert!(!saved.join("Config/MonitorSetup/a.lua").exists());
    }

    #[test]
    fn generate_validates() {
        let c = Rect { name: "Center".into(), x: 0., y: 0., w: 100., h: 100., dx: None };
        assert!(generate_setup("n", &[c.clone(), Rect { name: "A".into(), x: -1., y: 0., w: 5., h: 5., dx: None }], "t").unwrap_err().starts_with("err_negative"));
        assert!(generate_setup("n", &[c.clone(), Rect { name: "bad name".into(), x: 0., y: 0., w: 5., h: 5., dx: None }], "t").is_err());
        assert!(generate_setup("n", &[c.clone(), Rect { name: "A".into(), x: 0., y: 0., w: 20000., h: 5., dx: None }], "t").unwrap_err() == "err_too_big");
        let l = generate_setup("n", &[c, Rect { name: "F4E_Dscg_Pilot".into(), x: 10., y: 100., w: 50., h: 50., dx: None }], "t").unwrap();
        assert!(l.contains("F4E_Dscg_Tv = { x = 10, y = 149, width = 1, height = 1 }"));
    }

    #[test]
    fn parse_setups() {
        let d = tmp("parse");
        let p = d.join("a.lua");
        w(&p, b"_ = function(p) return p; end\nname = _('Mine')\nViewports = {\n Center = { x = 0; y = 0; width = 3840; height = 2160; viewDx = 0; viewDy = 0; aspect = 3840/2160 }\n}\nLEFT_MFCD = { x = 456, y = 2160, width = 800, height = 800 }\nShkval = { x = 2456, y = 2160, width = 800, height = 800 }\nRIGHT_MFCD = Shkval\nUIMainView = Viewports.Center\n");
        let s = parse_setup(&p, true);
        assert_eq!(s.name, "Mine");
        assert!(s.not_importable.is_none(), "{:?}", s.not_importable);
        let n: Vec<_> = s.viewports.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(n, vec!["Center", "LEFT_MFCD", "Shkval", "RIGHT_MFCD"]);
        let p2 = d.join("b.lua");
        w(&p2, b"Viewports = {\n Left = { x = 0; y = 0; width = 100; height = 100; },\n Center = { x = 100; y = 0; width = 100; height = 100; },\n}\n");
        // DCS's own side views (Left, Center…) are read as cockpit views; other cameras are not
        let sf2 = parse_setup(&p2, false);
        assert_eq!(sf2.not_importable, None);
        assert_eq!(sf2.viewports.iter().find(|v| v.name == "Left").unwrap().dx, Some(-1.0));
        let p4 = d.join("cam.lua");
        w(&p4, b"Viewports = {\n Center = { x = 0; y = 0; width = 100; height = 100; },\n Mirror = { x = 100; y = 0; width = 100; height = 100; },\n}\n");
        assert_eq!(parse_setup(&p4, false).not_importable, Some("cameras"));
        let p3 = d.join("c.lua");
        w(&p3, b"Viewports = {\n Center = { x = 0; y = 0; width = screen.width; height = screen.height; }\n}\n");
        assert_eq!(parse_setup(&p3, false).not_importable, Some("formulas"));
    }

    #[test]
    fn variant_and_stems() {
        let d = tmp("variant");
        w(&d.join("I/dcs_variant.txt"), b"openbeta\r\n");
        assert_eq!(variant_saved(&d.join("I"), &d.join("SG")), Some(d.join("SG").join("DCS.openbeta")));
        assert_eq!(sanitize_stem("My Setup.lua", &d).unwrap(), "My_Setup");
        assert!(sanitize_stem("con", &d).is_err());
    }
}

#[cfg(test)]
mod name_guard {
    #[test]
    fn viewport_names_cannot_hijack_lua() {
        for bad in ["end", "os", "Viewports", "UIMainView", "_", "a b", "x=1", "1abc", ""] {
            assert!(!super::is_viewport_name(bad), "{bad}");
        }
        assert!(super::is_viewport_name("F14_VDI") && super::is_viewport_name("LEFT_MFCD"));
    }
}
