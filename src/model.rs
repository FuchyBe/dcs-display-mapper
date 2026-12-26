//! Layout model: slots (exported displays) placed on monitors, roles, auto layout, warnings,
//! import from DCS files, configuration export/import. Coordinates = Windows desktop pixels,
//! the primary monitor is at (0,0) like in DCS.

use crate::dcs::{Module, Rect, SetupFile};
use crate::platform::Monitor;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Slot {
    pub id: u32,
    pub names: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub lock: bool,
    pub aspect: f32,
    pub enabled: bool,
    /// a cockpit view (Center, or Left / Right… when the cockpit spans several monitors)
    pub center: bool,
    /// black frame inside the slot, per side: left, top, right, bottom (px)
    #[serde(default)]
    pub margin: [f32; 4],
    /// cockpit view only: how far the view turns, in screen widths (DCS viewDx; Left = −1)
    #[serde(default)]
    pub view_dx: f32,
}

impl Slot {
    /// Where DCS draws the picture: the slot minus its black frame; with a locked shape the
    /// picture keeps its aspect and is centred (the rest stays black).
    pub fn image(&self) -> (f32, f32, f32, f32) {
        let [ml, mt, mr, mb] = self.margin;
        let (x, y) = (self.x + ml, self.y + mt);
        let w = (self.w - ml - mr).max(10.0);
        let h = (self.h - mt - mb).max(10.0);
        if !self.lock || self.center {
            return (x, y, w, h);
        }
        let iw = w.min(h * self.aspect);
        let ih = iw / self.aspect;
        ((x + (w - iw) / 2.0).round(), (y + (h - ih) / 2.0).round(), iw.round(), ih.round())
    }
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.w, self.h)
    }
    pub fn role(&self) -> Role {
        if self.center {
            return Role::Main;
        }
        self.names.iter().map(|n| role_of(n)).find(|r| *r != Role::Other).unwrap_or(Role::Other)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub name: String,
    pub filename: String,
    pub aircraft: BTreeMap<String, bool>, // module id -> used (missing = used)
    pub slots: Vec<Slot>,
    /// cockpit view on several monitors
    #[serde(default)]
    pub views: Views,
}

/// How the cockpit view covers several monitors.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Views {
    /// one wide picture over all of them (else one view per monitor, each turned to its side)
    #[serde(default)]
    pub stretched: bool,
    /// width of the frame between two screens, in pixels of the screen (bezel compensation)
    #[serde(default)]
    pub bezel: f32,
    /// monitor holding the centre view (none: the middle one)
    #[serde(default)]
    pub center: Option<String>,
    /// turn of the views on the left / right, in screen widths per screen (1 = DCS's own 3-screen
    /// setup, right for side screens at a steep angle; less for side screens closer to flat)
    #[serde(default = "one")]
    pub angle_left: f32,
    #[serde(default = "one")]
    pub angle_right: f32,
}

fn one() -> f32 {
    1.0
}

impl Default for Views {
    fn default() -> Self {
        Views { stretched: false, bezel: 0.0, center: None, angle_left: 1.0, angle_right: 1.0 }
    }
}

