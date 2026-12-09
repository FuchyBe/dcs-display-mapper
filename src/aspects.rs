//! Real proportions (width / height) of exported displays. DCS stretches each picture to its
//! viewport, so a frame of the wrong shape distorts the display.
//!
//! Where a value comes from, by priority:
//! 1. the pilot's own correction (remembered in the settings),
//! 2. the display's script in the DCS files (`update_screenspace_diplacement(115/78, …)`),
//! 3. the table below (known values; "approx" ones still need a check in the cockpit),
//! 4. unknown: square, flagged "to check".

use std::collections::BTreeMap;
use std::sync::RwLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// corrected by the pilot
    User,
    /// read in the display's script in DCS
    Dcs,
    /// known value
    Known,
    /// approximate value, to confirm in the cockpit
    Approx,
}

#[derive(Default)]
struct Ctx {
    user: BTreeMap<String, f32>,
    dcs: BTreeMap<String, f32>,
}

static CTX: RwLock<Option<Ctx>> = RwLock::new(None);

fn key(n: &str) -> String {
    n.to_ascii_uppercase()
}

/// Pilot corrections (from the settings).
pub fn set_user(m: &BTreeMap<String, f32>) {
    let mut g = CTX.write().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Ctx::default).user = m.iter().filter(|(_, a)| valid(**a)).map(|(k, a)| (key(k), *a)).collect();
}

/// Values found in the DCS scripts (from the module scan).
pub fn set_dcs<'a>(it: impl IntoIterator<Item = (&'a str, f32)>) {
    let mut g = CTX.write().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Ctx::default).dcs = it.into_iter().filter(|(_, a)| valid(*a)).map(|(k, a)| (key(k), a)).collect();
}

pub fn valid(a: f32) -> bool {
    a.is_finite() && (0.1..=10.0).contains(&a)
}

/// Real width / height of the display `name`, and where it comes from (None = unknown).
pub fn lookup(name: &str) -> Option<(f32, Source)> {
    let k = key(name);
    if let Some(g) = CTX.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if let Some(a) = g.user.get(&k) {
            return Some((*a, Source::User));
        }
        if let Some(a) = g.dcs.get(&k) {
            return Some((*a, Source::Dcs));
        }
    }
    table(&k)
}

/// The shape DDM would use without the pilot's own value.
pub fn base_lookup(name: &str) -> Option<(f32, Source)> {
    let k = key(name);
    if let Some(a) = CTX.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|g| g.dcs.get(&k).copied()) {
        return Some((a, Source::Dcs));
    }
    table(&k)
}

/// One shape for a frame holding these displays: the shape most of them share (within 3 %; a
/// tie goes to the first one listed). `mixed` = the frame holds displays of different shapes.
pub fn for_names(names: &[String]) -> Option<(f32, bool)> {
    let known: Vec<f32> = names.iter().filter(|n| n.as_str() != "Center").filter_map(|n| lookup(n)).map(|(a, _)| a).collect();
    let same = |a: f32, b: f32| (a / b - 1.0).abs() <= 0.03;
    let mut best = *known.first()?;
    let mut best_n = 0;
    for &a in &known {
        let n = known.iter().filter(|&&b| same(a, b)).count();
        if n > best_n {
            (best, best_n) = (a, n);
        }
    }
    let mixed = known.iter().any(|&a| !same(a, best));
    Some((best, mixed))
}

/// Built-in table (upper-case names).
fn table(k: &str) -> Option<(f32, Source)> {
    use Source::*;
    let exact: &[(&str, f32, Source)] = &[
        // Ka-50: ED's own script declares the Shkval 115/78
        ("SHKVAL", 115.0 / 78.0, Known),
        ("ED_KA50_SHKVAL", 115.0 / 78.0, Known),
        // Ka-50: portrait screen, value to confirm in the cockpit
        ("ABRIS", 3.0 / 4.0, Approx),
        ("ED_KA50_ABRIS", 3.0 / 4.0, Approx),
        // F-14 RIO ECMD: 1 high for 1.219 wide gives a round picture (pilots' measurement)
        ("F14_ECMD", 1.21928, Approx),
    ];
    if let Some((_, a, s)) = exact.iter().find(|(n, _, _)| *n == k) {
        return Some((*a, *s));
    }
    let toks: Vec<&str> = k.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let has = |t: &str| toks.contains(&t);
    if k.starts_with("JF17") || k.starts_with("JF_17") {
        return None; // JF-17 screens are not square
    }
    // multifunction displays (A-10C script says 1.0; F-16, F/A-18, AH-64, F-15E, AV-8B are square)
    if ["MFCD", "MFD", "DDI", "AMPCD", "MPCD", "MPD"].iter().any(|t| has(t)) {
        return Some((1.0, Known));
    }
    // round scopes in a square
    if has("TID") || has("RWR") {
        return Some((1.0, Known));
    }
    if has("ECMD") {
        return Some((1.21928, Approx));
    }
    if has("EUFD") {
        return Some((2.0, Approx));
    }
    if has("VDI") || has("HSD") {
        return Some((1.0, Approx));
    }
    None
}