impl Default for Layout {
    fn default() -> Self {
        Layout { name: "Cockpit + exports".into(), filename: "DDM_cockpit".into(), aircraft: BTreeMap::new(), slots: vec![], views: Views::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Left,
    Right,
    Center,
    Other,
}

/// Role from `_`-separated tokens (never substrings: BRIGHTNESS is not "right").
pub fn role_of(name: &str) -> Role {
    let u = name.to_uppercase();
    match u.as_str() {
        "F14_VDI" | "SHKVAL" | "A4E_RADAR" | "MFDL" | "F4E_DSCG_PILOT" => return Role::Left,
        "F14_HSD" | "ABRIS" | "MFDR" | "F4E_DSCG_WSO" => return Role::Right,
        "AMPCD" | "CENTER_MFCD" => return Role::Center,
        "F14_TID" | "F14_DDD" | "F14_ECMD" | "F4E_DSCG_TV" => return Role::Other,
        _ => {}
    }
    let toks: Vec<&str> = u.split('_').collect();
    let has = |set: &[&str]| toks.iter().any(|t| set.contains(t));
    if has(&["CENTER", "CENTRE", "CMFCD", "CMFD", "AMPCD"]) {
        Role::Center
    } else if has(&["LEFT", "L", "LMFCD", "LMFD", "MFDL", "LMFD"]) {
        Role::Left
    } else if has(&["RIGHT", "R", "RMFCD", "RMFD", "MFDR"]) {
        Role::Right
    } else {
        Role::Other
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl From<&Monitor> for MRect {
    fn from(m: &Monitor) -> Self {
        MRect { x: m.x as f32, y: m.y as f32, w: m.w as f32, h: m.h as f32 }
    }
}

/// Biggest size keeping the slot's aspect (if locked), centred in `m`.
pub fn fit_in(s: &mut Slot, m: MRect) {
    if !s.center && s.margin != [0.0; 4] {
        // framed display: the frame takes the whole area, the picture fits inside it
        s.x = m.x.round();
        s.y = m.y.round();
        s.w = m.w.round();
        s.h = m.h.round();
        return;
    }
    if !s.lock {
        s.x = m.x.round();
        s.y = m.y.round();
        s.w = m.w.round();
        s.h = m.h.round();
        s.aspect = s.w / s.h.max(1.0);
        return;
    }
    let w = m.w.min(m.h * s.aspect);
    let h = w / s.aspect;
    s.w = w.round();
    s.h = h.round();
    s.x = (m.x + (m.w - w) / 2.0).round();
    s.y = (m.y + (m.h - h) / 2.0).round();
}

pub fn next_id(l: &Layout) -> u32 {
    l.slots.iter().map(|s| s.id).max().unwrap_or(0) + 1
}

/// Take `name` out of a shared frame into its own frame, in the same place (the pilot then
/// moves it). Each part takes its display's real shape when known: as big as it fits in the
/// frame's monitor if the frame filled it in one direction, else inside the frame's place.
/// Returns the new frame's id, or None if the name is alone or not found.
pub fn detach(l: &mut Layout, slot: u32, name: &str, monitors: &[Monitor]) -> Option<u32> {
    let id = next_id(l);
    let src = l.slots.iter_mut().find(|s| s.id == slot && !s.center && s.names.len() > 1 && s.names.iter().any(|n| n == name))?;
    let orig = src.clone();
    src.names.retain(|n| n != name);
    let mut copy = orig.clone();
    copy.id = id;
    copy.names = vec![name.to_string()];
    refit_from(src, &orig, monitors);
    refit_from(&mut copy, &orig, monitors);
    l.slots.push(copy);
    Some(id)
}

/// Give every display of frame `slot` its own frame (see `detach`). Returns how many were created.
pub fn split_frame(l: &mut Layout, slot: u32, monitors: &[Monitor]) -> usize {
    let Some(orig) = l.slots.iter().find(|s| s.id == slot && !s.center && s.names.len() > 1).cloned() else { return 0 };
    let mut ids = vec![slot];
    for name in &orig.names[1..] {
        if let Some(id) = detach(l, slot, name, monitors) {
            ids.push(id);
        }
    }
    // every part from the frame as it was (not from the first part's new shape)
    for s in l.slots.iter_mut().filter(|s| ids.contains(&s.id)) {
        refit_from(s, &orig, monitors);
    }
    ids.len() - 1
}

/// Give every exported display its own frame. Returns how many frames were created.
pub fn split_all(l: &mut Layout, monitors: &[Monitor]) -> usize {
    let shared: Vec<u32> = l.slots.iter().filter(|s| !s.center && s.names.len() > 1).map(|s| s.id).collect();
    shared.into_iter().map(|id| split_frame(l, id, monitors)).sum()
}

/// `s` (a part of `orig`) gets its real shape, placed where `orig` was.
fn refit_from(s: &mut Slot, orig: &Slot, monitors: &[Monitor]) {
    (s.x, s.y, s.w, s.h, s.aspect, s.lock) = (orig.x, orig.y, orig.w, orig.h, orig.aspect, orig.lock);
    if !apply_real_aspect(s) || !s.enabled {
        return;
    }
    match filled_monitor(orig, monitors) {
        Some(m) => fit_in(s, m.into()),
        None => fit_in(s, MRect { x: orig.x, y: orig.y, w: orig.w, h: orig.h }),
    }
}

/// The monitor this frame fills from edge to edge in one direction, if any.
fn filled_monitor<'a>(s: &Slot, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    let near = |a: f32, b: f32| (a - b).abs() <= 2.0;
    let m = monitor_under(s, monitors).filter(|m| inside(s, m))?;
    let (mx, my, mw, mh) = (m.x as f32, m.y as f32, m.w as f32, m.h as f32);
    let full_w = near(s.x, mx) && near(s.x + s.w, mx + mw);
    let full_h = near(s.y, my) && near(s.y + s.h, my + mh);
    (full_w || full_h).then_some(m)
}

/// Give the frame the real shape of its displays (locked). False if the shape is unknown or the
/// frame is the main view / has a black frame of its own.
pub fn apply_real_aspect(s: &mut Slot) -> bool {
    if s.center || s.margin != [0.0; 4] {
        return false;
    }
    match crate::aspects::for_names(&s.names) {
        Some((a, _)) => {
            s.aspect = a;
            s.lock = true;
            true
        }
        None => false,
    }
}

/// Real shape applied, keeping the frame where it is: the biggest frame of that shape inside the
/// current one, centred. False if nothing changed.
pub fn reshape_in_place(s: &mut Slot) -> bool {
    let before = (s.x, s.y, s.w, s.h, s.aspect, s.lock);
    let area = MRect { x: s.x, y: s.y, w: s.w, h: s.h };
    if !apply_real_aspect(s) {
        return false;
    }
    fit_in(s, area);
    before != (s.x, s.y, s.w, s.h, s.aspect, s.lock)
}

/// Real shape applied from the inspector: a frame that fills its monitor in one direction (the
/// usual case) is refitted to the whole monitor; any other frame stays inside its current place.
pub fn reshape_on_monitor(s: &mut Slot, monitors: &[Monitor]) -> bool {
    let Some(m) = filled_monitor(s, monitors) else { return reshape_in_place(s) };
    let before = (s.x, s.y, s.w, s.h, s.aspect, s.lock);
    if !apply_real_aspect(s) {
        return false;
    }
    fit_in(s, m.into());
    before != (s.x, s.y, s.w, s.h, s.aspect, s.lock)
}

/// True when the frame's shape differs from the real one by more than 2 %.
pub fn wrong_shape(s: &Slot) -> Option<f32> {
    if s.center || s.margin != [0.0; 4] {
        return None;
    }
    let (a, _) = crate::aspects::for_names(&s.names)?;
    let cur = if s.lock { s.aspect } else { s.w / s.h.max(1.0) };
    ((cur / a - 1.0).abs() > 0.02).then_some(a)
}

/// Make sure each of these displays has a frame somewhere: a display with no frame at all
/// (removed, or its aircraft was unticked at the last automatic layout) is put back in
/// "Unplaced". Returns how many were added.
pub fn ensure_slots(l: &mut Layout, names: &[String]) -> usize {
    let mut n = 0;
    for name in names {
        if name == "Center" || l.slots.iter().any(|s| s.names.iter().any(|x| x == name)) {
            continue;
        }
        let mut s = new_slot(next_id(l), vec![name.clone()]);
        s.enabled = false;
        l.slots.push(s);
        n += 1;
    }
    n
}

/// A new frame, with the real shape of its displays when known (else square).
pub fn new_slot(id: u32, names: Vec<String>) -> Slot {
    let mut s = Slot { id, names, x: 0., y: 0., w: 400., h: 400., lock: true, aspect: 1.0, enabled: true, center: false, margin: [0.0; 4], view_dx: 0.0 };
    apply_real_aspect(&mut s);
    s.h = (s.w / s.aspect).round();
    s
}

/// Names exported by the aircraft the user selected.
pub fn selected_names(l: &Layout, modules: &[Module]) -> Vec<String> {
    let mut v: Vec<String> = modules.iter().filter(|m| l.aircraft.get(&m.id).copied().unwrap_or(true)).flat_map(|m| m.viewports.iter().map(|v| v.name.clone())).collect();
    v.sort();
    v.dedup();
    v
}

/// What a physical monitor is for, chosen by the user (none = guessed from its shape).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MonAttr {
    #[default]
    Auto,
    /// cockpit view
    Main,
    LeftMfd,
    RightMfd,
    /// centre MFD / MPCD / AMPCD
    CenterMfd,
    /// one wide screen holding both MFDs (left half / right half)
    LeftRight,
    /// secondary displays (TID, RWR, radios…)
    Others,
    /// never place anything on it
    Unused,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonAttrEntry {
    /// Windows monitor name (\\.\DISPLAYn)
    pub name: String,
    pub attr: MonAttr,
}

pub fn attr_of(attrs: &[MonAttrEntry], m: &Monitor) -> MonAttr {
    attrs.iter().find(|a| a.name == m.name).map(|a| a.attr).unwrap_or_default()
}

/// Center on the primary monitor, Left/Right on square side monitors, the rest unplaced
/// (or tiled on free monitors when `place_others`).
pub fn auto_layout(l: &mut Layout, monitors: &[Monitor], modules: &[Module], place_others: bool) {
    auto_layout_with(l, monitors, modules, place_others, &[]);
}

/// Same, following the monitor attributes the user set (MFD left/right/centre, others, unused);
/// monitors left on "Auto" are guessed from their shape.
pub fn auto_layout_with(l: &mut Layout, monitors: &[Monitor], modules: &[Module], place_others: bool, attrs: &[MonAttrEntry]) {
    let names = selected_names(l, modules);
    let mut id = 1;
    let mut slots = vec![];
    let at = |m: &Monitor| attr_of(attrs, m);
    let usable: Vec<&Monitor> = monitors.iter().filter(|m| at(m) != MonAttr::Unused).collect();
    let prim = usable.iter().copied().find(|m| at(m) == MonAttr::Main).or_else(|| usable.iter().copied().find(|m| m.primary)).or(usable.first().copied());
    // cockpit view: every monitor marked "Cockpit view" (else the primary)
    let mut view_mons: Vec<&Monitor> = usable.iter().copied().filter(|m| at(m) == MonAttr::Main).collect();
    if view_mons.is_empty() {
        view_mons.extend(prim);
    }
    let views = build_views(&view_mons, view_mons.iter().copied().find(|m| m.primary), &l.views, &mut id);
    slots.extend(views);
    let sec: Vec<&Monitor> = usable.iter().copied().filter(|m| !view_mons.contains(m)).collect();
    let with = |a: MonAttr| sec.iter().copied().find(|m| at(m) == a);
    let auto_sec: Vec<&Monitor> = sec.iter().copied().filter(|m| at(m) == MonAttr::Auto).collect();
    let mut squares: Vec<&Monitor> = auto_sec.iter().copied().filter(|m| {
        let a = m.w as f32 / m.h as f32;
        (0.8..=1.25).contains(&a)
    }).collect();
    squares.sort_by_key(|m| (m.x, m.y));
    let user_set = sec.iter().any(|m| matches!(at(m), MonAttr::LeftMfd | MonAttr::RightMfd | MonAttr::CenterMfd | MonAttr::LeftRight));
    let (mut lm, mut rm, mut cm) = (with(MonAttr::LeftMfd), with(MonAttr::RightMfd), with(MonAttr::CenterMfd));
    let lr = with(MonAttr::LeftRight);
    if !user_set {
        lm = squares.first().copied();
        rm = if squares.len() >= 2 { squares.last().copied() } else { None };
        cm = if squares.len() >= 3 { Some(squares[1]) } else { None };
    }
    let used: Vec<&Monitor> = [lm, rm, cm, lr].into_iter().flatten().collect();
    let others_mons: Vec<&Monitor> = sec.iter().copied().filter(|m| at(m) == MonAttr::Others).collect();
    let mut pool: Vec<&Monitor> = if others_mons.is_empty() { auto_sec.iter().copied().filter(|m| !used.contains(m)).collect() } else { others_mons.clone() };
    pool.sort_by_key(|m| -(m.w as i64 * m.h as i64));
    let place_others = place_others || !others_mons.is_empty();

    let by = |r: Role| -> Vec<String> { names.iter().filter(|n| role_of(n) == r).cloned().collect() };
    let place = |names: Vec<String>, area: Option<MRect>, slots: &mut Vec<Slot>, id: &mut u32| {
        if names.is_empty() {
            return;
        }
        let mut s = new_slot(*id, names);
        *id += 1;
        match area {
            Some(a) => fit_in(&mut s, a),
            None => s.enabled = false,
        }
        slots.push(s);
    };
    let half = |m: &Monitor, right: bool| MRect { x: m.x as f32 + if right { m.w as f32 / 2. } else { 0. }, y: m.y as f32, w: m.w as f32 / 2., h: m.h as f32 };
    if let Some(m) = lr {
        place(by(Role::Left), Some(half(m, false)), &mut slots, &mut id);
        place(by(Role::Right), Some(half(m, true)), &mut slots, &mut id);
    } else if user_set {
        place(by(Role::Left), lm.map(MRect::from), &mut slots, &mut id);
        place(by(Role::Right), rm.map(MRect::from), &mut slots, &mut id);
    } else if let Some(lm) = lm {
        place(by(Role::Left), Some(lm.into()), &mut slots, &mut id);
        let r_area = rm.map(MRect::from).or_else(|| if pool.is_empty() { None } else { Some(pool.remove(0).into()) });
        place(by(Role::Right), r_area, &mut slots, &mut id);
    } else if !pool.is_empty() {
        let m = pool.remove(0);
        place(by(Role::Left), Some(half(m, false)), &mut slots, &mut id);
        place(by(Role::Right), Some(half(m, true)), &mut slots, &mut id);
    } else {
        place(by(Role::Left), None, &mut slots, &mut id);
        place(by(Role::Right), None, &mut slots, &mut id);
    }
    let c_area = cm.map(MRect::from).or_else(|| if place_others && !user_set && !pool.is_empty() { Some(pool.remove(0).into()) } else { None });
    place(by(Role::Center), c_area, &mut slots, &mut id);

    let others: Vec<String> = by(Role::Other);
    let mut oslots: Vec<Slot> = others.into_iter().map(|n| {
        let s = new_slot(id, vec![n]);
        id += 1;
        s
    }).collect();
    if place_others && !pool.is_empty() && !oslots.is_empty() {
        let area: f32 = pool.iter().map(|m| m.w as f32 * m.h as f32).sum();
        let mut k = 0;
        let n_total = oslots.len();
        for (pi, m) in pool.iter().enumerate() {
            let n = if pi == pool.len() - 1 { n_total - k } else { ((n_total as f32) * m.w as f32 * m.h as f32 / area).round() as usize };
            let n = n.min(n_total - k);
            if n == 0 {
                continue;
            }
            let cols = ((n as f32 * m.w as f32 / m.h as f32).sqrt().round() as usize).max(1);
            let rows = n.div_ceil(cols);
            for i in 0..n {
                let cell = MRect { x: m.x as f32 + (i % cols) as f32 * m.w as f32 / cols as f32, y: m.y as f32 + (i / cols) as f32 * m.h as f32 / rows as f32, w: m.w as f32 / cols as f32, h: m.h as f32 / rows as f32 };
                fit_in(&mut oslots[k + i], cell);
            }
            k += n;
        }
    } else {
        for s in &mut oslots {
            s.enabled = false;
        }
    }
    slots.extend(oslots);
    l.slots = slots;
}

/// Monitor containing the slot centre, else the closest one.
pub fn monitor_under<'a>(s: &Slot, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    let (cx, cy) = (s.x + s.w / 2., s.y + s.h / 2.);
    monitors.iter().find(|m| cx >= m.x as f32 && cx < (m.x + m.w) as f32 && cy >= m.y as f32 && cy < (m.y + m.h) as f32).or_else(|| {
        monitors.iter().min_by(|a, b| {
            let d = |m: &Monitor| (m.x as f32 + m.w as f32 / 2. - cx).powi(2) + (m.y as f32 + m.h as f32 / 2. - cy).powi(2);
            d(a).total_cmp(&d(b))
        })
    })
}

pub fn inside(s: &Slot, m: &Monitor) -> bool {
    s.x >= m.x as f32 && s.y >= m.y as f32 && s.x + s.w <= (m.x + m.w) as f32 && s.y + s.h <= (m.y + m.h) as f32
}

/// Move/shrink a slot so it sits entirely on the monitor under it.
pub fn snap_into(s: &mut Slot, monitors: &[Monitor]) {
    let Some(m) = monitor_under(s, monitors) else { return };
    if s.w > m.w as f32 || s.h > m.h as f32 {
        fit_in(s, m.into());
        return;
    }
    s.x = s.x.clamp(m.x as f32, (m.x + m.w) as f32 - s.w).round();
    s.y = s.y.clamp(m.y as f32, (m.y + m.h) as f32 - s.h).round();
}

fn touches(s: &Slot, m: &Monitor) -> bool {
    s.x < (m.x + m.w) as f32 && s.x + s.w > m.x as f32 && s.y < (m.y + m.h) as f32 && s.y + s.h > m.y as f32
}

/// Top-left corner of the DCS window in Windows coordinates (primary monitor = 0,0).
/// It is (0,0) unless a picture sits on a monitor left of or above the primary one:
/// then the window starts there and every viewport is shifted accordingly.
pub fn origin(l: &Layout, monitors: &[Monitor]) -> (i64, i64) {
    let en: Vec<&Slot> = l.slots.iter().filter(|s| s.enabled).collect();
    let (mut x, mut y) = (0f32, 0f32);
    for s in &en {
        x = x.min(s.x);
        y = y.min(s.y);
    }
    for m in monitors.iter().filter(|m| en.iter().any(|s| touches(s, m))) {
        x = x.min(m.x as f32);
        y = y.min(m.y as f32);
    }
    (x.round() as i64, y.round() as i64)
}

/// Size of the DCS window: covers every placed slot and every monitor they touch, from `origin`.
pub fn resolution(l: &Layout, monitors: &[Monitor]) -> (i64, i64) {
    let en: Vec<&Slot> = l.slots.iter().filter(|s| s.enabled).collect();
    let mut w = 0f32;
    let mut h = 0f32;
    for s in &en {
        w = w.max(s.x + s.w);
        h = h.max(s.y + s.h);
    }
    for m in monitors.iter().filter(|m| en.iter().any(|s| touches(s, m))) {
        w = w.max((m.x + m.w) as f32);
        h = h.max((m.y + m.h) as f32);
    }
    let (ox, oy) = origin(l, monitors);
    ((w.round() as i64 - ox).max(0), (h.round() as i64 - oy).max(0))
}

/// Rects as written in the Lua file: relative to the DCS window (shifted by `origin`).
pub fn dcs_rects(l: &Layout, monitors: &[Monitor]) -> Vec<Rect> {
    let (ox, oy) = origin(l, monitors);
    rects(l).into_iter().map(|mut r| {
        r.x -= ox as f64;
        r.y -= oy as f64;
        r
    }).collect()
}

/// Cockpit view slots over these monitors: one Center for a single monitor (or the stretched
/// mode, over the box around them all); else one view per monitor, Center on the primary (or
/// the middle one), Left / Right… outwards, turned by one screen width plus the bezels.
pub fn build_views(mons: &[&Monitor], prim: Option<&Monitor>, v: &Views, id: &mut u32) -> Vec<Slot> {
    let mut mons: Vec<&Monitor> = mons.to_vec();
    mons.sort_by_key(|m| (m.x, m.y));
    let mut make = |name: String, r: MRect, dx: f32| {
        let mut c = new_slot(*id, vec![name]);
        *id += 1;
        c.center = true;
        c.lock = false;
        (c.x, c.y, c.w, c.h) = (r.x, r.y, r.w, r.h);
        c.aspect = r.w / r.h.max(1.0);
        c.view_dx = dx;
        c
    };
    if mons.is_empty() {
        return vec![make("Center".into(), MRect { x: 0., y: 0., w: 1920., h: 1080. }, 0.0)];
    }
    if mons.len() == 1 || v.stretched {
        let x0 = mons.iter().map(|m| m.x).min().unwrap_or(0);
        let y0 = mons.iter().map(|m| m.y).max().unwrap_or(0);
        let x1 = mons.iter().map(|m| m.x + m.w).max().unwrap_or(0);
        let y1 = mons.iter().map(|m| m.y + m.h).min().unwrap_or(0);
        // the box common to all of them: no part of the picture off a screen
        let r = MRect { x: x0 as f32, y: y0 as f32, w: (x1 - x0) as f32, h: (y1 - y0).max(1) as f32 };
        return vec![make("Center".into(), r, 0.0)];
    }
    // the centre view goes on the monitor chosen for it, else the middle one (with an even count,
    // the primary if it is one of the two in the middle, else the left one of them)
    let n = mons.len();
    let ci = v
        .center
        .as_ref()
        .and_then(|c| mons.iter().position(|m| m.name.eq_ignore_ascii_case(c)))
        .unwrap_or_else(|| {
            if n % 2 == 1 {
                n / 2
            } else {
                mons.iter().position(|m| Some(*m) == prim).filter(|&i| i == n / 2 || i + 1 == n / 2).unwrap_or(n / 2 - 1)
            }
        });
    let cw = mons[ci].w as f32;
    let step = 1.0 + v.bezel.max(0.0) / cw.max(1.0);
    mons.iter()
        .enumerate()
        .map(|(i, m)| {
            let off = i as i32 - ci as i32;
            let k = if off < 0 { v.angle_left } else { v.angle_right };
            make(crate::dcs::view_name(off), (*m).into(), off as f32 * step * k)
        })
        .collect()
}

/// Cockpit views over the monitors marked "Cockpit view" (none marked: the primary), replacing
/// the current ones. Exported displays are left where they are.
pub fn set_views(l: &mut Layout, monitors: &[Monitor], attrs: &[MonAttrEntry]) {
    let mut mons: Vec<&Monitor> = monitors.iter().filter(|m| attr_of(attrs, m) == MonAttr::Main).collect();
    let prim = monitors.iter().find(|m| m.primary).or(monitors.first());
    if mons.is_empty() {
        mons.extend(prim);
    }
    let prim = mons.iter().copied().find(|m| m.primary).or(mons.first().copied());
    let mut id = l.slots.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let views = build_views(&mons, prim, &l.views.clone(), &mut id);
    l.slots.retain(|s| !s.center);
    for (i, v) in views.into_iter().enumerate() {
        l.slots.insert(i, v);
    }
}

/// Monitors covered by a cockpit view (they get no black background or panel).
pub fn view_monitors<'a>(l: &Layout, monitors: &'a [Monitor]) -> Vec<&'a Monitor> {
    monitors
        .iter()
        .filter(|m| l.slots.iter().any(|s| s.enabled && s.center && s.x < (m.x + m.w) as f32 && s.x + s.w > m.x as f32 && s.y < (m.y + m.h) as f32 && s.y + s.h > m.y as f32))
        .collect()
}

/// Rebuilds the cockpit views over the monitors they cover now (after a change of mode or bezel).
pub fn rebuild_views(l: &mut Layout, monitors: &[Monitor]) {
    let mons: Vec<Monitor> = view_monitors(l, monitors).into_iter().cloned().collect();
    if mons.is_empty() {
        return;
    }
    let prim = mons.iter().find(|m| m.primary).or(mons.first());
    let refs: Vec<&Monitor> = mons.iter().collect();
    let mut id = l.slots.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let views = build_views(&refs, prim, &l.views.clone(), &mut id);
    l.slots.retain(|s| !s.center);
    for (i, v) in views.into_iter().enumerate() {
        l.slots.insert(i, v);
    }
}

/// Rects for the Lua file (one per name; the Center slot first).
pub fn rects(l: &Layout) -> Vec<Rect> {
    let mut out = vec![];
    for s in l.slots.iter().filter(|s| s.enabled) {
        let (ix, iy, iw, ih) = s.image();
        let r = |n: &str| Rect { name: n.into(), x: ix as f64, y: iy as f64, w: iw as f64, h: ih as f64, dx: None };
        if s.center {
            let name = s.names.first().filter(|n| crate::dcs::is_view_name(n)).cloned().unwrap_or_else(|| "Center".into());
            let mut v = r(&name);
            v.dx = Some(s.view_dx as f64);
            out.insert(0, v);
        } else {
            for n in &s.names {
                out.push(r(n));
            }
        }
    }
    out
}