/// "w:h" text for a ratio (simple fractions when close, else 1.47:1).
pub fn ratio_text(a: f32) -> String {
    for (w, h) in [(1, 1), (4, 3), (3, 4), (5, 4), (4, 5), (16, 9), (9, 16), (16, 10), (10, 16), (2, 1), (1, 2), (3, 2), (2, 3), (5, 6), (6, 5), (3, 1)] {
        if (a / (w as f32 / h as f32) - 1.0).abs() < 0.005 {
            return format!("{w}:{h}");
        }
    }
    if a >= 1.0 {
        format!("{a:.2}:1")
    } else {
        format!("1:{:.2}", 1.0 / a)
    }
}

/// Parses "4:3", "4/3", "1.33", "115x78".
pub fn parse_ratio(s: &str) -> Option<f32> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(|c| c == ':' || c == '/' || c == 'x' || c == 'X' || c == '×').map(str::trim).collect();
    let a = match parts.as_slice() {
        [one] => one.parse::<f32>().ok()?,
        [w, h] => w.parse::<f32>().ok()? / h.parse::<f32>().ok()?,
        _ => return None,
    };
    valid(a).then_some(a)
}

/// `update_screenspace_diplacement(<number>[/<number>], …)`: the shape ED gives the display.
pub fn from_script_call(args: &str) -> Option<f32> {
    let first = args.split(',').next()?.trim();
    let num = |t: &str| -> Option<f32> {
        let t = t.trim();
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        t.parse().ok()
    };
    let a = match first.split_once('/') {
        Some((w, h)) => num(w)? / num(h)?,
        None => num(first)?,
    };
    valid(a).then_some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_and_priority() {
        assert_eq!(table("LEFT_MFCD").unwrap().0, 1.0);
        assert!(table("JF17_LEFT_MFCD").is_none());
        assert!((table("SHKVAL").unwrap().0 - 1.474).abs() < 0.01);
        assert!(table("ABRIS").unwrap().0 < 1.0);
        assert!(table("F14_DDD").is_none());
        assert!(table("RIGHT_MFCD_X").is_some());
        assert!(table("MFCDX").is_none());
        set_dcs([("Foo_Screen", 2.0)]);
        assert_eq!(lookup("FOO_SCREEN"), Some((2.0, Source::Dcs)));
        let mut u = BTreeMap::new();
        u.insert("abris".to_string(), 0.8);
        set_user(&u);
        assert_eq!(lookup("ABRIS"), Some((0.8, Source::User)));
        assert_eq!(base_lookup("ABRIS"), Some((0.75, Source::Approx)));
        set_user(&BTreeMap::new());
        let (a, mixed) = for_names(&["ABRIS".into(), "RIGHT_MFCD".into()]).unwrap();
        assert!(a < 1.0 && mixed);
        let (a, mixed) = for_names(&["ABRIS".into(), "F14_HSD".into(), "RIGHT_MFCD".into()]).unwrap();
        assert!(a == 1.0 && mixed);
        assert!(!for_names(&["LEFT_MFCD".into(), "F14_TID".into()]).unwrap().1);
    }

    #[test]
    fn parsing() {
        assert_eq!(from_script_call("115/78,true"), Some(115.0 / 78.0));
        assert_eq!(from_script_call("1.0,disposition == 'L'"), Some(1.0));
        assert_eq!(from_script_call("SelfWidth/SelfHeight,false"), None);
        assert_eq!(from_script_call("zoom_value"), None);
        assert_eq!(from_script_call("0"), None);
        assert_eq!(parse_ratio("4:3"), Some(4.0 / 3.0));
        assert_eq!(parse_ratio("3 / 4"), Some(0.75));
        assert_eq!(parse_ratio("1,5"), Some(1.5));
        assert_eq!(parse_ratio("0:0"), None);
        assert_eq!(ratio_text(115.0 / 78.0), "1.47:1");
        assert_eq!(ratio_text(0.75), "3:4");
        assert_eq!(ratio_text(1.21928), "1.22:1");
    }
}