/// Black background behind DCS (like Helios): the whole area of each secondary monitor that shows
/// a picture (or of every secondary monitor). DCS draws its pictures on top of it.
pub fn background_rects(l: &Layout, monitors: &[Monitor], all_secondary: bool) -> Vec<(f32, f32, f32, f32)> {
    monitors
        .iter()
        .filter(|m| !m.primary && !view_monitors(l, monitors).contains(m))
        .filter(|m| all_secondary || l.slots.iter().any(|s| s.enabled && !s.center && s.x < (m.x + m.w) as f32 && s.x + s.w > m.x as f32 && s.y < (m.y + m.h) as f32 && s.y + s.h > m.y as f32))
        .map(|m| (m.x as f32, m.y as f32, m.w as f32, m.h as f32))
        .collect()
}

/// Black masks over the secondary monitors except the pictures (not used by the app any more).
/// Black background "like Helios": every secondary monitor that shows a picture (or all of them)
/// is covered with black rectangles, except where DCS draws a picture. Returns the black rectangles.
pub fn mask_rects(l: &Layout, monitors: &[Monitor], all_secondary: bool) -> Vec<(f32, f32, f32, f32)> {
    let imgs: Vec<(f32, f32, f32, f32)> = l.slots.iter().filter(|s| s.enabled && !s.center).map(|s| s.image()).collect();
    let mut out = vec![];
    let views = view_monitors(l, monitors);
    for m in monitors.iter().filter(|m| !m.primary && !views.contains(m)) {
        let (mx, my, mw, mh) = (m.x as f32, m.y as f32, m.w as f32, m.h as f32);
        let inter: Vec<(f32, f32, f32, f32)> = imgs.iter().filter_map(|&(x, y, w, h)| {
            let (a, b) = (x.max(mx), y.max(my));
            let (c, d) = ((x + w).min(mx + mw), (y + h).min(my + mh));
            (c > a && d > b).then_some((a, b, c, d))
        }).collect();
        if inter.is_empty() && !all_secondary {
            continue;
        }
        // grid decomposition on every edge, then merge free cells row by row
        let mut xs = vec![mx, mx + mw];
        let mut ys = vec![my, my + mh];
        for &(a, b, c, d) in &inter {
            xs.extend([a, c]);
            ys.extend([b, d]);
        }
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        ys.sort_by(f32::total_cmp);
        ys.dedup();
        for j in 0..ys.len() - 1 {
            let mut run: Option<f32> = None;
            for i in 0..xs.len() - 1 {
                let (cx, cy) = ((xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0);
                let covered = inter.iter().any(|&(a, b, c, d)| cx > a && cx < c && cy > b && cy < d);
                match (covered, run) {
                    (false, None) => run = Some(xs[i]),
                    (true, Some(x0)) => {
                        out.push((x0, ys[j], xs[i] - x0, ys[j + 1] - ys[j]));
                        run = None;
                    }
                    _ => {}
                }
            }
            if let Some(x0) = run {
                out.push((x0, ys[j], xs[xs.len() - 1] - x0, ys[j + 1] - ys[j]));
            }
        }
    }
    // merge vertically identical neighbours to keep the number of windows low
    out.sort_by(|a, b| (a.0, a.2, a.1).partial_cmp(&(b.0, b.2, b.1)).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f32, f32, f32, f32)> = vec![];
    for r in out {
        if let Some(last) = merged.last_mut() {
            if last.0 == r.0 && last.2 == r.2 && (last.1 + last.3 - r.1).abs() < 0.5 {
                last.3 += r.3;
                continue;
            }
        }
        merged.push(r);
    }
    merged
}

#[derive(Clone, Debug, PartialEq)]
pub enum Warn {
    NoMonitors,
    NoCenter,
    Overflow(u32),
    PrimaryNotTopLeft,
    TooBig,
    /// Windows scaling differs from what DCS measured
    Dpi,
}

impl Warn {
    pub fn blocking(&self) -> bool {
        matches!(self, Warn::NoCenter | Warn::TooBig)
    }
    pub fn slot(&self) -> Option<u32> {
        match self {
            Warn::Overflow(i) => Some(*i),
            _ => None,
        }
    }
}

/// Visible part of a physical monitor (the bezel may hide its edges): margins in pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct VisibleArea {
    /// monitor_key(): name + resolution, so a new / changed monitor is detected
    pub key: String,
    /// false = 100 % of the screen
    pub custom: bool,
    /// left, top, right, bottom
    pub margins: [i32; 4],
    /// keep the monitor's proportions: only the top-left corner and the size are set
    #[serde(default)]
    pub lock: bool,
}

impl VisibleArea {
    /// (x, y, w, h) of the visible area in monitor pixels
    pub fn rect(&self, m: &Monitor) -> (i32, i32, i32, i32) {
        let [l, t, r, b] = self.margins;
        (l, t, m.w - l - r, m.h - t - b)
    }
    /// Set the area from its top-left corner and width; with `lock` the height follows the monitor's
    /// proportions. Everything is kept on the monitor, never smaller than a third of it.
    pub fn set_locked(&mut self, m: &Monitor, x: i32, y: i32, w: i32) {
        let ratio = m.h as f64 / m.w.max(1) as f64;
        let w = w.clamp((m.w / 3).max(16), m.w);
        let h = ((w as f64 * ratio).round() as i32).min(m.h);
        let x = x.clamp(0, m.w - w);
        let y = y.clamp(0, m.h - h);
        self.margins = [x, y, m.w - x - w, m.h - y - h];
    }
    /// Move only the top-left corner. Where the frame would leave the monitor (right or bottom),
    /// it shrinks instead of blocking: the right / bottom edge stays on the monitor's edge.
    pub fn move_corner(&mut self, m: &Monitor, x: i32, y: i32) {
        let ratio = m.h as f64 / m.w.max(1) as f64;
        let min_w = (m.w / 3).max(16);
        let min_h = (min_w as f64 * ratio).round() as i32;
        let x = x.clamp(0, m.w - min_w);
        let y = y.clamp(0, m.h - min_h);
        let (_, _, w, _) = self.rect(m);
        let fit_h = ((m.h - y) as f64 / ratio).floor() as i32;
        self.set_locked(m, x, y, w.min(m.w - x).min(fit_h));
    }
    /// Turn the lock on: the current width is kept, the height follows the proportions.
    pub fn lock_now(&mut self, m: &Monitor) {
        let (x, y, w, _) = self.rect(m);
        self.lock = true;
        self.set_locked(m, x, y, w);
    }
}

/// Monitors of the last "Apply" compared with the ones Windows has now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonitorDiff {
    /// not connected now
    pub missing: Vec<Monitor>,
    /// (then, now): the same monitor at another place or under another Windows name
    pub changed: Vec<(Monitor, Monitor)>,
}

/// Matches each monitor of `reference` with one of `now`: same Windows name and size first, then
/// the only unmatched monitor of the same size (Windows renumbers a monitor plugged in again).
pub fn compare_monitors(reference: &[Monitor], now: &[Monitor]) -> MonitorDiff {
    let mut used = vec![false; now.len()];
    let mut pair: Vec<Option<usize>> = vec![None; reference.len()];
    for (i, r) in reference.iter().enumerate() {
        if let Some(j) = now.iter().enumerate().position(|(j, n)| !used[j] && n.name.eq_ignore_ascii_case(&r.name) && n.w == r.w && n.h == r.h) {
            used[j] = true;
            pair[i] = Some(j);
        }
    }
    for (i, r) in reference.iter().enumerate() {
        if pair[i].is_some() {
            continue;
        }
        let same: Vec<usize> = (0..now.len()).filter(|&j| !used[j] && now[j].w == r.w && now[j].h == r.h).collect();
        let others = reference.iter().enumerate().filter(|(k, o)| pair[*k].is_none() && *k != i && o.w == r.w && o.h == r.h).count();
        if same.len() == 1 && others == 0 {
            used[same[0]] = true;
            pair[i] = Some(same[0]);
        }
    }
    // several monitors of the same size (identical screens Windows renumbered): same place first,
    // then left-to-right order when as many are left on both sides
    for i in 0..reference.len() {
        if pair[i].is_some() {
            continue;
        }
        let r = &reference[i];
        if let Some(j) = (0..now.len()).find(|&j| !used[j] && now[j].w == r.w && now[j].h == r.h && now[j].x == r.x && now[j].y == r.y) {
            used[j] = true;
            pair[i] = Some(j);
        }
    }
    let mut sizes: Vec<(i32, i32)> = reference.iter().enumerate().filter(|(i, _)| pair[*i].is_none()).map(|(_, r)| (r.w, r.h)).collect();
    sizes.dedup();
    for (w, h) in sizes {
        let mut refs: Vec<usize> = (0..reference.len()).filter(|&i| pair[i].is_none() && reference[i].w == w && reference[i].h == h).collect();
        let mut nows: Vec<usize> = (0..now.len()).filter(|&j| !used[j] && now[j].w == w && now[j].h == h).collect();
        if refs.len() == nows.len() && !refs.is_empty() {
            refs.sort_by_key(|&i| (reference[i].x, reference[i].y));
            nows.sort_by_key(|&j| (now[j].x, now[j].y));
            for (i, j) in refs.into_iter().zip(nows) {
                used[j] = true;
                pair[i] = Some(j);
            }
        }
    }
    let mut d = MonitorDiff::default();
    for (i, r) in reference.iter().enumerate() {
        match pair[i] {
            None => d.missing.push(r.clone()),
            Some(j) if now[j].x != r.x || now[j].y != r.y || !now[j].name.eq_ignore_ascii_case(&r.name) => d.changed.push((r.clone(), now[j].clone())),
            _ => {}
        }
    }
    d
}

/// Frames whose centre lies on this monitor (as it was).
pub fn slots_on(l: &Layout, m: &Monitor) -> Vec<u32> {
    l.slots
        .iter()
        .filter(|s| s.enabled)
        .filter(|s| {
            let (cx, cy) = (s.x + s.w / 2.0, s.y + s.h / 2.0);
            cx >= m.x as f32 && cx < (m.x + m.w) as f32 && cy >= m.y as f32 && cy < (m.y + m.h) as f32
        })
        .map(|s| s.id)
        .collect()
}

/// Moves every frame with its monitor (positions taken before any move). Returns how many moved.
pub fn follow_monitors(l: &mut Layout, changed: &[(Monitor, Monitor)]) -> usize {
    let moves: Vec<(Vec<u32>, f32, f32)> = changed.iter().map(|(a, b)| (slots_on(l, a), (b.x - a.x) as f32, (b.y - a.y) as f32)).filter(|(_, dx, dy)| *dx != 0.0 || *dy != 0.0).collect();
    let mut n = 0;
    for (ids, dx, dy) in moves {
        for s in l.slots.iter_mut().filter(|s| ids.contains(&s.id)) {
            s.x += dx;
            s.y += dy;
            n += 1;
        }
    }
    n
}

pub fn monitor_key(m: &Monitor) -> String {
    format!("{}|{}x{}", m.name, m.w, m.h)
}

/// Monitors reduced to their visible area: every placement (automatic layout, fill, snapping, drops)
/// works on these, while the DCS window and the black background still use the physical monitors.
pub fn visible_monitors(monitors: &[Monitor], areas: &[VisibleArea]) -> Vec<Monitor> {
    monitors
        .iter()
        .map(|m| {
            let mut v = m.clone();
            if let Some(a) = areas.iter().find(|a| a.custom && a.key == monitor_key(m)) {
                let [l, t, r, b] = a.margins.map(|x| x.max(0));
                let (l, r) = if l + r > m.w - 16 { (0, 0) } else { (l, r) };
                let (t, b) = if t + b > m.h - 16 { (0, 0) } else { (t, b) };
                v.x += l;
                v.y += t;
                v.w -= l + r;
                v.h -= t + b;
            }
            v
        })
        .collect()
}

/// `areas` = visible_monitors(): a picture must sit inside one of them.
pub fn warnings(l: &Layout, monitors: &[Monitor], areas: &[Monitor], dcs_mons: &[(i64, i64, i64, i64)]) -> Vec<Warn> {
    let mut w = vec![];
    if monitors.is_empty() {
        w.push(Warn::NoMonitors);
    }
    if !l.slots.iter().any(|s| s.center && s.enabled) {
        w.push(Warn::NoCenter);
    }
    let used: Vec<&Slot> = l.slots.iter().filter(|s| s.enabled).collect();
    if origin(l, monitors) != (0, 0) {
        w.push(Warn::PrimaryNotTopLeft);
    }
    for s in &used {
        if !s.center && !areas.is_empty() && !areas.iter().any(|m| inside(s, m)) {
            w.push(Warn::Overflow(s.id));
        }
    }
    let (rw, rh) = resolution(l, monitors);
    if rw > crate::dcs::MAX_DIM || rh > crate::dcs::MAX_DIM {
        w.push(Warn::TooBig);
    }
    if !dcs_mons.is_empty() && !monitors.is_empty() {
        let mut a: Vec<(i64, i64)> = monitors.iter().map(|m| (m.w as i64, m.h as i64)).collect();
        let mut b: Vec<(i64, i64)> = dcs_mons.iter().map(|m| (m.2, m.3)).collect();
        a.sort();
        b.sort();
        if a.len() == b.len() && a != b {
            w.push(Warn::Dpi);
        }
    }
    w
}

/// Build slots from an existing DCS Monitor Setup file (same coordinates = one slot with aliases).
pub fn import_setup(sf: &SetupFile, monitors: &[Monitor]) -> Option<Vec<Slot>> {
    if sf.not_importable.is_some() {
        return None;
    }
    let mut slots: Vec<Slot> = vec![];
    let mut id = 1;
    for v in &sf.viewports {
        let (x, y, w, h) = (v.x as f32, v.y as f32, v.w as f32, v.h as f32);
        if v.name == "Center" || (v.dx.is_some() && crate::dcs::is_view_name(&v.name)) {
            let mut s = new_slot(id, vec![v.name.clone()]);
            s.center = true;
            s.lock = false;
            (s.x, s.y, s.w, s.h, s.aspect) = (x, y, w, h, w / h.max(1.));
            s.view_dx = v.dx.unwrap_or(0.0) as f32;
            slots.insert(0, s);
            id += 1;
            continue;
        }
        if let Some(s) = slots.iter_mut().find(|s| !s.center && s.x == x && s.y == y && s.w == w && s.h == h) {
            if !s.names.contains(&v.name) {
                s.names.push(v.name.clone());
            }
            continue;
        }
        let mut s = new_slot(id, vec![v.name.clone()]);
        id += 1;
        (s.x, s.y, s.w, s.h, s.aspect) = (x, y, w, h, w / h.max(1.));
        slots.push(s);
    }
    // real-world files are often 1-3 px off a monitor: snap them in
    for s in slots.iter_mut().filter(|s| !s.center) {
        if let Some(m) = monitor_under(s, monitors) {
            let (dx, dy) = ((s.x - m.x as f32).abs().min(((s.x + s.w) - (m.x + m.w) as f32).abs()), (s.y - m.y as f32).abs().min(((s.y + s.h) - (m.y + m.h) as f32).abs()));
            if !inside(s, m) && dx <= 3. && dy <= 3. && s.w <= m.w as f32 && s.h <= m.h as f32 {
                snap_into(s, monitors);
            }
        }
    }
    Some(slots)
}

// ---------------------------------------------------------------- config export / import

pub const CONFIG_EXT: &str = "ddmconfig";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfigFile {
    pub format: u32,
    pub app: String,
    pub version: String,
    pub exported: String,
    pub monitors: Vec<Monitor>,
    pub layout: Layout,
}

pub fn export_config(l: &Layout, monitors: &[Monitor], stamp: &str) -> String {
    serde_json::to_string_pretty(&ConfigFile { format: 1, app: "DCS Display Mapper".into(), version: env!("CARGO_PKG_VERSION").into(), exported: stamp.into(), monitors: monitors.to_vec(), layout: l.clone() }).unwrap()
}

pub fn parse_config(s: &str) -> Result<ConfigFile, String> {
    let c: ConfigFile = serde_json::from_str(s).map_err(|e| format!("err_config:{e}"))?;
    if c.format != 1 || c.app != "DCS Display Mapper" {
        return Err("err_config_format".into());
    }
    let mut ids = std::collections::HashSet::new();
    for s in &c.layout.slots {
        let finite = [s.x, s.y, s.w, s.h, s.aspect].iter().all(|v| v.is_finite());
        if !finite || s.w <= 0. || s.h <= 0. || s.aspect <= 0. || !ids.insert(s.id) {
            return Err("err_config_values".into());
        }
        if !s.center && (s.names.is_empty() || !s.names.iter().all(|n| crate::dcs::is_viewport_name(n) && n != "Center")) {
            return Err("err_config_values".into());
        }
    }
    if c.layout.slots.iter().filter(|s| s.center).count() > 1 {
        return Err("err_config_values".into());
    }
    Ok(c)
}

/// Same screens (geometry), whatever their Windows names.
pub fn same_monitors(a: &[Monitor], b: &[Monitor]) -> bool {
    let key = |v: &[Monitor]| {
        let mut k: Vec<(i32, i32, i32, i32, bool)> = v.iter().map(|m| (m.x, m.y, m.w, m.h, m.primary)).collect();
        k.sort();
        k
    };
    key(a) == key(b)
}

/// Map a layout made for `from` monitors onto `to` monitors: primary->primary, then other
/// monitors paired by size, then by shape and left-to-right order. Unmapped slots become unplaced.
pub fn adapt_layout(l: &Layout, from: &[Monitor], to: &[Monitor]) -> (Layout, usize) {
    let mut out = l.clone();
    let mut pairs: Vec<(usize, usize)> = vec![];
    let fp = from.iter().position(|m| m.primary);
    let tp = to.iter().position(|m| m.primary);
    if let (Some(a), Some(b)) = (fp, tp) {
        pairs.push((a, b));
    }
    let mut fs: Vec<usize> = (0..from.len()).filter(|i| Some(*i) != fp).collect();
    let mut ts: Vec<usize> = (0..to.len()).filter(|i| Some(*i) != tp).collect();
    fs.sort_by_key(|&i| (from[i].x, from[i].y));
    ts.sort_by_key(|&i| (to[i].x, to[i].y));
    // same size first
    for &f in &fs.clone() {
        if let Some(pos) = ts.iter().position(|&t| to[t].w == from[f].w && to[t].h == from[f].h) {
            pairs.push((f, ts.remove(pos)));
            fs.retain(|&x| x != f);
        }
    }
    // then similar shape, in order
    for &f in &fs.clone() {
        let fa = from[f].w as f32 / from[f].h as f32;
        if let Some(pos) = ts.iter().position(|&t| ((to[t].w as f32 / to[t].h as f32) / fa - 1.).abs() < 0.2) {
            pairs.push((f, ts.remove(pos)));
            fs.retain(|&x| x != f);
        }
    }
    let mut unplaced = 0;
    for s in out.slots.iter_mut().filter(|s| s.enabled) {
        let Some(src) = monitor_under(s, from) else { continue };
        let fi = from.iter().position(|m| m == src).unwrap();
        match pairs.iter().find(|p| p.0 == fi) {
            Some(&(_, ti)) => {
                let (a, b) = (&from[fi], &to[ti]);
                let (sx, sy) = (b.w as f32 / a.w as f32, b.h as f32 / a.h as f32);
                let k = if s.lock { sx.min(sy) } else { 1. };
                let (rx, ry) = ((s.x - a.x as f32) / a.w as f32, (s.y - a.y as f32) / a.h as f32);
                if s.lock {
                    let (nw, nh) = (s.w * k, s.h * k);
                    let cx = b.x as f32 + (rx + s.w / a.w as f32 / 2.) * b.w as f32;
                    let cy = b.y as f32 + (ry + s.h / a.h as f32 / 2.) * b.h as f32;
                    (s.w, s.h, s.x, s.y) = (nw.round(), nh.round(), (cx - nw / 2.).round(), (cy - nh / 2.).round());
                } else {
                    (s.x, s.y, s.w, s.h) = ((b.x as f32 + rx * b.w as f32).round(), (b.y as f32 + ry * b.h as f32).round(), (s.w * sx).round(), (s.h * sy).round());
                    s.aspect = s.w / s.h.max(1.);
                }
                if !s.center {
                    snap_into(s, to);
                }
            }
            None => {
                if !s.center {
                    s.enabled = false;
                    unplaced += 1;
                }
            }
        }
    }
    (out, unplaced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dcs::Viewport;

    pub fn fabian() -> Vec<Monitor> {
        let m = |n: &str, x, y, w, h, p| Monitor { name: n.into(), x, y, w, h, primary: p };
        vec![m("\\\\.\\DISPLAY2", 0, 0, 3840, 2160, true), m("\\\\.\\DISPLAY3", 3840, 810, 1920, 1080, false), m("\\\\.\\DISPLAY1", 456, 2160, 800, 800, false), m("\\\\.\\DISPLAY10", 1256, 2160, 1200, 2000, false), m("\\\\.\\DISPLAY4", 2456, 2160, 800, 800, false)]
    }
    pub fn mods() -> Vec<Module> {
        let m = |id: &str, n: &[&str]| Module { id: id.into(), name: id.into(), viewports: n.iter().map(|x| Viewport { name: x.to_string(), sure: true, file: String::new(), line: 1, aspect: None }).collect(), ..Default::default() };
        vec![m("F14", &["F14_DDD", "F14_ECMD", "F14_HSD", "F14_TID", "F14_UHF_ARC159", "F14_VDI", "F14_VHF_ARC182"]), m("A10", &["LEFT_MFCD", "RIGHT_MFCD"]), m("FA18", &["CENTER_MFCD", "LEFT_MFCD", "RIGHT_MFCD"]), m("Ka50", &["ABRIS", "LEFT_MFCD", "RIGHT_MFCD", "Shkval"]), m("T45", &["MFDL", "MFDR"])]
    }

    #[test]
    fn roles() {
        assert_eq!(role_of("BRIGHTNESS_PANEL"), Role::Other);
        assert_eq!(role_of("FLEFT_X"), Role::Other);
        assert_eq!(role_of("A29B_LEFT_MFCD"), Role::Left);
        assert_eq!(role_of("F14_VDI"), Role::Left);
        assert_eq!(role_of("CENTER_MFCD"), Role::Center);
        assert_eq!(role_of("CP_MFDL"), Role::Left);
    }

    #[test]
    fn auto_layout_fabian() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        let en: Vec<&Slot> = l.slots.iter().filter(|s| s.enabled).collect();
        assert_eq!(en.len(), 3);
        assert_eq!(en[0].rect(), (0., 0., 3840., 2160.));
        assert_eq!(en[1].rect(), (456., 2160., 800., 800.));
        assert_eq!(en[1].names, vec!["F14_VDI", "LEFT_MFCD", "MFDL", "Shkval"]);
        assert_eq!(en[2].rect(), (2456., 2160., 800., 800.));
        assert_eq!(resolution(&l, &fabian()), (3840, 2960));
        assert!(warnings(&l, &fabian(), &fabian(), &[]).is_empty());
        let r = rects(&l);
        assert_eq!(r[0].name, "Center");
        assert_eq!(r.len(), 9);
        let mut l2 = Layout::default();
        auto_layout(&mut l2, &fabian(), &mods(), true);
        assert!(l2.slots.iter().all(|s| s.enabled));
        assert!(l2.slots.iter().filter(|s| !s.center).all(|s| fabian().iter().any(|m| inside(s, m))));
    }

    #[test]
    fn identical_monitors_renumbered_are_not_missing() {
        let m = |n: &str, x: i32| Monitor { name: n.into(), x, y: 0, w: 3840, h: 2160, primary: x == 0 };
        let before = vec![m("\\\\.\\DISPLAY1", 0), m("\\\\.\\DISPLAY2", 3840), m("\\\\.\\DISPLAY3", 7680)];
        let after = vec![m("\\\\.\\DISPLAY4", 0), m("\\\\.\\DISPLAY5", 3840), m("\\\\.\\DISPLAY6", 7680)];
        let d = compare_monitors(&before, &after);
        assert!(d.missing.is_empty(), "{d:?}");
        assert_eq!(d.changed.len(), 3);
        assert_eq!(d.changed[1].1.name, after[1].name);
        // one really unplugged: still reported
        let d = compare_monitors(&before, &after[..2]);
        assert_eq!(d.missing.len(), 1);
    }

    #[test]
    fn centre_view_on_the_middle_monitor_with_side_angles() {
        let m = |n: &str, x: i32, p: bool| Monitor { name: n.into(), x, y: 0, w: 3840, h: 2160, primary: p };
        // primary on the left: the centre view still goes on the middle monitor
        let mons = vec![m("A", 0, true), m("B", 3840, false), m("C", 7680, false)];
        let refs: Vec<&Monitor> = mons.iter().collect();
        let mut v = Views::default();
        let mut id = 1;
        let views = build_views(&refs, Some(&mons[0]), &v, &mut id);
        let get = |vs: &[Slot], n: &str| vs.iter().find(|s| s.names[0] == n).cloned().unwrap();
        assert_eq!(get(&views, "Center").x, 3840.0);
        assert_eq!(get(&views, "Left").view_dx, -1.0);
        assert_eq!(get(&views, "Right").view_dx, 1.0);
        v.angle_left = 0.6;
        v.angle_right = 0.7;
        let views = build_views(&refs, Some(&mons[0]), &v, &mut id);
        assert!((get(&views, "Left").view_dx + 0.6).abs() < 1e-6 && (get(&views, "Right").view_dx - 0.7).abs() < 1e-6);
        // chosen centre
        v.center = Some("A".into());
        let views = build_views(&refs, Some(&mons[0]), &v, &mut id);
        assert_eq!(get(&views, "Center").x, 0.0);
        assert!(views.iter().any(|s| s.names[0] == "Right2"));
    }

    #[test]
    fn cockpit_view_on_three_monitors() {
        let m = |n: &str, x: i32, w: i32, primary: bool| Monitor { name: n.into(), x, y: 0, w, h: 1440, primary };
        let mons = vec![m("L", -2560, 2560, false), m("C", 0, 2560, true), m("R", 2560, 2560, false), Monitor { name: "MFD".into(), x: 0, y: 1440, w: 800, h: 800, primary: false }];
        let attrs: Vec<MonAttrEntry> = ["L", "C", "R"].iter().map(|n| MonAttrEntry { name: n.to_string(), attr: MonAttr::Main }).collect();
        let mut l = Layout::default();
        l.views.bezel = 64.0;
        auto_layout_with(&mut l, &mons, &mods(), false, &attrs);
        let views: Vec<&Slot> = l.slots.iter().filter(|s| s.center).collect();
        assert_eq!(views.len(), 3);
        let get = |n: &str| views.iter().find(|s| s.names[0] == n).unwrap();
        assert_eq!(get("Left").rect(), (-2560., 0., 2560., 1440.));
        assert!((get("Left").view_dx + 1.025).abs() < 0.001 && get("Center").view_dx == 0.0 && (get("Right").view_dx - 1.025).abs() < 0.001);
        assert!(l.slots.iter().filter(|s| !s.center && s.enabled).all(|s| s.y >= 1440.0), "no export on a cockpit-view monitor");
        // written as DCS views, read back as views
        let lua = crate::dcs::generate_setup("n", &dcs_rects(&l, &mons), "t").unwrap();
        assert!(lua.contains("  Left = {") && lua.contains("viewDx = -1.0250") && lua.contains("  Right = {") && lua.contains("UIMainView = Viewports.Center"));
        let d = std::env::temp_dir().join(format!("ddm-views-{}.lua", std::process::id()));
        std::fs::write(&d, &lua).unwrap();
        let sf = crate::dcs::parse_setup(&d, true);
        assert!(sf.not_importable.is_none(), "{:?}", sf.not_importable);
        let back = import_setup(&sf, &mons).unwrap();
        assert_eq!(back.iter().filter(|s| s.center).count(), 3);
        let _ = std::fs::remove_file(&d);
        assert_eq!(background_rects(&l, &mons, true).len(), 1, "only the MFD monitor gets a background");
        // stretched: one Center over the three
        l.views.stretched = true;
        set_views(&mut l, &mons, &attrs);
        let v: Vec<&Slot> = l.slots.iter().filter(|s| s.center).collect();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].rect(), (-2560., 0., 7680., 1440.));
        // back to one monitor
        set_views(&mut l, &mons, &[]);
        assert_eq!(l.slots.iter().filter(|s| s.center).map(|s| s.rect()).collect::<Vec<_>>(), vec![(0., 0., 2560., 1440.)]);
        assert_eq!(crate::dcs::view_name(-2), "Left2");
        assert!(crate::dcs::is_view_name("Right3") && !crate::dcs::is_view_name("Right10") && !crate::dcs::is_view_name("RIGHT_MFCD"));
    }

    #[test]
    fn monitors_unplugged_and_back() {
        let m = |n: &str, x: i32, y: i32, w: i32, h: i32| Monitor { name: n.into(), x, y, w, h, primary: x == 0 && y == 0 };
        let reference = vec![m("DISPLAY1", 0, 0, 3840, 2160), m("DISPLAY4", 3840, 0, 800, 800), m("DISPLAY5", -800, 0, 800, 800)];
        // unplugged
        let d = compare_monitors(&reference, &reference[..2]);
        assert_eq!(d.missing.len(), 1);
        assert_eq!(d.missing[0].name, "DISPLAY5");
        assert!(d.changed.is_empty());
        // plugged back elsewhere under another name
        let now = vec![m("DISPLAY1", 0, 0, 3840, 2160), m("DISPLAY4", 3840, 0, 800, 800), m("DISPLAY7", 3840, 800, 800, 800)];
        let d = compare_monitors(&reference, &now);
        assert!(d.missing.is_empty());
        assert_eq!(d.changed.len(), 1);
        assert_eq!(d.changed[0].1.name, "DISPLAY7");
        let mut l = Layout::default();
        let mut s = new_slot(1, vec!["LEFT_MFCD".into()]);
        (s.x, s.y, s.w, s.h) = (-800.0, 0.0, 800.0, 800.0);
        let mut t = new_slot(2, vec!["RIGHT_MFCD".into()]);
        (t.x, t.y, t.w, t.h) = (3840.0, 0.0, 800.0, 800.0);
        l.slots = vec![s, t];
        assert_eq!(follow_monitors(&mut l, &d.changed), 1);
        assert_eq!(l.slots[0].rect(), (3840.0, 800.0, 800.0, 800.0));
        assert_eq!(l.slots[1].rect(), (3840.0, 0.0, 800.0, 800.0));
        // two monitors of the same size both renamed, still in their places: matched by place
        let now = vec![m("DISPLAY1", 0, 0, 3840, 2160), m("DISPLAY8", 3840, 0, 800, 800), m("DISPLAY9", -800, 0, 800, 800)];
        let d = compare_monitors(&reference, &now);
        assert!(d.missing.is_empty() && d.changed.len() == 2);
        // both renamed and moved elsewhere: left-to-right order
        let now = vec![m("DISPLAY1", 0, 0, 3840, 2160), m("DISPLAY8", 3840, 800, 800, 800), m("DISPLAY9", -800, 800, 800, 800)];
        let d = compare_monitors(&reference, &now);
        assert!(d.missing.is_empty());
        assert!(d.changed.iter().any(|(a, b)| a.name == "DISPLAY5" && b.name == "DISPLAY9"));
        assert_eq!(compare_monitors(&reference, &reference), MonitorDiff::default());
    }

    #[test]
    fn real_shapes_on_split() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        let right = l.slots.iter().find(|s| s.enabled && s.names.iter().any(|n| n == "ABRIS")).unwrap().clone();
        assert_eq!(right.aspect, 1.0);
        let id = detach(&mut l, right.id, "ABRIS", &fabian()).unwrap();
        let a = l.slots.iter().find(|s| s.id == id).unwrap();
        assert!((a.w / a.h - 0.75).abs() < 0.01, "{:?}", a.rect());
        assert!(a.x >= right.x && a.x + a.w <= right.x + right.w && a.h == right.h);
        // splitting a frame: every part from the frame as it was, square ones stay 800x800
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        split_all(&mut l, &fabian());
        let get = |n: &str| l.slots.iter().find(|s| s.names == vec![n.to_string()]).unwrap().rect();
        assert_eq!(get("RIGHT_MFCD"), (2456., 2160., 800., 800.));
        assert_eq!(get("F14_HSD"), (2456., 2160., 800., 800.));
        assert_eq!(get("MFDR"), (2456., 2160., 800., 800.), "unknown shape keeps the frame's");
        assert_eq!(get("ABRIS"), (2556., 2160., 600., 800.));
        assert_eq!(get("Shkval").2, 800.);
        assert!(wrong_shape(a).is_none());
        let mut sq = a.clone();
        sq.aspect = 1.0;
        sq.w = sq.h;
        assert!(wrong_shape(&sq).is_some());
        assert!(reshape_in_place(&mut sq));
        assert!(wrong_shape(&sq).is_none());
        // a display with no frame comes back with its real shape
        let mut l = Layout::default();
        ensure_slots(&mut l, &["Shkval".to_string()]);
        assert!((l.slots[0].aspect - 115.0 / 78.0).abs() < 0.001);
    }

    #[test]
    fn warnings_and_snap() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        l.slots[1].x = 455.;
        assert_eq!(warnings(&l, &fabian(), &fabian(), &[]), vec![Warn::Overflow(l.slots[1].id)]);
        snap_into(&mut l.slots[1], &fabian());
        assert_eq!(l.slots[1].x, 456.);
        l.slots[1].x = -10.;
        let w = warnings(&l, &fabian(), &fabian(), &[]);
        assert!(w.contains(&Warn::Overflow(l.slots[1].id)) && w.contains(&Warn::PrimaryNotTopLeft));
        // DCS measured 2560x1440 for the 4K screen = 150 % scaling
        let mut d: Vec<(i64, i64, i64, i64)> = fabian().iter().map(|m| (m.x as i64, m.y as i64, m.w as i64, m.h as i64)).collect();
        d[0] = (0, 0, 2560, 1440);
        auto_layout(&mut l, &fabian(), &mods(), false);
        assert_eq!(warnings(&l, &fabian(), &fabian(), &d), vec![Warn::Dpi]);
    }

    #[test]
    fn config_roundtrip_and_adapt() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        let s = export_config(&l, &fabian(), "t");
        let c = parse_config(&s).unwrap();
        assert_eq!(c.layout, l);
        assert!(same_monitors(&c.monitors, &fabian()));
        assert!(parse_config("{}").is_err());
        let bad = s.replace("\"LEFT_MFCD\"", "\"bad name\"");
        assert!(parse_config(&bad).is_err());
        // a smaller rig: 1440p primary, two 600x600 squares further right
        let m = |x, y, w, h, p| Monitor { name: String::new(), x, y, w, h, primary: p };
        let to = vec![m(0, 0, 2560, 1440, true), m(2560, 0, 600, 600, false), m(3160, 0, 600, 600, false)];
        let (a, unplaced) = adapt_layout(&l, &fabian(), &to);
        assert_eq!(unplaced, 0);
        let en: Vec<&Slot> = a.slots.iter().filter(|s| s.enabled).collect();
        assert_eq!(en[0].rect(), (0., 0., 2560., 1440.));
        assert_eq!(en[1].rect(), (2560., 0., 600., 600.));
        assert_eq!(en[2].rect(), (3160., 0., 600., 600.));
    }

    #[test]
    fn black_frame_and_masks() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        // frame 40 px on the left, 0 elsewhere: picture keeps square, centred in the remaining 760x800
        l.slots[1].margin = [40.0, 0.0, 0.0, 0.0];
        assert_eq!(l.slots[1].image(), (496.0, 2180.0, 760.0, 760.0));
        let r = rects(&l);
        let v = r.iter().find(|r| r.name == "F14_VDI").unwrap();
        assert_eq!((v.x, v.y, v.w, v.h), (496.0, 2180.0, 760.0, 760.0));
        // unlocked: picture = slot minus frame
        l.slots[1].lock = false;
        assert_eq!(l.slots[1].image(), (496.0, 2160.0, 760.0, 800.0));
        l.slots[1].lock = true;
        let masks = mask_rects(&l, &fabian(), false);
        // DISPLAY1 (picture 760x760 inside) and DISPLAY4 (fully covered by its picture): only DISPLAY1 gets black
        let area: f32 = masks.iter().map(|m| m.2 * m.3).sum();
        assert_eq!(area, 800.0 * 800.0 - 760.0 * 760.0);
        for m in &masks {
            assert!(m.0 >= 456.0 && m.0 + m.2 <= 1256.0 && m.1 >= 2160.0, "{m:?}");
        }
        assert!(masks.len() <= 4);
        // all secondary monitors: unused ones are fully black
        let all = mask_rects(&l, &fabian(), true);
        let area_all: f32 = all.iter().map(|m| m.2 * m.3).sum();
        assert_eq!(area_all, area + 1920.0 * 1080.0 + 1200.0 * 2000.0);
    }

    #[test]
    fn background_behind_dcs() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        let b = background_rects(&l, &fabian(), false);
        assert_eq!(b, vec![(456., 2160., 800., 800.), (2456., 2160., 800., 800.)]);
        assert_eq!(background_rects(&l, &fabian(), true).len(), 4);
    }

    #[test]
    fn monitor_attributes_drive_the_layout() {
        let mons = fabian();
        let e = |n: &str, a| MonAttrEntry { name: format!("\\\\.\\{n}"), attr: a };
        // MFD screens plugged the other way: DISPLAY4 is the left one
        let attrs = vec![e("DISPLAY4", MonAttr::LeftMfd), e("DISPLAY1", MonAttr::RightMfd), e("DISPLAY10", MonAttr::Others), e("DISPLAY3", MonAttr::Unused)];
        let mut l = Layout::default();
        auto_layout_with(&mut l, &mons, &mods(), false, &attrs);
        let on = |n: &str| l.slots.iter().filter(|s| s.enabled && !s.center).filter(|s| monitor_under(s, &mons).unwrap().name.ends_with(n)).flat_map(|s| s.names.clone()).collect::<Vec<_>>();
        assert!(on("DISPLAY4").contains(&"LEFT_MFCD".to_string()));
        assert!(on("DISPLAY1").contains(&"RIGHT_MFCD".to_string()));
        assert!(on("DISPLAY10").contains(&"F14_TID".to_string()), "others go to the Others monitor even without place_others");
        assert!(on("DISPLAY3").is_empty());
        // one wide screen for both MFDs
        let attrs = vec![e("DISPLAY10", MonAttr::LeftRight)];
        let mut l = Layout::default();
        auto_layout_with(&mut l, &mons, &mods(), false, &attrs);
        let d10 = mons.iter().find(|m| m.name.ends_with("DISPLAY10")).unwrap();
        let left = l.slots.iter().find(|s| s.names.contains(&"LEFT_MFCD".to_string())).unwrap();
        let right = l.slots.iter().find(|s| s.names.contains(&"RIGHT_MFCD".to_string())).unwrap();
        assert!(inside(left, d10) && inside(right, d10) && left.x < right.x);
        // no attribute: same as before
        let mut a = Layout::default();
        let mut b = Layout::default();
        auto_layout(&mut a, &mons, &mods(), false);
        auto_layout_with(&mut b, &mons, &mods(), false, &[]);
        assert_eq!(a, b);
    }

    #[test]
    fn visible_area_limits_placement() {
        let mons = fabian();
        let small = mons.iter().find(|m| m.name.ends_with("DISPLAY1")).unwrap().clone();
        let areas = vec![VisibleArea { key: monitor_key(&small), custom: true, margins: [20, 10, 20, 30], lock: false }];
        let vis = visible_monitors(&mons, &areas);
        let v = vis.iter().find(|m| m.name == small.name).unwrap();
        assert_eq!((v.x, v.y, v.w, v.h), (small.x + 20, small.y + 10, small.w - 40, small.h - 40));
        // automatic layout on the visible areas: the square picture fits inside the visible part
        let mut l = Layout::default();
        auto_layout(&mut l, &vis, &mods(), false);
        let s = l.slots.iter().find(|s| s.enabled && monitor_under(s, &mons).map(|m| &m.name) == Some(&small.name)).unwrap();
        assert!(inside(s, v), "{:?}", s.rect());
        assert!(warnings(&l, &mons, &vis, &[]).is_empty());
        // the DCS window still covers the whole physical monitor
        assert_eq!(resolution(&l, &mons).1, (small.y + small.h) as i64);
        // absurd margins are ignored
        let bad = vec![VisibleArea { key: monitor_key(&small), custom: true, margins: [500, 0, 500, 0], lock: false }];
        assert_eq!(visible_monitors(&mons, &bad).iter().find(|m| m.name == small.name).unwrap().w, small.w);
    }

    #[test]
    fn monitors_left_of_primary() {
        let mut l = Layout::default();
        auto_layout(&mut l, &fabian(), &mods(), false);
        assert_eq!(origin(&l, &fabian()), (0, 0));
        // move the left picture onto a monitor left of the primary one
        let m = |x, y, w, h, p| Monitor { name: "m".into(), x, y, w, h, primary: p };
        let mons = vec![m(0, 0, 1920, 1080, true), m(-1280, -100, 1280, 1024, false)];
        let mut l = Layout::default();
        auto_layout(&mut l, &mons, &mods(), false);
        let s = l.slots.iter_mut().find(|s| !s.center && s.enabled).unwrap();
        (s.x, s.y, s.w, s.h) = (-1000., 100., 300., 300.);
        assert_eq!(origin(&l, &mons), (-1280, -100));
        assert_eq!(resolution(&l, &mons), (3200, 1180));
        let r = dcs_rects(&l, &mons);
        assert!(r.iter().any(|r| r.x == 280. && r.y == 200.));
        assert!(r.iter().any(|r| r.name == "Center" && r.x == 1280. && r.y == 100.));
        assert!(r.iter().all(|r| r.x >= 0. && r.y >= 0.));
        assert!(warnings(&l, &mons, &mons, &[]).contains(&Warn::PrimaryNotTopLeft));
        assert!(!warnings(&l, &mons, &mons, &[]).iter().any(|w| w.blocking()));
    }

    #[test]
    fn import_snaps_one_pixel() {
        let sf = SetupFile {
            viewports: vec![
                Rect { name: "Center".into(), x: 0., y: 0., w: 3840., h: 2160., dx: None },
                Rect { name: "F14_VDI".into(), x: 456., y: 2160., w: 800., h: 800., dx: None },
                Rect { name: "F14_HSD".into(), x: 2455., y: 2160., w: 800., h: 800., dx: None },
                Rect { name: "RIGHT_MFCD".into(), x: 2455., y: 2160., w: 800., h: 800., dx: None },
            ],
            ..Default::default()
        };
        let s = import_setup(&sf, &fabian()).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[2].names, vec!["F14_HSD", "RIGHT_MFCD"]);
        assert_eq!(s[2].x, 2456.);
    }

    #[test]
    fn locked_visible_area_keeps_proportions() {
        let m = Monitor { name: "M".into(), x: 0, y: 0, w: 1024, h: 768, primary: false };
        let mut a = VisibleArea { key: monitor_key(&m), custom: true, margins: [10, 20, 30, 0], lock: false };
        a.lock_now(&m);
        let (x, y, w, h) = a.rect(&m);
        assert_eq!((x, y, w), (10, 20, 984));
        assert_eq!(h, 738);
        // grow past the edge: the corner moves back so the area stays on the monitor
        a.set_locked(&m, x, y, 2000);
        assert_eq!(a.rect(&m), (0, 0, 1024, 768));
        // shrink: never smaller than a third, corner kept
        a.set_locked(&m, 100, 50, 10);
        let (x, y, w, h) = a.rect(&m);
        assert_eq!((x, y, w, h), (100, 50, 341, 256));
        assert!(a.margins.iter().all(|v| *v >= 0));
        // full size, then the corner moves right/down: the frame shrinks, the corner is not blocked
        a.set_locked(&m, 0, 0, 1024);
        a.move_corner(&m, 40, 0);
        let (x, y, w, h) = a.rect(&m);
        assert_eq!((x, y, w), (40, 0, 984));
        assert_eq!(h, 738);
        a.move_corner(&m, 40, 60);
        let (x, y, w, h) = a.rect(&m);
        assert_eq!((x, y), (40, 60));
        assert!(y + h <= 768 && x + w <= 1024 && h == 708);
        // small frame in the middle: the corner moves it without changing the size
        a.set_locked(&m, 100, 100, 400);
        a.move_corner(&m, 110, 95);
        assert_eq!(a.rect(&m), (110, 95, 400, 300));
    }

    #[test]
    fn displays_can_be_detached_from_a_shared_frame() {
        let mut l = Layout::default();
        let mut a = new_slot(1, vec!["F14_VDI".into(), "LEFT_MFCD".into(), "Shkval".into()]);
        a.x = 100.0;
        a.w = 640.0;
        a.h = 640.0;
        l.slots.push(a);
        l.slots.push(new_slot(2, vec!["ABRIS".into(), "RIGHT_MFCD".into()]));
        let id = detach(&mut l, 1, "F14_VDI", &[]).unwrap();
        let v = l.slots.iter().find(|s| s.id == id).unwrap();
        assert_eq!(v.names, vec!["F14_VDI"]);
        assert_eq!((v.x, v.w, v.h), (100.0, 640.0, 640.0));
        assert_eq!(l.slots[0].names, vec!["LEFT_MFCD", "Shkval"]);
        assert!(detach(&mut l, id, "F14_VDI", &[]).is_none(), "already alone");
        assert_eq!(split_all(&mut l, &[]), 2);
        assert!(l.slots.iter().all(|s| s.names.len() == 1));
        let mut all: Vec<String> = l.slots.iter().flat_map(|s| s.names.clone()).collect();
        all.sort();
        assert_eq!(all, vec!["ABRIS", "F14_VDI", "LEFT_MFCD", "RIGHT_MFCD", "Shkval"]);
        let mut ids: Vec<u32> = l.slots.iter().map(|s| s.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 5);
    }

    #[test]
    fn displays_without_a_frame_come_back_as_unplaced() {
        let mut l = Layout::default();
        l.slots.push(new_slot(1, vec!["F14_TID".into()]));
        let names: Vec<String> = ["F14_VDI", "F14_HSD", "F14_TID"].iter().map(|s| s.to_string()).collect();
        assert_eq!(ensure_slots(&mut l, &names), 2);
        assert_eq!(ensure_slots(&mut l, &names), 0);
        let vdi = l.slots.iter().find(|s| s.names == vec!["F14_VDI"]).unwrap();
        assert!(!vdi.enabled);
    }
}
