#![allow(deprecated)]
//! The window: menus, step bar, monitor canvas, inspector, action bar, dialogs.

use crate::dcs::{self, DcsOptions, JournalEntry, Module, SetupFile};
use crate::i18n::{tr, Lang};
use crate::model::{self, Layout, Role, Slot, Warn};
use crate::platform::{self, Monitor};
use crate::theme::{self, *};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- persisted config

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Config {
    pub lang: Option<String>,
    pub install: String,
    pub saved: String,
    pub layout: Option<Layout>,
    pub welcome_done: bool,
    pub place_others: bool,
    /// automatic layout: one frame per display instead of shared frames per role
    #[serde(default)]
    pub split_frames: bool,
    /// black background around the DCS pictures (Helios-like masks)
    #[serde(default)]
    pub masks_on: bool,
    /// show the masks even when DCS is not running (default: only while DCS runs)
    #[serde(default)]
    pub masks_always: bool,
    /// also blacken secondary monitors without any picture
    #[serde(default)]
    pub masks_all: bool,
    /// background behind DCS: plain black, or a decorative cockpit panel
    #[serde(default)]
    pub bg_panel: bool,
    #[serde(default)]
    pub panel: crate::panel::PanelStyle,
    /// what was last applied to DCS (to spot later changes: DCS update, options reset, Windows monitors)
    #[serde(default)]
    pub applied: Option<AppliedSnap>,
    /// visible area of each physical monitor (bezel), see model::VisibleArea
    #[serde(default)]
    pub visible: Vec<model::VisibleArea>,
    /// what each monitor is for (MFD left/right…), see model::MonAttr
    #[serde(default)]
    pub mon_attrs: Vec<model::MonAttrEntry>,
    /// folder holding the copy of the original DCS configuration, made at the first launch
    #[serde(default)]
    pub original_backup: Option<String>,
    /// real proportions (width / height) corrected by the pilot, per display name
    #[serde(default)]
    pub aspects: std::collections::BTreeMap<String, f32>,
    /// ask GitHub for a new version at start-up (off by default: no network otherwise)
    #[serde(default)]
    pub auto_update: bool,
    /// a monitor plugged in again elsewhere: move its frames and apply again by itself
    #[serde(default = "yes")]
    pub auto_fix_monitors: bool,
    /// Wi-Fi tablets: port, images per second and the key carried by the URLs
    #[serde(default = "wifi_port")]
    pub wifi_port: u16,
    #[serde(default = "wifi_fps")]
    pub wifi_fps: u32,
    #[serde(default)]
    pub wifi_token: String,
    /// photorealistic bezels around exported displays, by display name (first name of the frame)
    #[serde(default)]
    pub bezels: std::collections::BTreeMap<String, crate::bezel::BezelCfg>,
    /// night lighting of the bezels: legends back-lit in green
    #[serde(default)]
    pub bezel_night: bool,
    /// show the bezels even when DCS is not running (default: only while DCS runs)
    #[serde(default)]
    pub bezels_always: bool,
}

fn wifi_port() -> u16 {
    8790
}
fn wifi_fps() -> u32 {
    30
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AppliedSnap {
    pub layout: Layout,
    pub monitors: Vec<Monitor>,
}

impl Config {
    pub fn path() -> PathBuf {
        platform::config_dir().join("config.json")
    }
    pub fn load() -> Config {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = dcs::write_atomic(&p, serde_json::to_string_pretty(self).unwrap().as_bytes());
    }
}

// ---------------------------------------------------------------- detected environment

pub struct Env {
    pub installs: Vec<PathBuf>,
    pub saved_list: Vec<PathBuf>,
    pub monitors: Vec<Monitor>,
    pub modules: Vec<Module>,
    pub setups: Vec<SetupFile>,
    pub options: DcsOptions,
    pub dcs_mons: Vec<(i64, i64, i64, i64)>,
    pub journal: Result<Vec<JournalEntry>, String>,
    pub dcs_running: bool,
}

impl Default for Env {
    fn default() -> Self {
        Env { installs: vec![], saved_list: vec![], monitors: vec![], modules: vec![], setups: vec![], options: DcsOptions::default(), dcs_mons: vec![], journal: Ok(vec![]), dcs_running: false }
    }
}

fn detect_installs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for c in platform::install_candidates() {
        if dcs::looks_like_install(&c) && !out.iter().any(|o| o.to_string_lossy().eq_ignore_ascii_case(&c.to_string_lossy())) {
            out.push(c);
        }
    }
    out
}

fn detect_saved(install: &Path) -> Vec<PathBuf> {
    let root = platform::saved_games_root();
    let mut out = vec![];
    if let Some(v) = dcs::variant_saved(install, &root) {
        out.push(v);
    }
    if let Ok(rd) = std::fs::read_dir(&root) {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| {
            let n = p.file_name().map(|s| s.to_string_lossy().to_uppercase()).unwrap_or_default();
            p.is_dir() && n.starts_with("DCS") && (p.join("Config").is_dir() || p.join("Scripts").is_dir())
        }).collect();
        v.sort_by_key(|p| p.file_name().map(|s| s.to_string_lossy().to_uppercase() != "DCS"));
        for p in v {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Bezel calibration: one physical monitor at a time, with a frame drawn on that monitor.
pub struct VisWizard {
    /// monitor names to check
    list: Vec<String>,
    idx: usize,
    /// edge picked for the arrow keys (0 left, 1 top, 2 right, 3 bottom)
    edge: Option<usize>,
    drag: Option<usize>,
    layout_before: Layout,
}

fn panel_color_key(c: crate::panel::PanelColor) -> &'static str {
    match c {
        crate::panel::PanelColor::Gull => "panel_gull",
        crate::panel::PanelColor::Dark => "panel_dark",
        crate::panel::PanelColor::Black => "panel_black",
    }
}

/// Direction of an arrow button.
#[derive(Clone, Copy)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// A small button with a painted triangle (no font glyph needed). Returns how many steps to apply
/// this frame: 1 on press, then repeats while held. Shift gives steps of 10.
fn step_button(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, dir: Option<Dir>, text: &str, tip: &str) -> i32 {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), egui::Sense::click_and_drag());
    let resp = resp.on_hover_text(tip);
    let vis = ui.style().interact(&resp);
    ui.painter().rect(rect, CornerRadius::same(5), vis.bg_fill, vis.bg_stroke, egui::StrokeKind::Inside);
    let c = rect.center();
    let col = vis.fg_stroke.color;
    let pts = match dir {
        Some(Dir::Left) => vec![c + vec2(-5.0, 0.0), c + vec2(4.0, -6.0), c + vec2(4.0, 6.0)],
        Some(Dir::Right) => vec![c + vec2(5.0, 0.0), c + vec2(-4.0, -6.0), c + vec2(-4.0, 6.0)],
        Some(Dir::Up) => vec![c + vec2(0.0, -5.0), c + vec2(-6.0, 4.0), c + vec2(6.0, 4.0)],
        Some(Dir::Down) => vec![c + vec2(0.0, 5.0), c + vec2(-6.0, -4.0), c + vec2(6.0, -4.0)],
        None => vec![],
    };
    if pts.is_empty() {
        ui.painter().text(c, Align2::CENTER_CENTER, text, FontId::proportional(17.0), col);
    } else {
        ui.painter().add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
    // press = one step at once; held = repeat after 0.35 s, every 0.04 s
    let key = egui::Id::new(("step", id));
    let now = ui.input(|i| i.time);
    let down = resp.is_pointer_button_down_on();
    let mut steps = 0;
    let state: Option<(f64, f64)> = ui.data(|d| d.get_temp(key));
    match (down, state) {
        (true, None) => {
            steps = 1;
            ui.data_mut(|d| d.insert_temp(key, (now, now)));
        }
        (true, Some((start, last))) => {
            if now - start > 0.35 && now - last > 0.04 {
                steps = 1;
                ui.data_mut(|d| d.insert_temp(key, (start, now)));
            }
            ui.ctx().request_repaint();
        }
        (false, Some(_)) => ui.data_mut(|d| d.remove::<(f64, f64)>(key)),
        // press and release inside one frame (fast click, touchpad tap): never seen as "down"
        (false, None) if resp.clicked() => steps = 1,
        _ => {}
    }
    if steps > 0 && ui.input(|i| i.modifiers.shift) {
        steps = 10;
    }
    steps
}

fn dashed_rect(p: &egui::Painter, r: Rect, st: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for w in pts.windows(2) {
        p.add(Shape::dashed_line(&[w[0], w[1]], st, 6.0, 4.0));
    }
}

impl App {
    /// First launch: copy the original DCS configuration into the app's own folder (%APPDATA%) and say where.
    fn ensure_original_backup(&mut self) {
        if self.cfg.original_backup.as_ref().is_some_and(|p| std::path::Path::new(p).is_dir()) {
            return;
        }
        let saved = self.saved();
        if !saved.join("Config").is_dir() {
            return; // DCS never started yet: try again next time
        }
        match dcs::original_backup(&saved, &platform::config_dir(), &platform::local_stamp()) {
            Ok((dir, _)) => {
                self.cfg.original_backup = Some(dir.display().to_string());
                self.cfg.save();
                self.backup_notice = true;
            }
            Err(e) => self.toast(self.tf("orig_failed", &[&e]), true),
        }
    }

    /// With an aircraft in focus, only its displays are shown (the cockpit view always is).
    pub fn shown(&self, s: &Slot) -> bool {
        match &self.focus_ac {
            None => true,
            Some(f) => s.center || self.env.modules.iter().find(|m| &m.id == f).is_some_and(|m| s.names.iter().any(|n| m.viewports.iter().any(|v| &v.name == n))),
        }
    }
    /// Names of a slot to show (only the focused aircraft's ones when there is a focus).
    pub fn shown_names(&self, s: &Slot) -> Vec<String> {
        match self.focus_ac.as_ref().and_then(|f| self.env.modules.iter().find(|m| &m.id == f)) {
            Some(m) => s.names.iter().filter(|n| m.viewports.iter().any(|v| &v.name == *n)).cloned().collect(),
            None => s.names.clone(),
        }
    }

    fn attr_label(&self, a: model::MonAttr) -> &'static str {
        use model::MonAttr::*;
        self.t(match a {
            Auto => "attr_auto",
            Main => "attr_main",
            LeftMfd => "attr_left",
            RightMfd => "attr_right",
            CenterMfd => "attr_center",
            LeftRight => "attr_lr",
            Others => "attr_others",
            Unused => "attr_unused",
        })
    }

    /// Combo to set what a monitor is for. `now`: what it shows today (shown while on Auto).
    fn attr_combo(&mut self, ui: &mut egui::Ui, m: &Monitor, now: Option<(String, Color32)>) {
        use model::MonAttr::*;
        let cur = model::attr_of(&self.cfg.mon_attrs, m);
        let text = match (&now, cur) {
            (Some((t, c)), Auto) => RichText::new(t.clone()).size(11.0).color(*c),
            _ => RichText::new(self.attr_label(cur)).size(11.0).color(ACCENT),
        };
        let mut sel = cur;
        egui::ComboBox::from_id_salt(("attr", &m.name)).selected_text(text).width(100.0).height(320.0).show_ui(ui, |ui| {
            for a in [Auto, Main, LeftMfd, RightMfd, CenterMfd, LeftRight, Others, Unused] {
                ui.selectable_value(&mut sel, a, self.attr_label(a));
            }
        }).response.on_hover_text(self.t("attr_tip"));
        if sel != cur {
            self.cfg.mon_attrs.retain(|e| e.name != m.name);
            if sel != Auto {
                self.cfg.mon_attrs.push(model::MonAttrEntry { name: m.name.clone(), attr: sel });
            }
            self.cfg.save();
            // cockpit view added or taken off a monitor: the views follow at once
            if sel == Main || cur == Main {
                let attrs = self.cfg.mon_attrs.clone();
                self.change(|l, mons| model::set_views(l, mons, &attrs));
                let n = self.layout.slots.iter().filter(|s| s.center).count();
                let t = if n > 1 { self.tf("views_set", &[&n.to_string()]) } else { self.t("views_single").to_string() };
                self.toast(t, false);
            }
        }
    }

    /// Every picture on monitor `a` goes to `b` and the other way round (same relative place, scaled
    /// to the other monitor's visible area), e.g. left and right MFD screens plugged the wrong way.
    pub fn swap_monitors(&mut self, a: &str, b: &str) {
        let vis = self.place_mons();
        let phys = self.env.monitors.clone();
        let (Some(va), Some(vb)) = (vis.iter().find(|m| m.name == a).cloned(), vis.iter().find(|m| m.name == b).cloned()) else { return };
        let on = |s: &Slot, n: &str| model::monitor_under(s, &phys).is_some_and(|m| m.name == n);
        let ids_a: Vec<u32> = self.layout.slots.iter().filter(|s| s.enabled && on(s, a)).map(|s| s.id).collect();
        let ids_b: Vec<u32> = self.layout.slots.iter().filter(|s| s.enabled && on(s, b)).map(|s| s.id).collect();
        let n = ids_a.len() + ids_b.len();
        let mv = |s: &mut Slot, from: &Monitor, to: &Monitor| {
            let (kx, ky) = (to.w as f32 / from.w.max(1) as f32, to.h as f32 / from.h.max(1) as f32);
            let k = kx.min(ky);
            let (cx, cy) = ((s.x + s.w / 2.0 - from.x as f32) * kx, (s.y + s.h / 2.0 - from.y as f32) * ky);
            if (kx - 1.0).abs() > 0.001 || (ky - 1.0).abs() > 0.001 {
                s.w = (s.w * k).round();
                s.h = (s.h * k).round();
            }
            s.x = (to.x as f32 + cx - s.w / 2.0).round();
            s.y = (to.y as f32 + cy - s.h / 2.0).round();
        };
        self.change(|l, mons| {
            for s in l.slots.iter_mut() {
                if ids_a.contains(&s.id) {
                    mv(s, &va, &vb);
                    model::snap_into(s, mons);
                } else if ids_b.contains(&s.id) {
                    mv(s, &vb, &va);
                    model::snap_into(s, mons);
                }
            }
        });
        self.toast(self.tf("swap_done", &[&n.to_string()]), false);
    }

    /// `only_new`: only the monitors never checked (first launch, new monitor); otherwise all of them.
    pub fn start_visible(&mut self, only_new: bool) {
        let list: Vec<String> = self.env.monitors.iter().filter(|m| !only_new || !self.cfg.visible.iter().any(|a| a.key == model::monitor_key(m))).map(|m| m.name.clone()).collect();
        if list.is_empty() {
            return;
        }
        for n in &list {
            if let Some(m) = self.env.monitors.iter().find(|m| &m.name == n) {
                let k = model::monitor_key(m);
                if !self.cfg.visible.iter().any(|a| a.key == k) {
                    self.cfg.visible.push(model::VisibleArea { key: k, custom: false, margins: [0; 4], lock: false });
                }
            }
        }
        self.vis = Some(VisWizard { list, idx: 0, edge: None, drag: None, layout_before: self.layout.clone() });
    }

    fn vis_area_mut(&mut self, m: &Monitor) -> &mut model::VisibleArea {
        let k = model::monitor_key(m);
        let i = self.cfg.visible.iter().position(|a| a.key == k).unwrap_or_else(|| {
            self.cfg.visible.push(model::VisibleArea { key: k, custom: false, margins: [0; 4], lock: false });
            self.cfg.visible.len() - 1
        });
        &mut self.cfg.visible[i]
    }

    fn finish_visible(&mut self) {
        let Some(w) = self.vis.take() else { return };
        self.cfg.save();
        // pictures already placed now respect the visible areas
        let vis = self.place_mons();
        self.layout = w.layout_before.clone();
        self.change(|l, _| {
            for s in l.slots.iter_mut().filter(|s| s.enabled) {
                if !vis.iter().any(|m| model::inside(s, m)) {
                    model::snap_into(s, &vis);
                }
            }
        });
        self.toast(self.t("vis_saved"), false);
    }

    /// Controls shared by the main window and the frame drawn on the monitor itself.
    fn vis_controls(&mut self, ui: &mut egui::Ui, m: &Monitor) -> Option<bool> {
        let (idx, n) = self.vis.as_ref().map(|w| (w.idx, w.list.len())).unwrap_or((0, 1));
        let mut out = None;
        ui.label(RichText::new(self.tf("vis_step", &[&(idx + 1).to_string(), &n.to_string(), m.name.trim_start_matches("\\\\.\\"), &format!("{} × {}", m.w, m.h)])).strong().size(15.0).color(TEXT));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("attr_q")).size(13.0));
            self.attr_combo(ui, m, None);
        });
        ui.add_space(4.0);
        let a = self.vis_area_mut(m).clone();
        let mut custom = a.custom;
        ui.radio_value(&mut custom, false, RichText::new(self.t("vis_full")).size(13.5));
        ui.radio_value(&mut custom, true, RichText::new(self.t("vis_custom")).size(13.5));
        if custom != a.custom {
            self.vis_area_mut(m).custom = custom;
        }
        if custom {
            let mut lock = a.lock;
            ui.checkbox(&mut lock, RichText::new(self.t("vis_lock")).size(13.0)).on_hover_text(self.t("vis_lock_tip"));
            if lock != a.lock {
                let am = self.vis_area_mut(m);
                if lock {
                    am.lock_now(m);
                } else {
                    am.lock = false;
                }
            }
            let a = self.vis_area_mut(m).clone();
            let tip = self.t("vis_step_tip").to_string();
            if a.lock {
                let (x, y, w, h) = a.rect(m);
                let (mut nx, mut ny, mut nw) = (x, y, w);
                egui::Grid::new(("vis_lgrid", &m.name)).num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                    ui.label(self.t("vis_corner"));
                    ui.horizontal(|ui| {
                        nx -= step_button(ui, ("cx-", &m.name), Some(Dir::Left), "", &tip);
                        nx += step_button(ui, ("cx+", &m.name), Some(Dir::Right), "", &tip);
                        ny -= step_button(ui, ("cy-", &m.name), Some(Dir::Up), "", &tip);
                        ny += step_button(ui, ("cy+", &m.name), Some(Dir::Down), "", &tip);
                        ui.add(egui::DragValue::new(&mut nx).range(0..=m.w).prefix("x ").suffix(" px").speed(1.0));
                        ui.add(egui::DragValue::new(&mut ny).range(0..=m.h).prefix("y ").suffix(" px").speed(1.0));
                    });
                    ui.end_row();
                    ui.label(self.t("vis_size"));
                    ui.horizontal(|ui| {
                        nw -= step_button(ui, ("sz-", &m.name), None, "-", &tip);
                        nw += step_button(ui, ("sz+", &m.name), None, "+", &tip);
                        ui.add(egui::DragValue::new(&mut nw).range(0..=m.w).suffix(" px").speed(1.0));
                        ui.label(RichText::new(format!("× {h} px")).monospace().color(MUTED));
                    });
                    ui.end_row();
                });
                if (nx, ny) != (x, y) {
                    self.vis_area_mut(m).move_corner(m, nx, ny);
                } else if nw != w {
                    self.vis_area_mut(m).set_locked(m, x, y, nw);
                }
            } else {
                let mut mg = a.margins;
                egui::Grid::new(("vis_grid", &m.name)).num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                    // each edge: the arrows move it on screen; the value is the hidden band in pixels
                    let rows: [(&str, Dir, Dir, i32); 4] = [("vis_left", Dir::Left, Dir::Right, 1), ("vis_top", Dir::Up, Dir::Down, 1), ("vis_right", Dir::Left, Dir::Right, -1), ("vis_bottom", Dir::Up, Dir::Down, -1)];
                    for (i, (k, d1, d2, sign)) in rows.iter().enumerate() {
                        ui.label(self.t(k));
                        ui.horizontal(|ui| {
                            let a1 = step_button(ui, ("e1", i, &m.name), Some(*d1), "", &tip);
                            let a2 = step_button(ui, ("e2", i, &m.name), Some(*d2), "", &tip);
                            mg[i] += sign * (a2 - a1);
                            let max = if i % 2 == 0 { m.w / 3 } else { m.h / 3 };
                            ui.add(egui::DragValue::new(&mut mg[i]).range(0..=max).suffix(" px").speed(1.0));
                            mg[i] = mg[i].clamp(0, max);
                        });
                        ui.end_row();
                    }
                });
                if mg != a.margins {
                    self.vis_area_mut(m).margins = mg;
                }
            }
            let v = model::visible_monitors(std::slice::from_ref(m), &self.cfg.visible)[0].clone();
            ui.label(RichText::new(self.tf("vis_result", &[&format!("{} × {}", v.w, v.h)])).color(CYAN).monospace());
            let how = if self.vis_area_mut(m).lock { "vis_how_lock" } else { "vis_how" };
            ui.label(RichText::new(self.t(how)).size(12.0).color(MUTED));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(self.t("vis_later")).clicked() {
                out = Some(false);
            }
            if idx > 0 && ui.button(self.t("vis_prev")).clicked() {
                if let Some(w) = self.vis.as_mut() {
                    w.idx -= 1;
                    w.edge = None;
                }
            }
            let last = idx + 1 >= n;
            if ui.add(theme::primary_button(self.t(if last { "vis_done" } else { "vis_next" }))).clicked() {
                if last {
                    out = Some(true);
                } else if let Some(w) = self.vis.as_mut() {
                    w.idx += 1;
                    w.edge = None;
                }
            }
        });
        out
    }

    fn visible_wizard(&mut self, ctx: &egui::Context) {
        let Some(w) = self.vis.as_ref() else { return };
        let Some(m) = self.env.monitors.iter().find(|m| m.name == w.list[w.idx.min(w.list.len() - 1)]).cloned() else {
            self.vis = None;
            return;
        };
        let mut result: Option<bool> = None;
        // ---- in the main window
        #[allow(deprecated)]
        let id = egui::Id::new("vis_modal");
        egui::Modal::new(id).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.heading(self.t("vis_title"));
            ui.label(RichText::new(self.t("vis_intro")).size(12.5).color(MUTED));
            ui.add_space(8.0);
            if let Some(r) = self.vis_controls(ui, &m) {
                result = Some(r);
            }
        });
        // ---- frame drawn on the physical monitor
        let ppp = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.1);
        let vb = egui::ViewportBuilder::default()
            .with_title("DCS Display Mapper - visible area")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_position(pos2(m.x as f32 / ppp, m.y as f32 / ppp))
            .with_inner_size(vec2(m.w as f32 / ppp, m.h as f32 / ppp));
        let vid = egui::ViewportId::from_hash_of(("ddm-visible", &m.name));
        ctx.show_viewport_immediate(vid, vb, |ui, _| {
            let r = ui.ctx().content_rect();
            let to_pt = |px: f32, horiz: bool| if horiz { r.left() + px / m.w as f32 * r.width() } else { r.top() + px / m.h as f32 * r.height() };
            let to_px = |pt: f32, horiz: bool| if horiz { (pt - r.left()) / r.width() * m.w as f32 } else { (pt - r.top()) / r.height() * m.h as f32 };
            let a = self.vis_area_mut(&m).clone();
            let mg = if a.custom { a.margins } else { [0; 4] };
            let vr = Rect::from_min_max(pos2(to_pt(mg[0] as f32, true), to_pt(mg[1] as f32, false)), pos2(to_pt(m.w as f32 - mg[2] as f32, true), to_pt(m.h as f32 - mg[3] as f32, false)));
            let p = ui.painter().clone();
            p.rect_filled(r.expand(4.0), CornerRadius::ZERO, Color32::from_rgb(0x0A, 0x0E, 0x12));
            // hidden bands
            for band in [Rect::from_min_max(r.min, pos2(r.right(), vr.top())), Rect::from_min_max(pos2(r.left(), vr.bottom()), r.max), Rect::from_min_max(pos2(r.left(), vr.top()), pos2(vr.left(), vr.bottom())), Rect::from_min_max(pos2(vr.right(), vr.top()), pos2(r.right(), vr.bottom()))] {
                if band.is_positive() {
                    p.rect_filled(band, CornerRadius::ZERO, Color32::from_rgb(0x4A, 0x14, 0x1A));
                }
            }
            // grid inside the visible area
            let mut gx = vr.left() + 40.0;
            while gx < vr.right() {
                p.line_segment([pos2(gx, vr.top()), pos2(gx, vr.bottom())], Stroke::new(1.0, Color32::from_white_alpha(10)));
                gx += 40.0;
            }
            let mut gy = vr.top() + 40.0;
            while gy < vr.bottom() {
                p.line_segment([pos2(vr.left(), gy), pos2(vr.right(), gy)], Stroke::new(1.0, Color32::from_white_alpha(10)));
                gy += 40.0;
            }
            if a.custom && a.lock {
                // locked proportions: one frame, its top-left corner is the anchor
                p.rect_stroke(vr.shrink(2.0), CornerRadius::ZERO, Stroke::new(4.0, ACCENT), egui::StrokeKind::Middle);
                p.circle_filled(vr.left_top() + vec2(10.0, 10.0), 9.0, AMBER);
                let (x, y, w, h) = a.rect(&m);
                p.text(vr.left_top() + vec2(26.0, 4.0), Align2::LEFT_TOP, format!("x {x}  y {y}"), FontId::proportional(14.0), AMBER);
                p.text(pos2(vr.center().x, vr.bottom() - 14.0), Align2::CENTER_BOTTOM, format!("{w} × {h} px"), FontId::proportional(14.0), Color32::from_rgb(0x9F, 0xE8, 0xC8));
            } else {
                // the four edges: what you see of them tells you whether they are hidden
                let (sel, drag) = self.vis.as_ref().map(|w| (w.edge, w.drag)).unwrap_or((None, None));
                let edges = [
                    [vr.left_top(), vr.left_bottom()],
                    [vr.left_top(), vr.right_top()],
                    [vr.right_top(), vr.right_bottom()],
                    [vr.left_bottom(), vr.right_bottom()],
                ];
                for (i, e) in edges.iter().enumerate() {
                    let col = if sel == Some(i) || drag == Some(i) { AMBER } else { ACCENT };
                    let off = match i {
                        0 => vec2(2.0, 0.0),
                        1 => vec2(0.0, 2.0),
                        2 => vec2(-2.0, 0.0),
                        _ => vec2(0.0, -2.0),
                    };
                    p.line_segment([e[0] + off, e[1] + off], Stroke::new(4.0, col));
                }
                // corner ticks + margin values
                for (i, k) in ["vis_left", "vis_top", "vis_right", "vis_bottom"].iter().enumerate() {
                    let c = match i {
                        0 => pos2(vr.left() + 14.0, vr.center().y),
                        1 => pos2(vr.center().x, vr.top() + 14.0),
                        2 => pos2(vr.right() - 14.0, vr.center().y),
                        _ => pos2(vr.center().x, vr.bottom() - 14.0),
                    };
                    let al = match i {
                        0 => Align2::LEFT_CENTER,
                        1 => Align2::CENTER_TOP,
                        2 => Align2::RIGHT_CENTER,
                        _ => Align2::CENTER_BOTTOM,
                    };
                    p.text(c, al, format!("{} {} px", self.t(k), mg[i]), FontId::proportional(14.0), if sel == Some(i) { AMBER } else { Color32::from_rgb(0x9F, 0xE8, 0xC8) });
                }
            }
            // mouse: drag an edge, click to pick it for the arrow keys
            let locked = a.custom && a.lock;
            if locked {
                // drag anywhere: the frame follows; arrows move it, + / - resize (Shift: 10 px)
                let resp = ui.interact(r, egui::Id::new("vis_bg"), egui::Sense::drag());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Move);
                }
                let (x, y, w, _) = a.rect(&m);
                let (mut nx, mut ny, mut nw) = (x, y, w);
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let acc_id = egui::Id::new(("vis_acc", &m.name));
                    let mut acc: egui::Vec2 = ui.data(|dd| dd.get_temp(acc_id)).unwrap_or_default();
                    acc += vec2(d.x / r.width() * m.w as f32, d.y / r.height() * m.h as f32);
                    let (ix, iy) = (acc.x.trunc() as i32, acc.y.trunc() as i32);
                    nx += ix;
                    ny += iy;
                    acc -= vec2(ix as f32, iy as f32);
                    ui.data_mut(|dd| dd.insert_temp(acc_id, acc));
                }
                ui.ctx().input(|i| {
                    let st = if i.modifiers.shift { 10 } else { 1 };
                    if i.key_pressed(egui::Key::ArrowLeft) { nx -= st }
                    if i.key_pressed(egui::Key::ArrowRight) { nx += st }
                    if i.key_pressed(egui::Key::ArrowUp) { ny -= st }
                    if i.key_pressed(egui::Key::ArrowDown) { ny += st }
                    if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) { nw += st }
                    if i.key_pressed(egui::Key::Minus) { nw -= st }
                });
                if (nx, ny) != (x, y) {
                    self.vis_area_mut(&m).move_corner(&m, nx, ny);
                } else if nw != w {
                    self.vis_area_mut(&m).set_locked(&m, x, y, nw);
                }
            } else {
                let resp = ui.interact(r, egui::Id::new("vis_bg"), egui::Sense::click_and_drag());
                let near = |pt: Pos2| -> Option<usize> {
                    let d = [(pt.x - vr.left()).abs(), (pt.y - vr.top()).abs(), (pt.x - vr.right()).abs(), (pt.y - vr.bottom()).abs()];
                    let (i, best) = d.iter().enumerate().fold((0, f32::MAX), |acc, (i, &v)| if v < acc.1 { (i, v) } else { acc });
                    (best < 26.0).then_some(i)
                };
                if let Some(pt) = resp.hover_pos() {
                    if let Some(i) = self.vis.as_ref().and_then(|w| w.drag).or(near(pt)) {
                        ui.ctx().set_cursor_icon(if i % 2 == 0 { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
                    }
                }
                if resp.drag_started() {
                    let e = resp.interact_pointer_pos().and_then(near);
                    if let Some(w) = self.vis.as_mut() {
                        w.drag = e;
                        if e.is_some() {
                            w.edge = e;
                        }
                    }
                }
                if let (Some(i), Some(pt)) = (self.vis.as_ref().and_then(|w| w.drag), resp.interact_pointer_pos()) {
                    if resp.dragged() {
                        let v = match i {
                            0 => to_px(pt.x, true),
                            1 => to_px(pt.y, false),
                            2 => m.w as f32 - to_px(pt.x, true),
                            _ => m.h as f32 - to_px(pt.y, false),
                        };
                        let max = if i % 2 == 0 { m.w / 3 } else { m.h / 3 };
                        let a = self.vis_area_mut(&m);
                        a.custom = true;
                        a.margins[i] = (v.round() as i32).clamp(0, max);
                    }
                }
                if resp.drag_stopped() {
                    if let Some(w) = self.vis.as_mut() {
                        w.drag = None;
                    }
                }
                if resp.clicked() {
                    let e = resp.interact_pointer_pos().and_then(near);
                    if let Some(w) = self.vis.as_mut() {
                        w.edge = e;
                    }
                }
                // keyboard: arrows move the picked edge (Shift = 10 px), Tab = next edge
                let (dx, dy, tab, shift) = ui.ctx().input(|i| {
                    let s = if i.modifiers.shift { 10 } else { 1 };
                    let mut d = (0, 0);
                    if i.key_pressed(egui::Key::ArrowLeft) { d.0 -= s }
                    if i.key_pressed(egui::Key::ArrowRight) { d.0 += s }
                    if i.key_pressed(egui::Key::ArrowUp) { d.1 -= s }
                    if i.key_pressed(egui::Key::ArrowDown) { d.1 += s }
                    (d.0, d.1, i.key_pressed(egui::Key::Tab), i.modifiers.shift)
                });
                let _ = shift;
                if tab {
                    if let Some(w) = self.vis.as_mut() {
                        w.edge = Some(w.edge.map(|e| (e + 1) % 4).unwrap_or(0));
                    }
                }
                if let Some(e) = self.vis.as_ref().and_then(|w| w.edge) {
                    // moving an edge towards the centre grows the margin
                    let delta = match e {
                        0 => dx,
                        1 => dy,
                        2 => -dx,
                        _ => -dy,
                    };
                    if delta != 0 {
                        let max = if e % 2 == 0 { m.w / 3 } else { m.h / 3 };
                        let a = self.vis_area_mut(&m);
                        a.custom = true;
                        a.margins[e] = (a.margins[e] + delta).clamp(0, max);
                    }
                }
            }
            // controls in the middle of the monitor
            egui::Area::new(egui::Id::new("vis_panel")).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ui.ctx(), |ui| {
                let compact = r.width() < 560.0 || r.height() < 420.0;
                egui::Frame::new().fill(Color32::from_rgba_unmultiplied(0x12, 0x18, 0x1E, 235)).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(if compact { 8 } else { 16 })).show(ui, |ui| {
                    if compact {
                        // small MFD screen: the full controls are in the main window
                        let (idx, n) = self.vis.as_ref().map(|w| (w.idx, w.list.len())).unwrap_or((0, 1));
                        ui.label(RichText::new(format!("{}/{}  {}×{}", idx + 1, n, m.w, m.h)).strong().size(12.0));
                        let last = idx + 1 >= n;
                        if ui.add(theme::primary_button(self.t(if last { "vis_done" } else { "vis_next" }))).clicked() {
                            if last {
                                result = Some(true);
                            } else if let Some(w) = self.vis.as_mut() {
                                w.idx += 1;
                                w.edge = None;
                            }
                        }
                        return;
                    }
                    ui.set_max_width(440.0);
                    ui.label(RichText::new(self.t("vis_overlay_help")).size(12.5).color(MUTED));
                    ui.add_space(6.0);
                    if let Some(r) = self.vis_controls(ui, &m) {
                        result = Some(r);
                    }
                });
            });
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                result = Some(false);
            }
        });
        if let Some(save) = result {
            if save {
                self.finish_visible();
            } else {
                // "later": keep what was set so far for the monitors already passed, nothing else changes
                self.cfg.save();
                self.vis = None;
            }
        }
    }
}

/// Arrow keys with a picked corner: that corner moves by (dx, dy), the opposite one stays put.
/// A locked shape keeps its ratio (the axis of the key decides the size).
fn key_resize(s: &mut Slot, c: Corner, dx: f32, dy: f32) {
    const MIN: f32 = 16.0;
    let (l, t, r, b) = (s.x, s.y, s.x + s.w, s.y + s.h);
    let (mut w, mut h) = match c {
        Corner::NW => (s.w - dx, s.h - dy),
        Corner::NE => (s.w + dx, s.h - dy),
        Corner::SW => (s.w - dx, s.h + dy),
        Corner::SE => (s.w + dx, s.h + dy),
    };
    if s.lock {
        let a = if s.aspect > 0.0 { s.aspect } else { s.w / s.h.max(1.0) };
        if dx != 0.0 {
            h = w / a;
        } else {
            w = h * a;
        }
        if w < MIN || h < MIN {
            return;
        }
    }
    let (w, h) = (w.max(MIN), h.max(MIN));
    match c {
        Corner::NW => (s.x, s.y) = (r - w, b - h),
        Corner::NE => (s.x, s.y) = (l, b - h),
        Corner::SW => (s.x, s.y) = (r - w, t),
        Corner::SE => (s.x, s.y) = (l, t),
    }
    (s.w, s.h) = (w, h);
}

// ---------------------------------------------------------------- UI state

#[derive(Clone, Copy, PartialEq, Debug)]
enum Corner {
    NW,
    NE,
    SW,
    SE,
}

struct Drag {
    id: u32,
    corner: Option<Corner>,
    start: Pos2,
    orig: (f32, f32, f32, f32),
    before: Layout,
    moved: bool,
}

/// Automatic update state.
pub enum Upd {
    Idle,
    /// asking GitHub (true = asked from the menu: tell the result)
    Checking(std::sync::mpsc::Receiver<Result<Option<crate::update::Release>, String>>, bool),
    Available(crate::update::Release),
    Downloading(crate::update::Release, std::sync::mpsc::Receiver<Result<PathBuf, String>>),
    /// "Later": no banner until the next start
    Later,
}

pub enum Modal {
    /// Wi-Fi tablets window
    Wifi,
    Welcome,
    ConfirmApply,
    Applied { path: String, w: i64, h: i64, appset: bool },
    ConfirmRestoreGroup(u64),
    ConfirmRestoreAll,
    ConfirmQuit,
    ConfirmImportSetup(usize),
    ImportMismatch(Box<model::ConfigFile>),
    Folders { install: String, saved: String },
    History,
    Shortcuts,
    About,
    Swap { a: String, b: String },
    OriginalBackup,
    Diagnostic,
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Diag {
    Ok,
    Warn,
    Fail,
    Info,
}

/// Donations and support (same links in every app of the studio).
pub const KOFI_URL: &str = "https://ko-fi.com/fabianfuchs";
pub const DISCORD_URL: &str = "https://discord.gg/DM8kzF3gJE";

pub trait Dialogs {
    fn save_file(&self, default_name: &str) -> Option<PathBuf>;
    fn open_file(&self) -> Option<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    fn save_zip(&self, _default_name: &str) -> Option<PathBuf> {
        None
    }
    fn open_zip(&self) -> Option<PathBuf> {
        None
    }
}

pub struct NativeDialogs;
impl Dialogs for NativeDialogs {
    #[cfg(windows)]
    fn save_file(&self, name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().add_filter("DCS Display Mapper", &[model::CONFIG_EXT]).set_file_name(name).save_file()
    }
    #[cfg(windows)]
    fn open_file(&self) -> Option<PathBuf> {
        rfd::FileDialog::new().add_filter("DCS Display Mapper", &[model::CONFIG_EXT, "json"]).pick_file()
    }
    #[cfg(windows)]
    fn pick_folder(&self) -> Option<PathBuf> {
        rfd::FileDialog::new().pick_folder()
    }
    #[cfg(not(windows))]
    fn save_file(&self, _n: &str) -> Option<PathBuf> {
        std::env::var("DDM_TEST_SAVE").ok().map(PathBuf::from)
    }
    #[cfg(not(windows))]
    fn open_file(&self) -> Option<PathBuf> {
        std::env::var("DDM_TEST_OPEN").ok().map(PathBuf::from)
    }
    #[cfg(not(windows))]
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    #[cfg(windows)]
    fn save_zip(&self, name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().add_filter("Zip", &["zip"]).set_file_name(name).save_file()
    }
    #[cfg(windows)]
    fn open_zip(&self) -> Option<PathBuf> {
        rfd::FileDialog::new().add_filter("Zip", &["zip"]).pick_file()
    }
    #[cfg(not(windows))]
    fn save_zip(&self, _n: &str) -> Option<PathBuf> {
        std::env::var("DDM_TEST_SAVE_ZIP").ok().map(PathBuf::from)
    }
    #[cfg(not(windows))]
    fn open_zip(&self) -> Option<PathBuf> {
        std::env::var("DDM_TEST_OPEN_ZIP").ok().map(PathBuf::from)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Mode {
    #[default]
    Displays,
    Bindings,
    Advanced,
}

pub struct App {
    pub cfg: Config,
    pub env: Env,
    pub layout: Layout,
    pub undo: Vec<Layout>,
    pub redo: Vec<Layout>,
    pub sel: Option<u32>,
    drag: Option<Drag>,
    wheel_before: Option<(Layout, f64)>,
    pub toast: Option<(String, bool, f64)>,
    pub modal: Option<Modal>,
    clean: Layout,
    zoom: f32,
    pan: egui::Vec2,
    add_name: String,
    /// proportions being typed in the inspector: (frame id, text)
    ratio_edit: (u32, String),
    guides: Vec<(bool, f32)>,
    last_poll: f64,
    last_title: String,
    allow_close: bool,
    drift_hidden: bool,
    /// monitors of the last Apply that are not connected now
    mon_missing: Vec<Monitor>,
    /// the layout followed its monitors while DCS was running: apply when DCS closes
    mon_apply_pending: bool,
    /// a new monitor set seen once, waiting to be confirmed by the next look
    mon_seen: Option<Vec<Monitor>>,
    /// Wi-Fi tablets server (None = off; never started by itself)
    wifi: Option<crate::stream::Server>,
    pub mode: Mode,
    /// visible-area wizard (bezel calibration), see visible_wizard()
    vis: Option<VisWizard>,
    vis_prompted: bool,
    /// aircraft (module id) whose displays only are shown on the canvas
    focus_ac: Option<String>,
    /// show the original-backup popup once
    backup_notice: bool,
    pub bind: crate::bindings::ui::BindingsUi,
    pub dialogs: Box<dyn Dialogs>,
    tray_pick: Option<u32>,
    step: f32,
    /// corner picked by a click on its dot: the arrow keys then resize from it (opposite corner fixed)
    key_corner: Option<(u32, Corner)>,
    upd: Upd,
    /// advanced exports scan: (result, report text, where the report was saved)
    adv: Option<(crate::advanced::Scan, String, Option<PathBuf>)>,
    /// advanced exports: show only the indicators drawn in the HUD-only view (Alt+F1)
    adv_hud_only: bool,
    panels: PanelCache,
    bezel_tex: BezelCache,
    bezel_touch: std::sync::Arc<std::sync::Mutex<BezelTouch>>,
}

/// Bezel pictures, one per exported display, rendered in the background.
#[derive(Default)]
struct BezelCache {
    /// display name -> (what it was made for, texture)
    done: std::collections::HashMap<String, (u64, egui::TextureHandle)>,
    busy: std::collections::HashMap<String, u64>,
    tx_rx: Option<(std::sync::mpsc::Sender<(String, u64, usize, usize, Vec<u8>)>, std::sync::mpsc::Receiver<(String, u64, usize, usize, Vec<u8>)>)>,
    /// last time the bezel windows were told not to take the focus
    noact: f64,
}

/// A finger (or the mouse) held on a bezel control.
struct Held {
    window: egui::ViewportId,
    action: crate::bezel::Action,
    t0: f64,
    last: f64,
    long_done: bool,
    drag: f32,
    last_pos: Pos2,
}

#[derive(Default)]
struct BezelTouch {
    sender: Option<crate::dcsbios::Sender>,
    held: Option<Held>,
    /// what was sent last (shown in the inspector)
    last: String,
}

impl BezelTouch {
    fn send(&mut self, line: &str) {
        self.sender.get_or_insert_with(crate::dcsbios::Sender::new).send(line);
        self.last = line.to_string();
    }
}

/// Cockpit panel pictures, one per monitor, rendered in the background (about a second each).
#[derive(Default)]
struct PanelCache {
    /// monitor name -> (what it was made for, texture)
    done: std::collections::HashMap<String, (u64, egui::TextureHandle)>,
    /// monitor name -> what is being rendered
    busy: std::collections::HashMap<String, u64>,
    tx_rx: Option<(std::sync::mpsc::Sender<(String, u64, usize, usize, Vec<u8>)>, std::sync::mpsc::Receiver<(String, u64, usize, usize, Vec<u8>)>)>,
}

impl App {
    pub fn new(ctx: &egui::Context, dialogs: Box<dyn Dialogs>) -> App {
        theme::apply(ctx);
        let mut cfg = Config::load();
        crate::aspects::set_user(&cfg.aspects);
        if cfg.lang.is_none() {
            cfg.lang = Some(platform::system_lang().into());
        }
        let mut app = App {
            cfg,
            env: Env::default(),
            layout: Layout::default(),
            undo: vec![],
            redo: vec![],
            sel: None,
            drag: None,
            wheel_before: None,
            toast: None,
            modal: None,
            clean: Layout::default(),
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            add_name: String::new(),
            ratio_edit: (0, String::new()),
            guides: vec![],
            last_poll: 0.0,
            last_title: String::new(),
            allow_close: false,
            drift_hidden: false,
            mon_missing: vec![],
            mon_apply_pending: false,
            mon_seen: None,
            wifi: None,
            mode: Mode::Displays,
            vis: None,
            vis_prompted: false,
            focus_ac: None,
            backup_notice: false,
            bind: Default::default(),
            panels: PanelCache::default(),
            bezel_tex: BezelCache::default(),
            bezel_touch: Default::default(),
            dialogs,
            tray_pick: None,
            step: 10.0,
            key_corner: None,
            upd: Upd::Idle,
            adv: None,
            adv_hud_only: false,
        };
        app.detect(true);
        match app.cfg.layout.clone() {
            Some(mut l) if !l.slots.is_empty() => {
                for sl in &mut l.slots {
                    sl.margin = [0.0; 4]; // the black-frame feature was removed
                }
                app.layout = l
            }
            _ => {
                // nothing placed automatically: cockpit view on the main monitor, every display waits in "Unplaced"
                let vis = app.place_mons();
                model::auto_layout_with(&mut app.layout, &vis, &app.env.modules, false, &app.cfg.mon_attrs);
                for s in app.layout.slots.iter_mut().filter(|s| !s.center) {
                    s.enabled = false;
                }
                app.persist();
            }
        }
        app.clean = app.applied_layout_guess();
        if !app.cfg.welcome_done {
            app.modal = Some(Modal::Welcome);
        }
        app.ensure_original_backup();
        app.check_monitors(true);
        if app.cfg.auto_update && std::env::var_os("DDM_NO_UPDATE").is_none() {
            app.start_update_check(false);
        }
        app
    }

    // ---------------------------------------------------------------- automatic update

    fn start_update_check(&mut self, manual: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::update::check(env!("CARGO_PKG_VERSION")));
        });
        self.upd = Upd::Checking(rx, manual);
    }

    /// Help › Check for updates: asks GitHub when automatic updates are on, else opens the page.
    fn check_updates_clicked(&mut self) {
        if self.cfg.auto_update {
            self.start_update_check(true);
        } else {
            platform::open_path(std::path::Path::new(crate::update::RELEASES_PAGE));
        }
    }

    fn set_auto_update(&mut self, on: bool) {
        self.cfg.auto_update = on;
        self.cfg.save();
        if on && matches!(self.upd, Upd::Idle | Upd::Later) {
            self.start_update_check(false);
        }
    }

    /// Polls the background work and draws the banner when a version is available.
    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        match std::mem::replace(&mut self.upd, Upd::Idle) {
            Upd::Checking(rx, manual) => match rx.try_recv() {
                Ok(Ok(Some(r))) => self.upd = Upd::Available(r),
                Ok(Ok(None)) => {
                    if manual {
                        let t = self.tf("upd_none", &[env!("CARGO_PKG_VERSION")]);
                        self.toast(t, false);
                    }
                }
                Ok(Err(e)) => {
                    if manual {
                        let t = self.tf("upd_check_failed", &[&e]);
                        self.toast(t, true);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.upd = Upd::Checking(rx, manual);
                    ctx.request_repaint_after(std::time::Duration::from_millis(300));
                }
                Err(_) => {}
            },
            Upd::Downloading(r, rx) => match rx.try_recv() {
                Ok(Ok(path)) => {
                    let exe = std::env::current_exe().unwrap_or_default();
                    match crate::update::install(&path, &exe) {
                        Ok(()) => {
                            self.persist();
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            self.upd = Upd::Idle;
                        }
                        Err(e) => {
                            self.modal = Some(Modal::Error(self.tf("upd_install_failed", &[&e])));
                            self.upd = Upd::Available(r);
                        }
                    }
                }
                Ok(Err(e)) => {
                    let why = match e.as_str() {
                        "sha_mismatch" => self.t("upd_sha_mismatch").to_string(),
                        "sha_missing" => self.t("upd_sha_missing").to_string(),
                        _ => e,
                    };
                    self.modal = Some(Modal::Error(self.tf("upd_download_failed", &[&why])));
                    self.upd = Upd::Available(r);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.upd = Upd::Downloading(r, rx);
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                Err(_) => self.upd = Upd::Available(r),
            },
            other => self.upd = other,
        }
        let (rel, busy) = match &self.upd {
            Upd::Available(r) => (r.clone(), false),
            Upd::Downloading(r, _) => (r.clone(), true),
            _ => return,
        };
        egui::Panel::top("update").exact_size(38.0).frame(egui::Frame::new().fill(alpha(ACCENT, 28)).inner_margin(egui::Margin::symmetric(14, 5)).stroke(Stroke::new(1.0, alpha(ACCENT, 120)))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if busy {
                    ui.spinner();
                    ui.label(RichText::new(self.tf("upd_downloading", &[&rel.version])).color(TEXT));
                    return;
                }
                ui.label(RichText::new(self.tf("upd_available", &[&rel.version, env!("CARGO_PKG_VERSION")])).color(TEXT).strong());
                let dcs = self.env.dcs_running;
                let tip = if dcs { self.t("upd_install_dcs") } else { self.t("upd_install_tip") };
                if ui.add_enabled(!dcs, theme::primary_button(self.t("upd_install"))).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let r2 = rel.clone();
                    let dir = platform::config_dir().join("update");
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::update::download(&r2, &dir));
                    });
                    self.upd = Upd::Downloading(rel.clone(), rx);
                }
                if ui.button(self.t("upd_notes")).on_hover_text(&rel.page).clicked() {
                    platform::open_path(std::path::Path::new(&rel.page));
                }
                if ui.button(self.t("upd_later")).clicked() {
                    self.upd = Upd::Later;
                }
            });
        });
    }

    pub fn lang(&self) -> Lang {
        if self.cfg.lang.as_deref() == Some("fr") {
            Lang::Fr
        } else {
            Lang::En
        }
    }
    pub fn t(&self, k: &str) -> &'static str {
        tr(self.lang(), k)
    }
    fn tf(&self, k: &str, args: &[&str]) -> String {
        let mut s = self.t(k).to_string();
        for a in args {
            s = s.replacen("{}", a, 1);
        }
        s
    }
    /// Error codes from the engine ("err_x:detail") into sentences.
    fn err_text(&self, e: &str) -> String {
        let (code, detail) = e.split_once(':').unwrap_or((e, ""));
        let base = self.t(code);
        if base.starts_with('?') {
            e.to_string()
        } else if detail.is_empty() {
            base.to_string()
        } else {
            format!("{base} ({detail})")
        }
    }

    fn install(&self) -> PathBuf {
        PathBuf::from(&self.cfg.install)
    }
    fn saved(&self) -> PathBuf {
        PathBuf::from(&self.cfg.saved)
    }

    /// (Re)detect monitors, DCS folders, modules, files.
    pub fn detect(&mut self, folders: bool) {
        platform::init();
        if folders || !dcs::looks_like_install(&self.install()) {
            self.env.installs = detect_installs();
            if !dcs::looks_like_install(&self.install()) {
                if let Some(i) = self.env.installs.first() {
                    self.cfg.install = i.display().to_string();
                }
            }
        }
        self.env.saved_list = detect_saved(&self.install());
        if self.cfg.saved.is_empty() || !self.saved().is_dir() {
            if let Some(s) = self.env.saved_list.first() {
                self.cfg.saved = s.display().to_string();
            }
        }
        self.env.monitors = platform::monitors();
        self.env.modules = dcs::scan_all(&self.install(), &self.saved()).into_iter().filter(|m| !m.viewports.is_empty()).collect();
        crate::aspects::set_dcs(self.env.modules.iter().flat_map(|m| m.viewports.iter()).filter_map(|v| v.aspect.map(|a| (v.name.as_str(), a))));
        self.refresh_files();
        self.env.dcs_running = platform::dcs_running();
    }

    fn refresh_files(&mut self) {
        self.env.setups = dcs::list_setups(&self.install(), &self.saved());
        self.env.options = dcs::read_options(&self.saved());
        self.env.dcs_mons = dcs::dcs_monitors(&self.saved());
        self.env.journal = dcs::load_journal(&self.saved());
    }

    /// What DCS currently has, so "dirty" means "not yet applied".
    fn applied_layout_guess(&self) -> Layout {
        if self.is_applied() {
            self.layout.clone()
        } else {
            Layout { slots: vec![], ..Layout::default() }
        }
    }

    fn is_applied(&self) -> bool {
        let o = &self.env.options;
        let (w, h) = model::resolution(&self.layout, &self.env.monitors);
        if !(o.found && o.monitor_setup.eq_ignore_ascii_case(&self.layout.filename) && o.width == w && o.height == h && o.full_screen == "false") {
            return false;
        }
        self.setup_matches()
    }

    /// The DDM setup file in Saved Games holds exactly the current layout.
    fn setup_matches(&self) -> bool {
        let Some(sf) = self.env.setups.iter().find(|s| s.in_saved && s.file.eq_ignore_ascii_case(&format!("{}.lua", self.layout.filename))) else { return false };
        let mut a: Vec<(String, i64, i64, i64, i64)> = model::dcs_rects(&self.layout, &self.env.monitors).iter().map(|r| (r.name.clone(), r.x.round() as i64, r.y.round() as i64, r.w.round() as i64, r.h.round() as i64)).collect();
        let mut b: Vec<(String, i64, i64, i64, i64)> = sf.viewports.iter().filter(|r| r.name != "F4E_Dscg_Tv").map(|r| (r.name.clone(), r.x.round() as i64, r.y.round() as i64, r.w.round() as i64, r.h.round() as i64)).collect();
        a.sort();
        b.sort();
        a == b
    }

    pub fn dirty(&self) -> bool {
        self.layout != self.clean
    }

    /// Names of the layout that no installed aircraft exports (would need an aircraft mod,
    /// which fails the multiplayer integrity check). Empty when the aircraft list is unknown.
    pub fn non_native(&self) -> Vec<String> {
        if self.env.modules.is_empty() {
            return vec![];
        }
        let mut out = vec![];
        for s in self.layout.slots.iter().filter(|s| s.enabled && !s.center) {
            for n in &s.names {
                if !self.is_native(n) && !out.contains(n) {
                    out.push(n.clone());
                }
            }
        }
        out
    }
    fn is_native(&self, name: &str) -> bool {
        self.env.modules.is_empty() || self.env.modules.iter().any(|m| m.viewports.iter().any(|v| v.name == name))
    }

    /// What changed in DCS / Windows since the last "Apply", while the layout itself is unchanged.
    pub fn drift(&self) -> Vec<&'static str> {
        let Some(a) = &self.cfg.applied else { return vec![] };
        if a.layout != self.layout || self.env.dcs_running {
            return vec![];
        }
        let mut out = vec![];
        if !a.monitors.is_empty() && !self.env.monitors.is_empty() && a.monitors != self.env.monitors {
            out.push("drift_mon");
        }
        let o = &self.env.options;
        let (w, h) = model::resolution(&self.layout, &self.env.monitors);
        if !(o.found && o.monitor_setup.eq_ignore_ascii_case(&self.layout.filename) && o.width == w && o.height == h && o.full_screen == "false") {
            out.push("drift_opt");
        } else if !self.setup_matches() {
            out.push("drift_file");
        }
        out
    }

    fn persist(&mut self) {
        self.cfg.layout = Some(self.layout.clone());
        self.cfg.save();
    }

    /// Record an undo step (state before the change) and save.
    fn commit(&mut self, before: Layout) {
        if before != self.layout {
            self.undo.push(before);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        if self.sel.is_some_and(|id| !self.layout.slots.iter().any(|s| s.id == id && s.enabled)) {
            self.sel = None;
        }
        self.persist();
    }
    /// Monitors reduced to their visible area (bezel): used for every placement.
    pub fn place_mons(&self) -> Vec<Monitor> {
        model::visible_monitors(&self.env.monitors, &self.cfg.visible)
    }

    fn change(&mut self, f: impl FnOnce(&mut Layout, &[Monitor])) {
        let before = self.layout.clone();
        let mons = self.place_mons();
        f(&mut self.layout, &mons);
        self.commit(before);
    }
    pub fn do_undo(&mut self) {
        if let Some(l) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.layout, l));
            self.persist();
            self.toast(self.t("undone"), false);
        }
    }
    pub fn do_redo(&mut self) {
        if let Some(l) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.layout, l));
            self.persist();
            self.toast(self.t("redone"), false);
        }
    }

    pub fn toast(&mut self, msg: impl Into<String>, err: bool) {
        self.toast = Some((msg.into(), err, -1.0));
    }

    fn slot_mut(&mut self, id: u32) -> Option<&mut Slot> {
        self.layout.slots.iter_mut().find(|s| s.id == id)
    }
    fn slot(&self, id: u32) -> Option<&Slot> {
        self.layout.slots.iter().find(|s| s.id == id)
    }

    pub fn auto(&mut self) {
        let (mons, mods, po) = (self.place_mons(), self.env.modules.clone(), self.cfg.place_others);
        let (attrs, split) = (self.cfg.mon_attrs.clone(), self.cfg.split_frames);
        self.change(|l, m| {
            model::auto_layout_with(l, &mons, &mods, po, &attrs);
            if split {
                model::split_all(l, m);
            }
        });
        let f = self.focus_ac.clone();
        if f.is_some() {
            self.ensure_frames(f.as_deref());
        }
        self.sel = None;
        self.toast(self.t("auto_done"), false);
    }

    /// Displays of `module` (or of every ticked aircraft) that have no frame at all are put back in
    /// "Unplaced", so they can never just vanish.
    fn ensure_frames(&mut self, module: Option<&str>) {
        let names: Vec<String> = match module {
            Some(id) => self.env.modules.iter().filter(|m| m.id == id).flat_map(|m| m.viewports.iter().map(|v| v.name.clone())).collect(),
            None => model::selected_names(&self.layout, &self.env.modules),
        };
        let mut probe = self.layout.clone();
        if model::ensure_slots(&mut probe, &names) > 0 {
            self.change(|l, _| {
                model::ensure_slots(l, &names);
            });
        }
    }

    fn split_all(&mut self) {
        let mut n = 0;
        self.change(|l, m| n = model::split_all(l, m));
        let t = self.tf("split_done", &[&n.to_string()]);
        self.toast(t, false);
    }

    /// "Real proportions" block of the inspector: what DDM knows, where it comes from, a warning
    /// when the frame differs or mixes shapes, and the pilot's own correction.
    fn real_shape_ui(&mut self, ui: &mut egui::Ui, s: &Slot, v: &mut Slot, changed: &mut bool) {
        use crate::aspects::{self, Source};
        let names: Vec<String> = s.names.iter().filter(|n| n.as_str() != "Center").cloned().collect();
        if names.is_empty() {
            return;
        }
        ui.add_space(4.0);
        let mons = self.place_mons();
        let src_text = |me: &Self, src: Source| {
            me.t(match src {
                Source::User => "src_user",
                Source::Dcs => "src_dcs",
                Source::Known => "src_known",
                Source::Approx => "src_approx",
            })
        };
        if names.len() > 1 {
            // shared frame: each display's own shape
            ui.label(RichText::new(self.t("real_shapes")).size(11.5).color(MUTED)).on_hover_text(self.t("real_ratio_tip"));
            for n in &names {
                let (txt, col) = match aspects::lookup(n) {
                    Some((a, src)) => (format!("{n}  {}  ·  {}", aspects::ratio_text(a), src_text(self, src)), if src == Source::Approx { AMBER } else { TEXT }),
                    None => (format!("{n}  ?  ·  {}", self.t("src_unknown")), AMBER),
                };
                ui.add(egui::Label::new(RichText::new(txt).size(11.5).color(col)).wrap());
            }
            if aspects::for_names(&names).map(|x| x.1).unwrap_or(false) {
                ui.add(egui::Label::new(RichText::new(self.t("real_mixed")).size(11.5).color(AMBER)).wrap());
            } else if model::wrong_shape(v).is_some() && ui.button(self.t("real_apply")).on_hover_text(self.t("real_apply_tip")).clicked() {
                model::reshape_on_monitor(v, &mons);
                *changed = true;
            }
            return;
        }
        let name = names[0].clone();
        let known = aspects::lookup(&name);
        match known {
            Some((a, src)) => {
                let line = self.tf("real_ratio", &[&aspects::ratio_text(a), src_text(self, src)]);
                ui.add(egui::Label::new(RichText::new(line).size(12.0).color(if src == Source::Approx { AMBER } else { TEXT })).wrap()).on_hover_text(self.t("real_ratio_tip"));
            }
            None => {
                ui.add(egui::Label::new(RichText::new(self.t("real_unknown")).size(12.0).color(AMBER)).wrap()).on_hover_text(self.t("real_ratio_tip"));
            }
        }
        if model::wrong_shape(v).is_some() {
            ui.add(egui::Label::new(RichText::new(self.t("real_differs")).size(11.5).color(AMBER)).wrap());
            if ui.button(self.t("real_apply")).on_hover_text(self.t("real_apply_tip")).clicked() {
                model::reshape_on_monitor(v, &mons);
                *changed = true;
            }
        }
        // the pilot's own value
        if self.ratio_edit.0 != s.id {
            self.ratio_edit = (s.id, known.map(|(a, _)| aspects::ratio_text(a)).unwrap_or_default());
        }
        ui.label(RichText::new(self.t("real_set")).size(11.5).color(MUTED));
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.ratio_edit.1).desired_width(64.0).hint_text("3:4"));
            let parsed = aspects::parse_ratio(&self.ratio_edit.1);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(parsed.is_some(), egui::Button::new(self.t("real_keep"))).on_hover_text(self.t("real_keep_tip")).clicked() || enter) && parsed.is_some() {
                self.set_user_aspect(&names, parsed);
                model::reshape_on_monitor(v, &mons);
                *changed = true;
                let t = self.tf("real_kept", &[&aspects::ratio_text(parsed.unwrap())]);
                self.toast(t, false);
            }
        });
        if self.cfg.aspects.contains_key(&name) {
            let tip = match aspects::base_lookup(&name) {
                Some((a, src)) => self.tf("real_forget_tip", &[&format!("{}, {}", aspects::ratio_text(a), src_text(self, src))]),
                None => self.t("real_forget_tip_square").to_string(),
            };
            if ui.button(self.t("real_forget")).on_hover_text(tip).clicked() {
                self.set_user_aspect(&names, None);
                self.ratio_edit.0 = 0;
                model::reshape_on_monitor(v, &mons);
                *changed = true;
            }
        }
    }

    /// Every placed frame takes the real shape of its displays, where it stands.
    fn real_shapes_all(&mut self) {
        let mut n = 0;
        self.change(|l, mons| {
            for s in l.slots.iter_mut().filter(|s| s.enabled && model::wrong_shape(s).is_some()) {
                if model::reshape_on_monitor(s, mons) {
                    n += 1;
                }
            }
        });
        let t = self.tf("real_done", &[&n.to_string()]);
        self.toast(t, false);
    }

    /// Remember the pilot's proportions for these displays (None = forget them).
    fn set_user_aspect(&mut self, names: &[String], a: Option<f32>) {
        for n in names.iter().filter(|n| n.as_str() != "Center") {
            match a {
                Some(a) => {
                    self.cfg.aspects.insert(n.clone(), a);
                }
                None => {
                    self.cfg.aspects.remove(n);
                }
            }
        }
        crate::aspects::set_user(&self.cfg.aspects);
        self.cfg.save();
    }

    fn detach(&mut self, slot: u32, name: &str) {
        let mut new = None;
        self.change(|l, m| new = model::detach(l, slot, name, m));
        if new.is_some() {
            self.sel = new;
            let t = self.tf("detached", &[name]);
            self.toast(t, false);
        }
    }

    /// Cockpit view over several monitors: separate views or one stretched picture, bezels.
    fn views_ui(&mut self, ui: &mut egui::Ui) {
        let n_views = self.layout.slots.iter().filter(|s| s.enabled && s.center).count();
        let marked = self.env.monitors.iter().filter(|m| model::attr_of(&self.cfg.mon_attrs, m) == model::MonAttr::Main).count();
        if n_views < 2 && marked < 2 {
            return;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(self.tf("views_title", &[&marked.max(n_views).to_string()])).size(12.0).color(ACCENT).strong());
        let mut v = self.layout.views.clone();
        ui.radio_value(&mut v.stretched, false, self.t("views_separate")).on_hover_text(self.t("views_separate_tip"));
        ui.radio_value(&mut v.stretched, true, self.t("views_stretched")).on_hover_text(self.t("views_stretched_tip"));
        if !v.stretched {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.t("views_bezel")).size(11.5)).on_hover_text(self.t("views_bezel_tip"));
                ui.add(egui::DragValue::new(&mut v.bezel).range(0.0..=400.0).speed(1.0).suffix(" px"));
            });
            // which monitor holds the centre view, and how far the side views turn
            let mut mons: Vec<Monitor> = model::view_monitors(&self.layout, &self.env.monitors).into_iter().cloned().collect();
            mons.sort_by_key(|m| (m.x, m.y));
            if mons.len() >= 2 {
                let cur = self.layout.slots.iter().find(|s| s.enabled && s.center && s.view_dx == 0.0).and_then(|c| mons.iter().find(|m| (m.x as f32) <= c.x + 1.0 && c.x < (m.x + m.w) as f32)).map(|m| m.name.clone());
                let label = |m: &Monitor| format!("{} ({}×{})", m.name.trim_start_matches(r"\\.\"), m.w, m.h);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("views_center")).size(11.5)).on_hover_text(self.t("views_center_tip"));
                    let shown = cur.as_ref().and_then(|c| mons.iter().find(|m| &m.name == c)).map(label).unwrap_or_default();
                    egui::ComboBox::from_id_salt("views_center").selected_text(shown).show_ui(ui, |ui| {
                        for m in &mons {
                            if ui.selectable_label(cur.as_deref() == Some(m.name.as_str()), label(m)).clicked() {
                                v.center = Some(m.name.clone());
                            }
                        }
                    });
                });
                let has_left = self.layout.slots.iter().any(|s| s.enabled && s.center && s.view_dx < 0.0) || v.center.is_some();
                for (key, val, show) in [("views_angle_left", &mut v.angle_left, has_left), ("views_angle_right", &mut v.angle_right, true)] {
                    if !show {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.t(key)).size(11.5)).on_hover_text(self.t("views_angle_tip"));
                        ui.add(egui::DragValue::new(val).range(0.2..=1.5).speed(0.01).fixed_decimals(2));
                    });
                }
            }
        }
        if v != self.layout.views {
            let attrs = self.cfg.mon_attrs.clone();
            self.change(|l, mons| {
                l.views = v;
                model::set_views(l, mons, &attrs);
            });
        }
        ui.add_space(4.0);
    }

    fn slot_label(&self, s: &Slot) -> String {
        if s.center {
            if let Some(n) = s.names.first().filter(|n| n.as_str() != "Center" && crate::dcs::is_view_name(n)) {
                let side = if n.starts_with("Left") { self.t("view_left") } else { self.t("view_right") };
                let k = n.trim_start_matches("Left").trim_start_matches("Right");
                return format!("{} — {}{}", self.t("role_main"), side, if k.is_empty() { String::new() } else { format!(" {k}") });
            }
        }
        // a frame of its own is named after its display (F14_VDI), a shared one after its role
        if !s.center && s.names.len() == 1 {
            return s.names[0].clone();
        }
        match s.role() {
            Role::Main => self.t("role_main").into(),
            Role::Left => self.t("role_left").into(),
            Role::Right => self.t("role_right").into(),
            Role::Center => self.t("role_center").into(),
            Role::Other => s.names.first().cloned().unwrap_or_default(),
        }
    }

    /// "Why is my display black?" checklist.
    pub fn diagnostic(&self) -> Vec<(Diag, String)> {
        let mut d: Vec<(Diag, String)> = vec![];
        let saved_ok = self.saved().is_dir();
        d.push(if saved_ok { (Diag::Ok, self.t("dg_saved_ok").into()) } else { (Diag::Fail, self.t("dg_saved_bad").into()) });
        if self.env.modules.is_empty() {
            d.push((Diag::Warn, self.t("dg_install_bad").into()));
        }
        let o = &self.env.options;
        let (w, h) = model::resolution(&self.layout, &self.env.monitors);
        let (ox, oy) = model::origin(&self.layout, &self.env.monitors);
        let file = format!("{}.lua", self.layout.filename);
        if !o.found {
            d.push((Diag::Fail, self.t("dg_options_missing").into()));
        } else {
            if o.monitor_setup.eq_ignore_ascii_case(&self.layout.filename) {
                d.push((Diag::Ok, self.tf("dg_setup_ok", &[&self.layout.name])));
            } else {
                d.push((Diag::Fail, self.tf("dg_setup_bad", &[&o.monitor_setup, &self.layout.name])));
            }
            if o.full_screen == "false" {
                d.push((Diag::Ok, self.t("dg_fs_ok").into()));
            } else {
                d.push((Diag::Fail, self.t("dg_fs_bad").into()));
            }
            if o.width == w && o.height == h {
                d.push((Diag::Ok, self.tf("dg_res_ok", &[&format!("{w} × {h}")])));
            } else {
                d.push((Diag::Fail, self.tf("dg_res_bad", &[&format!("{} × {}", o.width, o.height), &format!("{w} × {h}")])));
            }
        }
        let in_saved = self.env.setups.iter().any(|s| s.in_saved && s.file.eq_ignore_ascii_case(&file));
        if !in_saved {
            d.push((Diag::Fail, self.tf("dg_file_missing", &[&file])));
        } else if self.setup_matches() {
            d.push((Diag::Ok, self.tf("dg_file_ok", &[&file])));
        } else {
            d.push((Diag::Warn, self.tf("dg_file_diff", &[&file])));
        }
        match dcs::read_placement(&self.saved()) {
            Some((x, y, pw, ph)) if (x, y, pw, ph) == (ox, oy, w, h) => d.push((Diag::Ok, self.tf("dg_place_ok", &[&format!("{x}, {y}"), &format!("{pw} × {ph}")]))),
            Some((x, y, pw, ph)) => d.push((Diag::Warn, self.tf("dg_place_bad", &[&format!("{x}, {y} · {pw} × {ph}"), &format!("{ox}, {oy} · {w} × {h}")]))),
            None => d.push((Diag::Info, self.t("dg_place_none").into())),
        }
        let warns = self.warnings();
        let over: Vec<String> = warns.iter().filter_map(|w| w.slot()).filter_map(|id| self.slot(id)).map(|s| self.slot_label(s)).collect();
        if over.is_empty() {
            d.push((Diag::Ok, self.t("dg_on_monitors").into()));
        } else {
            d.push((Diag::Warn, self.tf("dg_off_monitors", &[&over.join(", ")])));
        }
        if warns.contains(&Warn::PrimaryNotTopLeft) {
            d.push((Diag::Info, self.tf("w_above", &[&format!("{ox}, {oy}")])));
        }
        if self.env.dcs_mons.is_empty() {
            d.push((Diag::Info, self.t("dg_dpi_unknown").into()));
        } else if warns.contains(&Warn::Dpi) {
            d.push((Diag::Fail, self.t("w_dpi").into()));
        } else {
            d.push((Diag::Ok, self.t("dg_dpi_ok").into()));
        }
        if let Some(a) = &self.cfg.applied {
            if a.monitors != self.env.monitors {
                d.push((Diag::Warn, self.t("drift_mon").into()));
            }
        }
        let foreign = self.non_native();
        if foreign.is_empty() {
            d.push((Diag::Ok, self.t("ic_ok").into()));
        } else {
            d.push((Diag::Warn, self.tf("w_not_native", &[&foreign.join(", ")])));
        }
        if self.env.dcs_running {
            d.push((Diag::Info, self.t("dg_dcs_running").into()));
        }
        d
    }

    pub fn warnings(&self) -> Vec<Warn> {
        model::warnings(&self.layout, &self.env.monitors, &self.place_mons(), &self.env.dcs_mons)
    }

    fn warn_text(&self, w: &Warn) -> String {
        let name = |id: u32| self.slot(id).map(|s| self.slot_label(s)).unwrap_or_default();
        match w {
            Warn::NoMonitors => self.t("w_no_monitors").into(),
            Warn::NoCenter => self.t("w_no_center").into(),
            Warn::Overflow(i) => self.tf("w_overflow", &[&name(*i)]),
            Warn::PrimaryNotTopLeft => {
                let (x, y) = model::origin(&self.layout, &self.env.monitors);
                self.tf("w_above", &[&format!("{x}, {y}")])
            }
            Warn::TooBig => self.t("w_too_big").into(),
            Warn::Dpi => self.t("w_dpi").into(),
        }
    }

    // ------------------------------------------------------------ actions

    /// Frames the Wi-Fi tablets can show (placed exported displays).
    fn wifi_regions(&self) -> Vec<crate::stream::Region> {
        let mut out: Vec<crate::stream::Region> = vec![];
        for s in self.layout.slots.iter().filter(|s| s.enabled && !s.center) {
            let first = s.names.first().map(String::as_str).unwrap_or("");
            let mut id = crate::stream::region_id(first, s.id);
            if out.iter().any(|r| r.id == id) {
                id = format!("{id}_{}", s.id);
            }
            let (x, y, w, h) = s.image();
            out.push(crate::stream::Region { id, label: s.names.join(" / "), x: x.round() as i32, y: y.round() as i32, w: w.round() as i32, h: h.round() as i32 });
        }
        out
    }

    fn wifi_start(&mut self) {
        if self.cfg.wifi_token.len() < 8 {
            self.cfg.wifi_token = crate::stream::new_token();
            self.cfg.save();
        }
        match crate::stream::Server::start(self.cfg.wifi_port, &self.cfg.wifi_token, self.cfg.wifi_fps) {
            Ok(s) => {
                s.set_regions(self.wifi_regions());
                self.wifi = Some(s);
            }
            Err(e) => {
                let t = self.tf("wifi_failed", &[&self.cfg.wifi_port.to_string(), &e]);
                self.toast(t, true);
            }
        }
    }

    fn wifi_url(&self) -> Option<String> {
        let s = self.wifi.as_ref()?;
        let ip = crate::stream::local_ip().unwrap_or_else(|| "127.0.0.1".into());
        Some(format!("http://{ip}:{}/?k={}", s.port, s.token()))
    }

    fn wifi_window(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        ui.add(egui::Label::new(RichText::new(self.t("wifi_intro")).color(TEXT)).wrap());
        ui.add_space(6.0);
        let mut on = self.wifi.is_some();
        if ui.checkbox(&mut on, RichText::new(self.t("wifi_on")).strong()).changed() {
            if on {
                self.wifi_start();
            } else {
                self.wifi = None;
            }
        }
        ui.horizontal(|ui| {
            ui.label(self.t("wifi_fps"));
            let mut fps = self.cfg.wifi_fps;
            egui::ComboBox::from_id_salt("wifi_fps").selected_text(fps.to_string()).show_ui(ui, |ui| {
                for f in [15, 30, 60] {
                    ui.selectable_value(&mut fps, f, f.to_string());
                }
            });
            if fps != self.cfg.wifi_fps {
                self.cfg.wifi_fps = fps;
                self.cfg.save();
                if let Some(s) = &self.wifi {
                    s.set_fps(fps);
                }
            }
            ui.label(self.t("wifi_port"));
            let mut port = self.cfg.wifi_port as i32;
            if ui.add_enabled(self.wifi.is_none(), egui::DragValue::new(&mut port).range(1024..=65535)).changed() {
                self.cfg.wifi_port = port as u16;
                self.cfg.save();
            }
        });
        if let Some(url) = self.wifi_url() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(q) = crate::stream::qr(&url) {
                    let cell = 5.0;
                    let size = egui::vec2(q.len() as f32 * cell, q.len() as f32 * cell);
                    let (r, p) = ui.allocate_painter(size, egui::Sense::hover());
                    p.rect_filled(r.rect, 0.0, egui::Color32::WHITE);
                    for (y, row) in q.iter().enumerate() {
                        for (x, dark) in row.iter().enumerate() {
                            if *dark {
                                p.rect_filled(egui::Rect::from_min_size(r.rect.min + egui::vec2(x as f32 * cell, y as f32 * cell), egui::vec2(cell, cell)), 0.0, egui::Color32::BLACK);
                            }
                        }
                    }
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(self.t("wifi_scan")).color(TEXT));
                    ui.label(RichText::new(&url).monospace().size(12.0).color(ACCENT));
                    if ui.small_button(self.t("wifi_copy")).clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    let n = self.wifi.as_ref().map(|s| s.viewers()).unwrap_or(0);
                    ui.label(RichText::new(self.tf("wifi_viewers", &[&n.to_string()])).color(MUTED));
                    if ui.small_button(self.t("wifi_new_key")).on_hover_text(self.t("wifi_new_key_tip")).clicked() {
                        self.cfg.wifi_token = crate::stream::new_token();
                        self.cfg.save();
                        self.wifi = None;
                        self.wifi_start();
                    }
                });
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(self.t("wifi_note")).size(12.0).color(MUTED)).wrap());
        }
        ui.add_space(8.0);
        if ui.button(self.t("close")).clicked() {
            close = true;
        }
        close
    }

    /// Compares the monitors with those of the last Apply: missing ones get a banner; once all
    /// are back, frames follow a monitor that came back elsewhere, and DCS is updated.
    fn check_monitors(&mut self, startup: bool) {
        let Some(applied) = self.cfg.applied.clone() else { return };
        if applied.monitors.is_empty() || self.env.monitors.is_empty() {
            return;
        }
        let d = model::compare_monitors(&applied.monitors, &self.env.monitors);
        let was_missing = std::mem::take(&mut self.mon_missing);
        if !d.missing.is_empty() {
            self.mon_missing = d.missing;
            return;
        }
        if d.changed.is_empty() {
            if !was_missing.is_empty() && !startup {
                let names = was_missing.iter().map(|m| m.name.trim_start_matches(r"\\.\")).collect::<Vec<_>>().join(", ");
                let t = self.tf("mon_back_ok", &[&names]);
                self.toast(t, false);
            }
            return;
        }
        // same monitors, other places or names: the frames follow them
        let untouched = self.layout == applied.layout && !self.dirty();
        let mut n = 0;
        self.change(|l, _| n = model::follow_monitors(l, &d.changed));
        for (a, b) in &d.changed {
            let (ka, kb) = (model::monitor_key(a), model::monitor_key(b));
            for v in self.cfg.visible.iter_mut().filter(|v| v.key == ka) {
                v.key = kb.clone();
            }
        }
        // monitor roles and the chosen centre screen follow a renumbered monitor (all at once, so
        // two monitors that swapped numbers keep their roles)
        let renamed = |n: &str| d.changed.iter().find(|(a, _)| a.name.eq_ignore_ascii_case(n)).map(|(_, b)| b.name.clone());
        let attrs: Vec<model::MonAttrEntry> = self.cfg.mon_attrs.iter().map(|e| model::MonAttrEntry { name: renamed(&e.name).unwrap_or_else(|| e.name.clone()), attr: e.attr }).collect();
        self.cfg.mon_attrs = attrs;
        if let Some(c) = self.layout.views.center.clone().and_then(|c| renamed(&c)) {
            self.layout.views.center = Some(c);
        }
        // the monitors as they are now become the reference
        if let Some(a) = self.cfg.applied.as_mut() {
            a.monitors = self.env.monitors.clone();
        }
        self.cfg.save();
        if !self.cfg.auto_fix_monitors || !untouched {
            let t = self.tf("mon_moved_check", &[&n.to_string()]);
            self.toast(t, true);
            return;
        }
        if self.env.dcs_running {
            self.mon_apply_pending = true;
            let t = self.t("mon_moved_dcs").to_string();
            self.toast(t, true);
        } else {
            self.apply_quietly();
        }
    }

    /// Apply without the confirmation and result windows (automatic monitor fix).
    fn apply_quietly(&mut self) {
        self.save_or_apply(true);
        if matches!(self.modal, Some(Modal::Applied { .. })) {
            self.modal = None;
            let t = self.t("mon_fixed").to_string();
            self.toast(t, false);
        }
    }

    /// Banner while a monitor of the last Apply is unplugged.
    fn monitor_banner(&mut self, ui: &mut egui::Ui) {
        if self.mon_missing.is_empty() {
            return;
        }
        let applied = self.cfg.applied.clone().map(|a| a.layout).unwrap_or_default();
        let mut lines = vec![];
        for m in &self.mon_missing {
            let ids = model::slots_on(&applied, m);
            let names: Vec<String> = applied.slots.iter().filter(|s| ids.contains(&s.id)).map(|s| if s.center { self.t("attr_main").to_string() } else { s.names.join(", ") }).collect();
            let short = m.name.trim_start_matches(r"\\.\");
            lines.push(if names.is_empty() { self.tf("mon_missing_one", &[short, &m.w.to_string(), &m.h.to_string()]) } else { self.tf("mon_missing_with", &[short, &m.w.to_string(), &m.h.to_string(), &names.join(" · ")]) });
        }
        let tail = if self.env.dcs_running { self.t("mon_missing_dcs") } else { self.t("mon_missing_tail") };
        egui::Panel::top("mon_missing").frame(egui::Frame::new().fill(alpha(AMBER, 30)).inner_margin(egui::Margin::symmetric(14, 6)).stroke(Stroke::new(1.0, alpha(AMBER, 140)))).show(ui, |ui| {
            for l in &lines {
                ui.add(egui::Label::new(RichText::new(l).color(TEXT).strong()).wrap());
            }
            ui.label(RichText::new(tail).size(12.0).color(MUTED));
            if ui.button(self.t("mon_use_current")).on_hover_text(self.t("mon_use_current_tip")).clicked() {
                if let Some(a) = self.cfg.applied.as_mut() {
                    a.monitors = self.env.monitors.clone();
                }
                self.cfg.save();
                self.mon_missing.clear();
            }
        });
    }

    fn save_or_apply(&mut self, apply: bool) {
        let rects = model::dcs_rects(&self.layout, &self.env.monitors);
        let (origin, size) = (model::origin(&self.layout, &self.env.monitors), model::resolution(&self.layout, &self.env.monitors));
        let r = dcs::save_or_apply(&self.saved(), &self.install(), &self.layout.filename, &self.layout.name, &rects, origin, size, apply, self.env.dcs_running, &platform::local_stamp());
        self.refresh_files();
        match r {
            Ok(r) => {
                self.clean = if apply { self.layout.clone() } else { self.clean.clone() };
                if apply {
                    self.cfg.applied = Some(AppliedSnap { layout: self.layout.clone(), monitors: self.env.monitors.clone() });
                    self.cfg.save();
                    self.drift_hidden = false;
                    self.modal = Some(Modal::Applied { path: r.setup_path.display().to_string(), w: r.width, h: r.height, appset: r.app_settings_patched });
                } else {
                    let t = self.tf("saved_to", &[&r.setup_path.display().to_string()]);
                    self.toast(t, false);
                }
            }
            Err(e) => {
                let t = self.err_text(&e);
                self.modal = Some(Modal::Error(t));
            }
        }
    }

    pub fn export_config(&mut self) {
        let name = format!("{}.{}", self.layout.filename, model::CONFIG_EXT);
        let Some(p) = self.dialogs.save_file(&name) else { return };
        let s = model::export_config(&self.layout, &self.env.monitors, &platform::local_stamp());
        match dcs::write_atomic(&p, s.as_bytes()) {
            Ok(()) => {
                let t = self.tf("exported", &[&p.display().to_string()]);
                self.toast(t, false)
            }
            Err(e) => self.toast(e, true),
        }
    }

    pub fn import_config(&mut self) {
        let Some(p) = self.dialogs.open_file() else { return };
        let parsed = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| model::parse_config(&s));
        match parsed {
            Ok(c) => {
                if model::same_monitors(&c.monitors, &self.env.monitors) {
                    self.load_config(c.layout);
                } else {
                    self.modal = Some(Modal::ImportMismatch(Box::new(c)));
                }
            }
            Err(e) => {
                let t = self.err_text(&e);
                self.toast(t, true)
            }
        }
    }

    fn load_config(&mut self, mut l: Layout) {
        // aircraft not installed here are kept in the map (harmless), ids re-numbered to be safe
        for (i, s) in l.slots.iter_mut().enumerate() {
            s.id = i as u32 + 1;
            s.margin = [0.0; 4];
        }
        self.change(|cur, _| *cur = l);
        self.sel = None;
        self.toast(self.t("imported"), false);
    }

    fn import_setup(&mut self, idx: usize) {
        let Some(sf) = self.env.setups.get(idx).cloned() else { return };
        let Some(slots) = model::import_setup(&sf, &self.env.monitors) else { return };
        let name = if sf.name.is_empty() { sf.file.clone() } else { sf.name.clone() };
        let stem = sf.file.trim_end_matches(".lua").to_string();
        let in_saved = sf.in_saved;
        self.change(|l, _| {
            l.slots = slots;
            l.name = name;
            if in_saved {
                l.filename = stem;
            }
        });
        self.sel = None;
        self.toast(self.t("imported"), false);
    }

    fn restore(&mut self, group: Option<u64>) {
        if self.env.dcs_running {
            self.modal = Some(Modal::Error(self.t("err_dcs_running").into()));
            return;
        }
        let stamp = platform::local_stamp();
        let r = match group {
            Some(g) => dcs::restore_group(&self.saved(), g, &stamp),
            None => dcs::restore_originals(&self.saved(), &stamp),
        };
        self.refresh_files();
        self.clean = self.applied_layout_guess();
        match r {
            Ok(_) => {
                self.cfg.applied = None;
                self.cfg.save();
                self.toast(self.t("restored"), false)
            }
            Err(e) => {
                let t = self.err_text(&e);
                self.modal = Some(Modal::Error(t))
            }
        }
    }

    fn open_manual(&mut self) {
        let (bytes, name): (&[u8], &str) = match self.lang() {
            Lang::Fr => (include_bytes!("../assets/manual_fr.pdf"), "DCS-Display-Mapper-Manuel-FR.pdf"),
            Lang::En => (include_bytes!("../assets/manual_en.pdf"), "DCS-Display-Mapper-Manual-EN.pdf"),
        };
        if bytes.is_empty() {
            self.toast(self.t("manual_missing"), true);
            return;
        }
        let p = platform::config_dir().join(name);
        let _ = std::fs::create_dir_all(platform::config_dir());
        match std::fs::write(&p, bytes) {
            Ok(()) => platform::open_path(&p),
            Err(e) => self.toast(e.to_string(), true),
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.modal.is_some() {
            return;
        }
        let (mut undo, mut redo, mut exp, mut imp, mut apply) = (false, false, false, false, false);
        let mut nudge = (0.0f32, 0.0f32);
        let (mut del, mut esc) = (false, false);
        ctx.input_mut(|i| {
            let cmd = egui::Modifiers::COMMAND;
            undo = i.consume_key(cmd, Key::Z);
            redo = i.consume_key(cmd, Key::Y) || i.consume_key(cmd | egui::Modifiers::SHIFT, Key::Z);
            exp = i.consume_key(cmd, Key::S);
            imp = i.consume_key(cmd, Key::O);
            apply = i.consume_key(cmd, Key::Enter);
            // use the modifiers carried by each key event (fast taps release Shift in the same frame)
            for e in &i.events {
                if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                    let step = if modifiers.shift { self.step } else { 1.0 };
                    match key {
                        Key::ArrowLeft => nudge = (nudge.0 - step, nudge.1),
                        Key::ArrowRight => nudge = (nudge.0 + step, nudge.1),
                        Key::ArrowUp => nudge = (nudge.0, nudge.1 - step),
                        Key::ArrowDown => nudge = (nudge.0, nudge.1 + step),
                        _ => {}
                    }
                }
            }
            del = i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace);
            esc = i.key_pressed(Key::Escape);
        });
        if undo {
            self.do_undo();
        }
        if redo {
            self.do_redo();
        }
        if exp {
            self.export_config();
        }
        if imp {
            self.import_config();
        }
        if apply && self.can_apply().is_ok() {
            self.modal = Some(Modal::ConfirmApply);
        }
        if let Some(id) = self.sel {
            let corner = self.key_corner.filter(|k| k.0 == id).map(|k| k.1);
            if nudge != (0.0, 0.0) {
                self.change(|l, _| {
                    if let Some(s) = l.slots.iter_mut().find(|s| s.id == id) {
                        match corner {
                            Some(c) => key_resize(s, c, nudge.0, nudge.1),
                            None => {
                                s.x += nudge.0;
                                s.y += nudge.1;
                            }
                        }
                    }
                });
            }
            if del && !self.slot(id).is_some_and(|s| s.center) {
                self.change(|l, _| {
                    if let Some(s) = l.slots.iter_mut().find(|s| s.id == id) {
                        s.enabled = false;
                    }
                });
                self.sel = None;
            }
        }
        if esc {
            if self.key_corner.is_some_and(|k| Some(k.0) == self.sel) {
                self.key_corner = None; // first Esc: back to moving
            } else {
                self.sel = None;
                self.tray_pick = None;
            }
        }
    }

    pub fn can_apply(&self) -> Result<(), String> {
        if !self.mon_missing.is_empty() {
            return Err(self.t("reason_mon_missing").into());
        }
        if self.env.dcs_running {
            return Err(self.t("reason_dcs_running").into());
        }
        if !self.saved().is_dir() {
            return Err(self.t("err_no_saved").into());
        }
        if let Some(w) = self.warnings().iter().find(|w| w.blocking()) {
            return Err(self.warn_text(w));
        }
        Ok(())
    }

    // ------------------------------------------------------------ drawing: top

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu").exact_size(46.0).frame(egui::Frame::new().fill(Color32::from_rgb(0x0F, 0x16, 0x1B)).inner_margin(egui::Margin::symmetric(12, 6)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                let id = egui::Id::new("ddm-logo");
                let tex = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                    let ic = eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo64.png")).unwrap_or_default();
                    let img = egui::ColorImage::from_rgba_unmultiplied([ic.width as usize, ic.height as usize], &ic.rgba);
                    let t = ui.ctx().load_texture("ddm-logo", img, egui::TextureOptions::LINEAR);
                    ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                    t
                });
                if tex.size() != [0, 0] {
                    ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                ui.label(RichText::new("DCS Display Mapper").strong().size(15.0));
                ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).monospace().size(11.0).color(DIM));
                ui.add_space(10.0);
                let l = self.lang();
                for (m, k) in [(Mode::Displays, "tab_displays"), (Mode::Bindings, "tab_bindings"), (Mode::Advanced, "tab_advanced")] {
                    let on = self.mode == m;
                    let label = if m == Mode::Advanced { self.t(k) } else { crate::bindings::text::bt(l, k) };
                    let b = egui::Button::new(RichText::new(label).strong().color(if on { ACCENT_TEXT } else { MUTED })).fill(if on { ACCENT } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(6));
                    if ui.add(b).clicked() && !on {
                        self.mode = m;
                        if m == Mode::Bindings {
                            self.bind.reload(&self.saved());
                        }
                    }
                }
                ui.add_space(10.0);
                let disp = self.mode == Mode::Displays;
                egui::MenuBar::new().ui(ui, |ui| {
                    if disp {
                    ui.menu_button(self.t("m_file"), |ui| {
                        if ui.button(self.t("auto_layout")).clicked() {
                            self.auto();
                        }
                        if ui.button(self.t("m_import_cfg")).clicked() {
                            self.import_config();
                        }
                        if ui.button(self.t("m_export_cfg")).clicked() {
                            self.export_config();
                        }
                        ui.separator();
                        if ui.add_enabled(self.saved().is_dir(), egui::Button::new(self.t("save_only"))).clicked() {
                            self.save_or_apply(false);
                        }
                        if ui.add_enabled(self.can_apply().is_ok(), egui::Button::new(self.t("m_apply"))).clicked() {
                            self.modal = Some(Modal::ConfirmApply);
                        }
                        ui.separator();
                        if ui.button(self.t("m_folders")).clicked() {
                            self.modal = Some(Modal::Folders { install: self.cfg.install.clone(), saved: self.cfg.saved.clone() });
                        }
                        if self.cfg.original_backup.is_some() && ui.button(self.t("m_original")).clicked() {
                            self.modal = Some(Modal::OriginalBackup);
                        }
                        if ui.button(self.t("m_history")).clicked() {
                            self.modal = Some(Modal::History);
                        }
                        ui.separator();
                        if ui.button(self.t("m_quit")).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.menu_button(self.t("m_edit"), |ui| {
                        if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(self.t("m_undo"))).clicked() {
                            self.do_undo();
                        }
                        if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(self.t("m_redo"))).clicked() {
                            self.do_redo();
                        }
                        ui.separator();
                        if ui.button(self.t("place_all")).clicked() {
                            self.place_all();
                        }
                        let shared = self.layout.slots.iter().any(|s| !s.center && s.names.len() > 1);
                        if ui.add_enabled(shared, egui::Button::new(self.t("m_split_all"))).on_hover_text(self.t("split_all_tip")).clicked() {
                            self.split_all();
                        }
                        let wrong = self.layout.slots.iter().any(|s| s.enabled && model::wrong_shape(s).is_some());
                        if ui.add_enabled(wrong, egui::Button::new(self.t("m_real_all"))).on_hover_text(self.t("real_all_tip")).clicked() {
                            self.real_shapes_all();
                        }
                    });
                    ui.menu_button(self.t("m_view"), |ui| {
                        if ui.button(self.t("zoom_fit")).clicked() {
                            self.zoom = 1.0;
                            self.pan = egui::Vec2::ZERO;
                        }
                        if ui.button(self.t("m_wifi")).on_hover_text(self.t("m_wifi_tip")).clicked() {
                            self.modal = Some(Modal::Wifi);
                        }
                        let mut af = self.cfg.auto_fix_monitors;
                        if ui.checkbox(&mut af, self.t("auto_fix_monitors")).on_hover_text(self.t("auto_fix_monitors_tip")).changed() {
                            self.cfg.auto_fix_monitors = af;
                            self.cfg.save();
                        }
                        if ui.button(self.t("m_redetect")).clicked() {
                            self.detect(false);
                            self.toast(self.t("redetected"), false);
                            self.vis_prompted = false;
                        }
                        if ui.button(self.t("m_visible")).clicked() {
                            self.start_visible(false);
                        }
                    });
                    }
                    ui.menu_button(self.t("m_help"), |ui| {
                        if ui.button(self.t("m_manual")).clicked() {
                            self.open_manual();
                        }
                        if ui.button(self.t("m_shortcuts")).clicked() {
                            self.modal = Some(Modal::Shortcuts);
                        }
                        if ui.button(self.t("m_diag")).clicked() {
                            self.refresh_files();
                            self.modal = Some(Modal::Diagnostic);
                        }
                        if ui.button(self.t("m_welcome")).clicked() {
                            self.modal = Some(Modal::Welcome);
                        }
                        ui.separator();
                        if ui.button(self.t("link_kofi")).on_hover_text(KOFI_URL).clicked() {
                            platform::open_path(std::path::Path::new(KOFI_URL));
                        }
                        if ui.button(self.t("link_discord")).on_hover_text(DISCORD_URL).clicked() {
                            platform::open_path(std::path::Path::new(DISCORD_URL));
                        }
                        ui.separator();
                        if ui.button(self.t("m_check_updates")).on_hover_text(self.t(if self.cfg.auto_update { "m_check_updates_tip_on" } else { "m_check_updates_tip_off" })).clicked() {
                            self.check_updates_clicked();
                        }
                        let mut au = self.cfg.auto_update;
                        if ui.checkbox(&mut au, self.t("auto_update")).on_hover_text(self.t("auto_update_tip")).changed() {
                            self.set_auto_update(au);
                        }
                        ui.separator();
                        if ui.button(self.t("m_about")).clicked() {
                            self.modal = Some(Modal::About);
                        }
                    });
                    ui.add_space(6.0);
                    if disp && ui.button(self.t("m_export_short")).on_hover_text(self.t("m_export_cfg")).clicked() {
                        self.export_config();
                    }
                    if disp && ui.button(self.t("m_import_short")).on_hover_text(self.t("m_import_cfg")).clicked() {
                        self.import_config();
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let fr = self.lang() == Lang::Fr;
                        if ui.selectable_label(!fr, "EN").clicked() {
                            self.cfg.lang = Some("en".into());
                            self.cfg.save();
                        }
                        if ui.selectable_label(fr, "FR").clicked() {
                            self.cfg.lang = Some("fr".into());
                            self.cfg.save();
                        }
                        ui.add_space(10.0);
                        let (txt, col) = if self.env.dcs_running { (self.t("dcs_running"), AMBER) } else { (self.t("dcs_closed"), DIM) };
                        egui::Frame::new().stroke(Stroke::new(1.0, if self.env.dcs_running { alpha(AMBER, 160) } else { LINE2 })).fill(if self.env.dcs_running { alpha(AMBER, 20) } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(11)).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 3.5, col);
                                ui.label(RichText::new(txt.to_uppercase()).size(11.0).strong().color(col));
                            });
                        });
                    });
                });
                });
        });
    }

    fn step_bar(&mut self, ui: &mut egui::Ui) {
        let detected = !self.env.monitors.is_empty() && !self.env.modules.is_empty();
        let ok2 = !self.warnings().iter().any(|w| w.blocking());
        let applied = self.is_applied();
        egui::Panel::top("steps").exact_size(34.0).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(14, 4)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let steps = [(self.t("step1"), detected), (self.t("step2"), ok2), (self.t("step3"), applied)];
                let current = if !detected { 0 } else if !applied { if ok2 { 2 } else { 1 } } else { 3 };
                for (i, (txt, done)) in steps.iter().enumerate() {
                    if i > 0 {
                        let (r, _) = ui.allocate_exact_size(vec2(34.0, 12.0), Sense::hover());
                        ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, if *done { alpha(ACCENT, 140) } else { LINE2 }));
                    }
                    let col = if *done { ACCENT } else if i == current { TEXT } else { DIM };
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    if *done {
                        ui.painter().circle_filled(r.center(), 9.0, alpha(ACCENT, 50));
                        ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(1.0, ACCENT));
                        let c = r.center();
                        ui.painter().add(Shape::line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5), c + vec2(4.5, -3.5)], Stroke::new(1.8, ACCENT)));
                    } else {
                        ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(1.0, col));
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{}", i + 1), FontId::proportional(12.0), col);
                    }
                    ui.label(RichText::new(*txt).strong().color(col));
                }
                ui.add_space(16.0);
                let hint = if !detected { self.t("hint_step1") } else if !ok2 { self.t("hint_step2_warn") } else if !applied { self.t("hint_step3") } else { self.t("hint_done") };
                ui.label(RichText::new(hint).color(MUTED).size(12.0));
            });
        });
    }

    // ------------------------------------------------------------ left panel

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("left").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section(ui, self.t("detected_monitors"));
                    let mons = self.env.monitors.clone();
                    if mons.is_empty() {
                        ui.label(RichText::new(self.t("w_no_monitors")).color(AMBER));
                    }
                    for m in &mons {
                        let use_ = self.monitor_use(m);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(m.name.trim_start_matches("\\\\.\\")).monospace().size(11.5)).on_hover_text(self.tf("mon_now", &[&use_.0]));
                            ui.label(RichText::new(format!("{}×{}", m.w, m.h)).monospace().size(11.5).color(MUTED));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                self.attr_combo(ui, m, Some(use_.clone()));
                            });
                        });
                    }
                    self.views_ui(ui);
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(self.t("m_redetect")).clicked() {
                            self.detect(false);
                            self.toast(self.t("redetected"), false);
                            self.vis_prompted = false;
                        }
                        if mons.len() >= 2 && ui.small_button(self.t("swap_btn")).on_hover_text(self.t("swap_tip")).clicked() {
                            // default: the two secondary monitors that carry pictures (typically the MFD screens)
                            let used = |m: &&Monitor| self.layout.slots.iter().any(|s| s.enabled && !s.center && model::monitor_under(s, &mons).is_some_and(|x| x.name == m.name));
                            let mut sec: Vec<&Monitor> = mons.iter().filter(|m| !m.primary).filter(used).collect();
                            let rest: Vec<&Monitor> = mons.iter().filter(|m| !m.primary && !sec.iter().any(|x| x.name == m.name)).collect();
                            sec.extend(rest);
                            let a = sec.first().map(|m| m.name.clone()).unwrap_or_default();
                            let b = sec.get(1).map(|m| m.name.clone()).unwrap_or_default();
                            self.modal = Some(Modal::Swap { a, b });
                        }
                        if ui.small_button(self.t("m_visible")).clicked() {
                            self.start_visible(false);
                        }
                    });
                });
                ui.add_space(8.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section(ui, self.t("aircraft_used"));
                    if self.env.modules.is_empty() {
                        ui.label(RichText::new(self.t("no_modules")).color(AMBER).size(12.0));
                        if ui.button(self.t("m_folders")).clicked() {
                            self.modal = Some(Modal::Folders { install: self.cfg.install.clone(), saved: self.cfg.saved.clone() });
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button(self.t("all")).clicked() {
                            let ids: Vec<String> = self.env.modules.iter().map(|m| m.id.clone()).collect();
                            self.change(|l, _| ids.into_iter().for_each(|i| {
                                l.aircraft.insert(i, true);
                            }));
                            self.ensure_frames(None);
                        }
                        if ui.small_button(self.t("none")).clicked() {
                            let ids: Vec<String> = self.env.modules.iter().map(|m| m.id.clone()).collect();
                            self.change(|l, _| ids.into_iter().for_each(|i| {
                                l.aircraft.insert(i, false);
                            }));
                        }
                    });
                    egui::Frame::new().fill(INPUT).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().id_salt("ac").max_height(150.0).show(ui, |ui| {
                            let mods = self.env.modules.clone();
                            for m in &mods {
                                let mut on = self.layout.aircraft.get(&m.id).copied().unwrap_or(true);
                                ui.horizontal(|ui| {
                                    let tip = m.viewports.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ");
                                    if ui.checkbox(&mut on, "").on_hover_text(self.t("ac_use_tip")).changed() {
                                        let id = m.id.clone();
                                        self.change(|l, _| {
                                            l.aircraft.insert(id.clone(), on);
                                        });
                                        if on {
                                            self.ensure_frames(Some(&id));
                                        }
                                    }
                                    let focused = self.focus_ac.as_ref() == Some(&m.id);
                                    let lbl = ui.selectable_label(focused, RichText::new(&m.name).color(if on { TEXT } else { DIM })).on_hover_text(format!("{}\n{}", self.t("ac_focus_tip"), tip));
                                    if lbl.clicked() {
                                        self.focus_ac = if focused { None } else { Some(m.id.clone()) };
                                        if !focused {
                                            self.ensure_frames(Some(&m.id));
                                        }
                                        if self.sel.and_then(|id| self.slot(id)).is_some_and(|s| !self.shown(s)) {
                                            self.sel = None;
                                        }
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(self.tf("n_displays", &[&m.viewports.len().to_string()])).size(10.5).color(DIM));
                                    });
                                });
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let mut po = self.cfg.place_others;
                    if ui.checkbox(&mut po, self.t("place_others")).changed() {
                        self.cfg.place_others = po;
                        self.cfg.save();
                    }
                    let mut sf = self.cfg.split_frames;
                    if ui.checkbox(&mut sf, self.t("split_frames")).on_hover_text(self.t("split_frames_tip")).changed() {
                        self.cfg.split_frames = sf;
                        self.cfg.save();
                    }
                    if ui.add_sized([ui.available_width(), 32.0], theme::primary_button(&self.t("auto_layout"))).clicked() {
                        self.auto();
                    }
                    ui.label(RichText::new(self.t("auto_hint")).size(11.5).color(MUTED));
                });
                ui.add_space(8.0);
                self.tray(ui);
                ui.add_space(8.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section(ui, self.t("import_dcs_file"));
                    let setups: Vec<(usize, String, Option<&'static str>)> = self.env.setups.iter().enumerate().map(|(i, s)| (i, if s.name.is_empty() { s.file.clone() } else { format!("{}  ·  {}", s.name, s.file) }, s.not_importable)).collect();
                    egui::ComboBox::from_id_salt("import").width(ui.available_width() - 8.0).selected_text(self.t("choose")).show_ui(ui, |ui| {
                        for (i, label, why) in setups {
                            let resp = ui.add_enabled(why.is_none(), egui::Button::selectable(false, label));
                            let resp = match why {
                                Some(w) => resp.on_disabled_hover_text(self.t(&format!("why_{w}"))),
                                None => resp,
                            };
                            if resp.clicked() {
                                self.modal = Some(Modal::ConfirmImportSetup(i));
                            }
                        }
                    });
                });
            });
        });
    }

    fn monitor_use(&self, m: &Monitor) -> (String, Color32) {
        let mut roles: Vec<Role> = self.layout.slots.iter().filter(|s| s.enabled && model::monitor_under(s, &self.env.monitors) == Some(m)).map(|s| s.role()).collect();
        roles.dedup();
        if roles.is_empty() {
            return (self.t("unused").into(), DIM);
        }
        let r = roles[0];
        let label = match r {
            Role::Main => self.t("role_main"),
            Role::Left => self.t("role_left"),
            Role::Right => self.t("role_right"),
            Role::Center => self.t("role_center"),
            Role::Other => self.t("role_other"),
        };
        (if roles.len() > 1 { format!("{label} +{}", roles.len() - 1) } else { label.into() }, role_color(r))
    }

    fn place_all(&mut self) {
        let mons = self.place_mons();
        let mods = self.env.modules.clone();
        // keep the current placed slots, tile the unplaced ones on unused monitors
        let mut tmp = self.layout.clone();
        model::auto_layout_with(&mut tmp, &mons, &mods, true, &self.cfg.mon_attrs);
        let placed_names: Vec<String> = tmp.slots.iter().filter(|s| s.enabled && !s.center).flat_map(|s| s.names.clone()).collect();
        let free: Vec<Monitor> = mons.iter().filter(|m| !self.layout.slots.iter().any(|s| s.enabled && model::monitor_under(s, &mons) == Some(*m))).cloned().collect();
        let before = self.layout.clone();
        let unplaced: Vec<u32> = self.layout.slots.iter().filter(|s| !s.enabled).map(|s| s.id).collect();
        if unplaced.is_empty() {
            return;
        }
        let targets: Vec<Monitor> = if free.is_empty() { mons.iter().filter(|m| !m.primary).cloned().collect() } else { free };
        if targets.is_empty() {
            self.toast(self.t("no_free_monitor"), true);
            return;
        }
        let n = unplaced.len();
        let mut k = 0;
        for (ti, m) in targets.iter().enumerate() {
            let cnt = if ti == targets.len() - 1 { n - k } else { n / targets.len() };
            let cols = ((cnt as f32 * m.w as f32 / m.h as f32).sqrt().round() as usize).max(1);
            let rows = cnt.div_ceil(cols).max(1);
            for i in 0..cnt {
                let id = unplaced[k + i];
                let cell = model::MRect { x: m.x as f32 + (i % cols) as f32 * m.w as f32 / cols as f32, y: m.y as f32 + (i / cols) as f32 * m.h as f32 / rows as f32, w: m.w as f32 / cols as f32, h: m.h as f32 / rows as f32 };
                if let Some(s) = self.slot_mut(id) {
                    s.enabled = true;
                    model::apply_real_aspect(s);
                    model::fit_in(s, cell);
                }
            }
            k += cnt;
        }
        let _ = placed_names;
        self.commit(before);
    }

    fn tray(&mut self, ui: &mut egui::Ui) {
        let unplaced: Vec<(u32, String)> = self.layout.slots.iter().filter(|s| !s.enabled && self.shown(s)).map(|s| (s.id, self.shown_names(s).join(", "))).collect();
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::section(ui, self.t("unplaced"));
                if !unplaced.is_empty() {
                    ui.label(RichText::new(format!("{}", unplaced.len())).strong().color(AMBER));
                }
            });
            if unplaced.is_empty() {
                ui.label(RichText::new(self.t("nothing_unplaced")).size(12.0).color(DIM));
                return;
            }
            ui.label(RichText::new(self.t("unplaced_hint")).size(11.5).color(MUTED));
            let labels: Vec<String> = unplaced.iter().map(|u| u.1.clone()).collect();
            for row in chip_rows(ui, &labels, FontId::monospace(11.0), 18.0, ui.available_width()) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in row {
                        let (id, label) = &unplaced[i];
                        let picked = self.tray_pick == Some(*id);
                        // one widget handling both click (pick) and drag (drag-and-drop payload)
                        let g = ui.fonts_mut(|f| f.layout_no_wrap(label.clone(), FontId::monospace(11.0), TEXT));
                        let (r, resp) = ui.allocate_exact_size(g.size() + vec2(16.0, 6.0), Sense::click_and_drag());
                        let dragging = resp.dragged();
                        let p = ui.painter();
                        p.rect_filled(r, CornerRadius::same(11), if picked { alpha(AMBER, 50) } else { alpha(SLATE, 22) });
                        p.rect_stroke(r, CornerRadius::same(11), Stroke::new(1.0, if picked || resp.hovered() { AMBER } else { alpha(SLATE, 120) }), StrokeKind::Inside);
                        p.galley(r.min + vec2(8.0, 3.0), g.clone(), TEXT);
                        if resp.drag_started() {
                            egui::DragAndDrop::set_payload(ui.ctx(), *id);
                        }
                        if dragging {
                            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                            if let Some(pt) = ui.ctx().pointer_interact_pos() {
                                let fp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("chipdrag")));
                                let fr = Rect::from_min_size(pt + vec2(8.0, 8.0), r.size());
                                fp.rect_filled(fr, CornerRadius::same(11), alpha(AMBER, 90));
                                fp.galley(fr.min + vec2(8.0, 3.0), g, TEXT);
                            }
                        } else if resp.on_hover_cursor(CursorIcon::Grab).clicked() {
                            self.tray_pick = if picked { None } else { Some(*id) };
                        }
                    }
                });
            }
            if self.tray_pick.is_some() {
                ui.label(RichText::new(self.t("tray_pick_hint")).size(11.5).color(AMBER));
            }
            if ui.button(self.t("place_all")).clicked() {
                self.place_all();
            }
        });
    }

    // ------------------------------------------------------------ right panel

    fn inspector(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("inspector").exact_size(332.0).resizable(false).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.sel.and_then(|id| self.slot(id).cloned()) {
                        None => self.inspector_list(ui),
                        Some(s) => self.inspector_slot(ui, s),
                    }
                });
            });
        });
    }

    fn inspector_list(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, self.t("exported_displays"));
        ui.label(RichText::new(self.t("inspector_hint")).size(12.0).color(MUTED));
        let slots: Vec<Slot> = self.layout.slots.iter().filter(|s| s.enabled).cloned().collect();
        for s in &slots {
            let col = role_color(s.role());
            let text = format!("{}  ·  {}×{}", self.slot_label(s), s.w as i64, s.h as i64);
            if ui.add(egui::Button::new(RichText::new(text).color(col)).fill(Color32::TRANSPARENT).min_size(vec2(ui.available_width(), 24.0))).on_hover_text(s.names.join(", ")).clicked() {
                self.sel = Some(s.id);
            }
        }
        ui.separator();
        ui.label(RichText::new(self.t("add_display")).size(12.0).color(MUTED));
        self.name_input(ui, None);
    }

    /// Text field + matching known names; adds to slot `target` or creates a new slot.
    fn name_input(&mut self, ui: &mut egui::Ui, target: Option<u32>) {
        let mut submit: Option<String> = None;
        ui.horizontal(|ui| {
            let hint = self.t("display_name_hint");
            let r = ui.add(egui::TextEdit::singleline(&mut self.add_name).hint_text(hint).desired_width(ui.available_width() - 74.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = Some(self.add_name.clone());
            }
            if ui.button(self.t("add")).clicked() {
                submit = Some(self.add_name.clone());
            }
        });
        let q = self.add_name.trim().to_uppercase();
        if !q.is_empty() {
            let mut known: Vec<String> = self.env.modules.iter().flat_map(|m| m.viewports.iter().map(|v| v.name.clone())).filter(|n| n.to_uppercase().contains(&q)).collect();
            known.sort();
            known.dedup();
            ui.horizontal_wrapped(|ui| {
                for n in known.iter().take(12) {
                    if ui.small_button(RichText::new(n).monospace()).clicked() {
                        submit = Some(n.clone());
                    }
                }
            });
        }
        if let Some(n) = submit {
            self.add_name_to(target, n.trim());
        }
    }

    fn add_name_to(&mut self, target: Option<u32>, name: &str) {
        if !dcs::is_viewport_name(name) || name == "Center" {
            self.toast(self.t("bad_name"), true);
            return;
        }
        let name = name.to_string();
        let mut new_sel = None;
        let next = model::next_id(&self.layout);
        self.change(|l, mons| {
            for s in l.slots.iter_mut().filter(|s| Some(s.id) != target) {
                s.names.retain(|n| *n != name);
            }
            l.slots.retain(|s| s.center || !s.names.is_empty() || Some(s.id) == target);
            match target.and_then(|id| l.slots.iter_mut().find(|s| s.id == id)) {
                Some(s) => {
                    if !s.names.contains(&name) {
                        s.names.push(name.clone());
                    }
                }
                None => {
                    let mut s = model::new_slot(next, vec![name.clone()]);
                    match mons.iter().find(|m| !m.primary) {
                        Some(m) => model::fit_in(&mut s, m.into()),
                        None => s.enabled = false,
                    }
                    new_sel = Some(next);
                    l.slots.push(s);
                }
            }
        });
        if new_sel.is_some() {
            self.sel = new_sel;
        }
        self.add_name.clear();
        let t = self.tf("added", &[&name]);
        self.toast(t, false);
    }

    fn inspector_slot(&mut self, ui: &mut egui::Ui, s: Slot) {
        let col = role_color(s.role());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(2), col);
            ui.label(RichText::new(self.slot_label(&s)).heading().strong());
        });
        if s.center {
            ui.label(RichText::new(self.t("main_view_hint")).size(12.0).color(MUTED));
        } else {
            ui.label(RichText::new(self.t("names_hint")).size(11.5).color(MUTED));
            let shared = s.names.len() > 1;
            let extra = if shared { 34.0 + ui.fonts_mut(|f| f.layout_no_wrap(self.t("detach").to_string(), FontId::proportional(11.0), Color32::WHITE).size().x) + 12.0 } else { 34.0 };
            let mut detach_req: Option<String> = None;
            for row in chip_rows(ui, &s.names, FontId::monospace(11.5), extra, ui.available_width()) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in row {
                        let n = &s.names[i];
                        let native = self.is_native(n);
                        let ccol = if native { col } else { AMBER };
                        let fr = egui::Frame::new().fill(alpha(ccol, 22)).stroke(Stroke::new(1.0, alpha(ccol, 120))).corner_radius(CornerRadius::same(11)).inner_margin(egui::Margin { left: 8, right: 2, top: 1, bottom: 1 }).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                ui.add(egui::Label::new(RichText::new(n).monospace().size(11.5)).wrap_mode(egui::TextWrapMode::Extend));
                                if shared && ui.add(egui::Button::new(RichText::new(self.t("detach")).size(11.0).color(ccol)).frame(false)).on_hover_text(self.t("detach_tip")).clicked() {
                                    detach_req = Some(n.clone());
                                }
                                if ui.add(egui::Button::new(RichText::new("×").size(12.0).color(MUTED)).frame(false)).on_hover_text(self.t("remove_name")).clicked() {
                                    let (id, n) = (s.id, n.clone());
                                    self.change(|l, _| {
                                        if let Some(sl) = l.slots.iter_mut().find(|x| x.id == id) {
                                            sl.names.retain(|x| *x != n);
                                        }
                                        l.slots.retain(|x| x.center || !x.names.is_empty());
                                    });
                                }
                            });
                        });
                        if !native {
                            fr.response.on_hover_text(self.t("chip_not_native"));
                        }
                    }
                });
            }
            if let Some(n) = detach_req {
                self.detach(s.id, &n);
                return;
            }
            if shared {
                if ui.button(self.t("split_this")).on_hover_text(self.t("split_this_tip")).clicked() {
                    let id = s.id;
                    let mut n = 0;
                    self.change(|l, m| n = model::split_frame(l, id, m));
                    let t = self.tf("split_done", &[&n.to_string()]);
                    self.toast(t, false);
                }
            }
            self.name_input(ui, Some(s.id));
        }
        ui.add_space(6.0);
        let mut v = s.clone();
        let mut changed = false;
        let mons = self.place_mons();
        let mon = model::monitor_under(&v, &mons).cloned();
        let step = self.step;

        // ---- position
        ui.separator();
        theme::section(ui, self.t("sec_position"));
        let kc = self.key_corner.filter(|k| Some(k.0) == self.sel).map(|k| k.1);
        let corner_name = |c: Corner| match c {
            Corner::NW => "kc_nw",
            Corner::NE => "kc_ne",
            Corner::SW => "kc_sw",
            Corner::SE => "kc_se",
        };
        let hint = match kc {
            Some(c) => self.tf("keys_resize", &[self.t(corner_name(c))]),
            None => self.t("keys_move").to_string(),
        };
        ui.label(RichText::new(hint).size(11.5).color(if kc.is_some() { AMBER } else { DIM }));
        ui.horizontal(|ui| {
            // arrow pad
            egui::Grid::new("pad").spacing([3.0, 3.0]).show(ui, |ui| {
                ui.label("");
                if arrow_button(ui, 0).on_hover_text(self.t("move_up")).clicked() { v.y -= step; changed = true; }
                ui.label("");
                ui.end_row();
                if arrow_button(ui, 3).on_hover_text(self.t("move_left")).clicked() { v.x -= step; changed = true; }
                if center_button(ui).on_hover_text(self.t("center_on_monitor")).clicked() {
                    if let Some(m) = &mon {
                        v.x = (m.x as f32 + (m.w as f32 - v.w) / 2.0).round();
                        v.y = (m.y as f32 + (m.h as f32 - v.h) / 2.0).round();
                        changed = true;
                    }
                }
                if arrow_button(ui, 1).on_hover_text(self.t("move_right")).clicked() { v.x += step; changed = true; }
                ui.end_row();
                ui.label("");
                if arrow_button(ui, 2).on_hover_text(self.t("move_down")).clicked() { v.y += step; changed = true; }
                ui.label("");
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(self.t("step")).size(11.0).color(MUTED));
                egui::ComboBox::from_id_salt("step").selected_text(format!("{} px", step as i32)).width(74.0).show_ui(ui, |ui| {
                    for st in [1.0f32, 10.0, 50.0, 100.0] {
                        if ui.selectable_label(step == st, format!("{} px", st as i32)).clicked() {
                            self.step = st;
                        }
                    }
                });
                ui.label(RichText::new(self.t("size")).size(11.0).color(MUTED));
                ui.horizontal(|ui| {
                    for (lab, f) in [("-", 1.0 / 1.05f32), ("+", 1.05f32)] {
                        if ui.add_sized([34.0, 24.0], egui::Button::new(lab)).on_hover_text(self.t(if lab == "+" { "size_up" } else { "size_down" })).clicked() {
                            let (cx, cy) = (v.x + v.w / 2.0, v.y + v.h / 2.0);
                            let r = v.w / v.h.max(1.0);
                            v.w = (v.w * f).max(40.0).round();
                            v.h = (v.w / r).round();
                            v.x = (cx - v.w / 2.0).round();
                            v.y = (cy - v.h / 2.0).round();
                            changed = true;
                        }
                    }
                });
            });
        });
        ui.label(RichText::new(self.t("stick_to")).size(11.0).color(MUTED));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (k, side) in [("side_left", 0), ("side_top", 1), ("side_right", 2), ("side_bottom", 3)] {
                if ui.small_button(self.t(k)).on_hover_text(self.t("stick_tip")).clicked() {
                    if let Some(m) = &mon {
                        match side {
                            0 => v.x = m.x as f32,
                            1 => v.y = m.y as f32,
                            2 => v.x = (m.x + m.w) as f32 - v.w,
                            _ => v.y = (m.y + m.h) as f32 - v.h,
                        }
                        changed = true;
                    }
                }
            }
        });
        egui::Grid::new("geom").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
            for ((l1, f1), (l2, f2)) in [(("x", 0), ("y", 1)), ((self.t("width"), 2), (self.t("height"), 3))] {
                for (lab, f) in [(l1, f1), (l2, f2)] {
                    ui.label(RichText::new(lab).size(12.0).color(TEXT));
                    let ratio = v.w / v.h.max(1.0);
                    let val = match f {
                        0 => &mut v.x,
                        1 => &mut v.y,
                        2 => &mut v.w,
                        _ => &mut v.h,
                    };
                    let r = ui.add_sized([74.0, 24.0], egui::DragValue::new(val).speed(1.0).range(if f >= 2 { 20.0..=16384.0 } else { -16384.0..=16384.0 }).suffix(" px").fixed_decimals(0));
                    if r.changed() {
                        changed = true;
                        if v.lock && f == 2 {
                            v.h = (v.w / ratio).round();
                        }
                        if v.lock && f == 3 {
                            v.w = (v.h * ratio).round();
                        }
                    }
                }
                ui.end_row();
            }
        });

        // ---- shape
        ui.separator();
        theme::section(ui, self.t("sec_shape"));
        let mut lock = v.lock;
        let shape = shape_name(self.lang(), if v.lock { v.aspect } else { v.w / v.h.max(1.0) });
        if ui.checkbox(&mut lock, RichText::new(format!("{}  —  {}", self.t("lock_shape"), shape)).strong()).on_hover_text(self.t("lock_shape_tip")).changed() {
            v.lock = lock;
            if lock {
                let (_, _, iw, ih) = v.image();
                v.aspect = if v.margin == [0.0; 4] { v.w / v.h.max(1.0) } else { iw / ih.max(1.0) };
            }
            changed = true;
        }
        let ratios: [(f32, &str); 8] = [(1.0, "1:1"), (4.0 / 3.0, "4:3"), (3.0 / 4.0, "3:4"), (5.0 / 4.0, "5:4"), (16.0 / 9.0, "16:9"), (16.0 / 10.0, "16:10"), (2.0, "2:1"), (3.0, "3:1")];
        ui.horizontal(|ui| {
            let half = (ui.available_width() - 30.0) / 2.0;
            egui::ComboBox::from_id_salt("ratio").selected_text(self.t("change_ratio")).width(half).height(320.0).show_ui(ui, |ui| {
                for (a, lab) in ratios {
                    if ui.selectable_label(false, lab).clicked() {
                        let (cx, cy) = (v.x + v.w / 2., v.y + v.h / 2.);
                        v.aspect = a;
                        v.lock = true;
                        if v.margin == [0.0; 4] {
                            v.h = (v.w / a).round();
                            v.x = (cx - v.w / 2.).round();
                            v.y = (cy - v.h / 2.).round();
                        }
                        changed = true;
                    }
                }
            });
            egui::ComboBox::from_id_salt("fill").selected_text(self.t("fill_monitor")).width(half).show_ui(ui, |ui| {
                for m in &mons {
                    if ui.selectable_label(false, format!("{}  {}×{}", m.name.trim_start_matches("\\\\.\\"), m.w, m.h)).clicked() {
                        model::fit_in(&mut v, m.into());
                        changed = true;
                    }
                }
            });
        });

        // ---- real proportions of the display(s)
        if !s.center {
            self.real_shape_ui(ui, &s, &mut v, &mut changed);
            self.bezel_ui(ui, &s, &mut v, &mut changed);
        }

        if changed {
            let id = s.id;
            self.change(|l, _| {
                if let Some(x) = l.slots.iter_mut().find(|x| x.id == id) {
                    *x = v;
                }
            });
        }
        if !s.center {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.t("set_aside")).on_hover_text(self.t("set_aside_tip")).clicked() {
                    let id = s.id;
                    self.change(|l, _| {
                        if let Some(x) = l.slots.iter_mut().find(|x| x.id == id) {
                            x.enabled = false;
                        }
                    });
                    self.sel = None;
                }
                if ui.add(theme::danger_button(self.t("delete"))).clicked() {
                    let id = s.id;
                    self.change(|l, _| l.slots.retain(|x| x.id != id));
                    self.sel = None;
                }
            });
        }
        ui.add_space(6.0);
        if ui.add(theme::ghost_button(&format!("‹  {}", self.t("back_to_list")))).clicked() {
            self.sel = None;
        }
    }

    // ------------------------------------------------------------ bottom action bar

    fn action_bar(&mut self, ui: &mut egui::Ui) {
        // while a monitor is unplugged, its banner says it all: no "re-apply" or "move back" here
        let unplugged = !self.mon_missing.is_empty();
        let warns = if unplugged { vec![] } else { self.warnings() };
        let drift = if self.drift_hidden || unplugged { vec![] } else { self.drift() };
        let foreign = self.non_native();
        egui::Panel::bottom("actions").frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            if !drift.is_empty() {
                egui::Frame::new().fill(alpha(AMBER, 26)).stroke(Stroke::new(1.0, alpha(AMBER, 170))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        dot(ui, AMBER, "!");
                        ui.vertical(|ui| {
                            ui.label(RichText::new(self.t("drift_title")).strong().color(Color32::from_rgb(0xFF, 0xD6, 0x99)));
                            let why: Vec<&str> = drift.iter().map(|k| self.t(k)).collect();
                            ui.label(RichText::new(why.join(" · ")).size(12.0).color(Color32::from_rgb(0xFF, 0xD6, 0x99)));
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(self.t("drift_hide")).clicked() {
                                self.drift_hidden = true;
                            }
                            if ui.small_button(self.t("m_diag")).clicked() {
                                self.modal = Some(Modal::Diagnostic);
                            }
                            let can = self.can_apply();
                            let r = ui.add_enabled(can.is_ok(), egui::Button::new(RichText::new(self.t("drift_reapply")).strong()));
                            let r = match &can {
                                Err(e) => r.on_disabled_hover_text(e),
                                Ok(()) => r,
                            };
                            if r.clicked() {
                                self.modal = Some(Modal::ConfirmApply);
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
            if !foreign.is_empty() {
                egui::Frame::new().fill(alpha(AMBER, 18)).stroke(Stroke::new(1.0, alpha(AMBER, 110))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        dot(ui, AMBER, "!");
                        ui.label(RichText::new(self.tf("w_not_native", &[&foreign.join(", ")])).color(Color32::from_rgb(0xFF, 0xD6, 0x99)).size(12.5));
                    });
                });
                ui.add_space(4.0);
            }
            for w in &warns {
                let col = if w.blocking() { RED } else { AMBER };
                egui::Frame::new().fill(alpha(col, 18)).stroke(Stroke::new(1.0, alpha(col, 110))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        dot(ui, col, "!");
                        ui.label(RichText::new(self.warn_text(w)).color(Color32::from_rgb(0xFF, 0xD6, 0x99)).size(12.5));
                        if let Some(id) = w.slot() {
                            if ui.small_button(self.t("fix")).on_hover_text(self.t("fix_tip")).clicked() {
                                self.change(|l, mons| {
                                    if let Some(s) = l.slots.iter_mut().find(|s| s.id == id) {
                                        model::snap_into(s, mons);
                                    }
                                });
                            }
                            if ui.small_button(self.t("select")).clicked() {
                                self.sel = Some(id);
                            }
                        }
                    });
                });
                ui.add_space(4.0);
            }
            self.masks_bar(ui);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let (w, h) = model::resolution(&self.layout, &self.env.monitors);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.t("dcs_resolution")).color(MUTED));
                        ui.label(RichText::new(format!("{w} × {h}")).monospace().size(15.0).strong().color(ACCENT));
                        ui.label(RichText::new(self.t("windowed")).color(MUTED).size(12.0));
                        if foreign.is_empty() {
                            ui.add_space(10.0);
                            let r = egui::Frame::new().stroke(Stroke::new(1.0, alpha(ACCENT, 110))).fill(alpha(ACCENT, 14)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(8, 1)).show(ui, |ui| {
                                ui.label(RichText::new(self.t("ic_short")).size(11.5).color(ACCENT));
                            });
                            r.response.on_hover_text(self.t("ic_tip"));
                        }
                    });
                    let o = &self.env.options;
                    let cur = if !o.found {
                        self.t("dcs_options_missing").to_string()
                    } else {
                        let fs = if o.full_screen == "true" { self.t("on") } else { self.t("off") };
                        let state = if self.is_applied() { self.t("up_to_date") } else { self.t("will_update") };
                        format!("{} {}×{} · {} · {} {} — {}", self.t("dcs_now"), o.width, o.height, self.tf("setup_label", &[&o.monitor_setup]), self.t("fullscreen"), fs, state)
                    };
                    ui.label(RichText::new(cur).size(11.5).color(DIM));
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let can = self.can_apply();
                    let r = ui.add_enabled(can.is_ok(), theme::primary_button(&self.t("apply")).min_size(vec2(230.0, 40.0)));
                    let r = match &can {
                        Err(e) => r.on_disabled_hover_text(e),
                        Ok(()) => r.on_hover_text(self.t("apply_tip")),
                    };
                    if r.clicked() {
                        self.modal = Some(Modal::ConfirmApply);
                    }
                    let ok_save = self.saved().is_dir() && !warns.iter().any(|w| w.blocking());
                    if ui.add_enabled(ok_save, egui::Button::new(self.t("save_only")).min_size(vec2(0.0, 40.0))).on_hover_text(self.t("save_only_tip")).clicked() {
                        self.save_or_apply(false);
                    }
                    if self.env.dcs_running {
                        ui.label(RichText::new(self.t("reason_dcs_running")).size(12.0).color(AMBER));
                    }
                });
            });
            egui::CollapsingHeader::new(RichText::new(self.t("advanced")).size(12.0).color(MUTED)).id_salt("adv").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("name_in_dcs")).size(12.0).color(MUTED));
                    let mut n = self.layout.name.clone();
                    if ui.add(egui::TextEdit::singleline(&mut n).desired_width(220.0)).lost_focus() && n != self.layout.name {
                        self.change(|l, _| l.name = n);
                    }
                    ui.label(RichText::new(self.t("file_name")).size(12.0).color(MUTED));
                    let mut f = self.layout.filename.clone();
                    if ui.add(egui::TextEdit::singleline(&mut f).desired_width(180.0)).lost_focus() && f != self.layout.filename {
                        match dcs::sanitize_stem(&f, &self.install()) {
                            Ok(s) => self.change(|l, _| l.filename = s),
                            Err(e) => {
                                let t = self.err_text(&e);
                                self.toast(t, true)
                            }
                        }
                    }
                    ui.label(RichText::new(".lua").monospace().color(DIM));
                });
                let lua = dcs::generate_setup(&self.layout.name, &model::dcs_rects(&self.layout, &self.env.monitors), "preview").unwrap_or_else(|e| self.err_text(&e));
                egui::Frame::new().fill(INPUT).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                        ui.label(RichText::new(lua).monospace().size(11.5).color(Color32::from_rgb(0x9F, 0xD8, 0xC0)));
                    });
                });
            });
        });
    }

    // ------------------------------------------------------------ canvas

    fn canvas(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(12))).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(self.t("undo"))).on_hover_text("Ctrl+Z").clicked() {
                    self.do_undo();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(self.t("redo"))).on_hover_text("Ctrl+Y").clicked() {
                    self.do_redo();
                }
                ui.add_space(12.0);
                if ui.button("-").on_hover_text(self.t("zoom_out")).clicked() {
                    self.zoom = (self.zoom / 1.25).max(0.4);
                }
                ui.label(RichText::new(format!("{:.0} %", self.zoom * 100.0)).monospace().color(MUTED));
                if ui.button("+").on_hover_text(self.t("zoom_in")).clicked() {
                    self.zoom = (self.zoom * 1.25).min(6.0);
                }
                if ui.button(self.t("zoom_fit")).clicked() {
                    self.zoom = 1.0;
                    self.pan = egui::Vec2::ZERO;
                }
                if let Some(f) = self.focus_ac.clone() {
                    ui.add_space(12.0);
                    let name = self.env.modules.iter().find(|m| m.id == f).map(|m| m.name.clone()).unwrap_or(f);
                    egui::Frame::new().fill(alpha(AMBER, 28)).stroke(Stroke::new(1.0, alpha(AMBER, 150))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                        ui.label(RichText::new(self.tf("focus_on", &[&name])).size(12.0).color(Color32::from_rgb(0xFF, 0xD6, 0x99)));
                        if ui.small_button(self.t("focus_all")).clicked() {
                            self.focus_ac = None;
                        }
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(theme::ghost_button(&self.t("m_shortcuts"))).clicked() {
                        self.modal = Some(Modal::Shortcuts);
                    }
                });
            });
            ui.add_space(4.0);
            let help_h = 20.0;
            let avail = ui.available_size() - vec2(0.0, help_h);
            let (resp, painter) = ui.allocate_painter(avail.max(vec2(200.0, 150.0)), Sense::click_and_drag());
            self.draw_stage(ui, &resp, &painter);
            ui.label(RichText::new(self.t("canvas_help")).size(11.5).color(DIM));
        });
    }

    fn world_bounds(&self) -> Rect {
        let mut r = Rect::NOTHING;
        for m in &self.env.monitors {
            r = r.union(Rect::from_min_size(pos2(m.x as f32, m.y as f32), vec2(m.w as f32, m.h as f32)));
        }
        for s in self.layout.slots.iter().filter(|s| s.enabled) {
            r = r.union(Rect::from_min_size(pos2(s.x, s.y), vec2(s.w, s.h)));
        }
        if !r.is_positive() {
            r = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        }
        r.expand(r.width().max(r.height()) * 0.03)
    }

    fn draw_stage(&mut self, ui: &mut egui::Ui, resp: &egui::Response, p: &egui::Painter) {
        let area = resp.rect;
        // backdrop with grid
        p.rect_filled(area, CornerRadius::same(10), Color32::from_rgb(0x06, 0x09, 0x0C));
        p.rect_stroke(area, CornerRadius::same(10), Stroke::new(1.0, LINE), StrokeKind::Inside);
        let mut x = area.left() + 24.0;
        while x < area.right() {
            p.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], Stroke::new(1.0, Color32::from_white_alpha(6)));
            x += 24.0;
        }
        let mut y = area.top() + 24.0;
        while y < area.bottom() {
            p.line_segment([pos2(area.left(), y), pos2(area.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(6)));
            y += 24.0;
        }
        let wb = self.world_bounds();
        let inner = area.shrink(18.0);
        let fit = (inner.width() / wb.width()).min(inner.height() / wb.height());
        let scale = fit * self.zoom;
        let origin = inner.center() - wb.center().to_vec2() * scale + self.pan;
        let w2s = |x: f32, y: f32| origin + vec2(x, y) * scale;
        let s2w = |pt: Pos2| ((pt - origin) / scale).to_pos2();
        let p = p.with_clip_rect(area.shrink(1.0));

        // monitors
        for m in &self.env.monitors {
            let r = Rect::from_min_max(w2s(m.x as f32, m.y as f32), w2s((m.x + m.w) as f32, (m.y + m.h) as f32)).shrink(2.0);
            p.rect_filled(r.translate(vec2(0.0, 6.0)).expand(3.0), CornerRadius::same(6), Color32::from_black_alpha(110));
            p.rect_filled(r, CornerRadius::same(5), Color32::from_rgb(0x1C, 0x27, 0x30));
            let glass = r.shrink(3.0);
            p.rect_filled(glass, CornerRadius::same(3), if m.primary { Color32::from_rgb(0x0B, 0x16, 0x1A) } else { Color32::from_rgb(0x0C, 0x13, 0x19) });
            p.rect_stroke(glass, CornerRadius::same(3), Stroke::new(1.0, if m.primary { alpha(ACCENT, 70) } else { Color32::from_rgb(0x34, 0x44, 0x4F) }), StrokeKind::Inside);
            // sheen
            let sheen = vec![glass.left_top(), pos2(glass.left() + glass.width() * 0.45, glass.top()), pos2(glass.left(), glass.top() + glass.height() * 0.45)];
            p.add(Shape::convex_polygon(sheen, Color32::from_white_alpha(7), Stroke::NONE));
            let label = format!("{}  {}×{}{}", m.name.trim_start_matches("\\\\.\\"), m.w, m.h, if m.primary { format!("  · {}", self.t("primary")) } else { String::new() });
            p.with_clip_rect(glass.intersect(area)).text(glass.right_bottom() + vec2(-5.0, -4.0), Align2::RIGHT_BOTTOM, label.to_uppercase(), FontId::monospace(9.5), if m.primary { Color32::from_rgb(0x5F, 0x8F, 0x82) } else { DIM });
        }
        // visible area of each monitor (bezel)
        for v in model::visible_monitors(&self.env.monitors, &self.cfg.visible) {
            if let Some(m) = self.env.monitors.iter().find(|m| m.name == v.name) {
                if (v.x, v.y, v.w, v.h) != (m.x, m.y, m.w, m.h) {
                    let r = Rect::from_min_max(w2s(v.x as f32, v.y as f32), w2s((v.x + v.w) as f32, (v.y + v.h) as f32));
                    let outer = Rect::from_min_max(w2s(m.x as f32, m.y as f32), w2s((m.x + m.w) as f32, (m.y + m.h) as f32)).shrink(5.0);
                    for band in [Rect::from_min_max(outer.min, pos2(outer.right(), r.top())), Rect::from_min_max(pos2(outer.left(), r.bottom()), outer.max), Rect::from_min_max(pos2(outer.left(), r.top()), pos2(r.left(), r.bottom())), Rect::from_min_max(pos2(r.right(), r.top()), pos2(outer.right(), r.bottom()))] {
                        if band.is_positive() {
                            p.rect_filled(band, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0x5A, 0x1E, 0x24, 110));
                        }
                    }
                    dashed_rect(&p, r, Stroke::new(1.2, alpha(CYAN, 200)));
                }
            }
        }
        // background preview (behind DCS, like Helios): black, or the cockpit panel
        if self.cfg.masks_on {
            let ctx = ui.ctx().clone();
            for (x, y, w, h) in model::background_rects(&self.layout, &self.env.monitors, self.cfg.masks_all) {
                let r = Rect::from_min_max(w2s(x, y), w2s(x + w, y + h));
                let tex = if self.cfg.bg_panel {
                    let m = self.env.monitors.iter().find(|m| m.x as f32 == x && m.y as f32 == y).cloned();
                    m.and_then(|m| self.panel_texture(&ctx, &m))
                } else {
                    None
                };
                match tex {
                    Some(t) => {
                        p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(235));
                    }
                    None => {
                        p.rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(235));
                    }
                }
            }
        }
        // bezels around the pictures
        {
            let ctx = ui.ctx().clone();
            let slots: Vec<Slot> = self.layout.slots.iter().filter(|s| s.enabled && self.shown(s)).cloned().collect();
            for s in slots {
                let Some(b) = self.slot_bezel(&s) else { continue };
                let (ox, oy, ow, oh) = crate::bezel::outer_for(b.kind, s.image());
                let r = Rect::from_min_max(w2s(ox, oy), w2s(ox + ow, oy + oh));
                match self.bezel_texture(&ctx, &s.names[0], &b, ow as usize) {
                    Some(t) => {
                        p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => dashed_rect(&p, r, Stroke::new(1.0, alpha(SLATE, 160))),
                }
            }
        }
        // DCS window outline
        let (rw, rh) = model::resolution(&self.layout, &self.env.monitors);
        let (ox, oy) = model::origin(&self.layout, &self.env.monitors);
        if rw > 0 && rh > 0 {
            let r = Rect::from_min_max(w2s(ox as f32, oy as f32), w2s((ox + rw) as f32, (oy + rh) as f32));
            p.rect_filled(r, CornerRadius::ZERO, alpha(AMBER, 5));
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(Shape::dashed_line(&pts, Stroke::new(1.0, alpha(AMBER, 180)), 5.0, 4.0));
            let txt = self.tf("dcs_window", &[&format!("{rw}×{rh}")]);
            let galley = p.layout_no_wrap(txt, FontId::monospace(10.0), Color32::from_rgb(0x1A, 0x12, 0x04));
            let tab = Rect::from_min_size(r.left_top() - vec2(0.0, galley.size().y + 4.0), galley.size() + vec2(10.0, 4.0));
            p.rect_filled(tab, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, AMBER);
            p.galley(tab.min + vec2(5.0, 2.0), galley, Color32::BLACK);
        }

        // ---- interaction
        let ptr = resp.hover_pos();
        let hit_tol = 7.0;
        let handle_hit = |s: &Slot, pt: Pos2| -> Option<Corner> {
            let r = Rect::from_min_max(w2s(s.x, s.y), w2s(s.x + s.w, s.y + s.h));
            for (c, q) in [(Corner::NW, r.left_top()), (Corner::NE, r.right_top()), (Corner::SW, r.left_bottom()), (Corner::SE, r.right_bottom())] {
                if (pt - q).length() <= hit_tol + 2.0 || ((pt.x - q.x).abs() <= hit_tol && (pt.y - q.y).abs() <= hit_tol) {
                    return Some(c);
                }
            }
            None
        };
        let order: Vec<u32> = {
            // topmost first: selected, then non-center reversed, then center
            let mut v: Vec<&Slot> = self.layout.slots.iter().filter(|s| s.enabled && self.shown(s)).collect();
            v.sort_by_key(|s| (Some(s.id) == self.sel, !s.center));
            v.iter().rev().map(|s| s.id).collect()
        };
        let hit = |app: &App, pt: Pos2| -> Option<(u32, Option<Corner>)> {
            for id in &order {
                let s = app.slot(*id).unwrap();
                if let Some(c) = handle_hit(s, pt) {
                    if !s.center || Some(s.id) == app.sel {
                        return Some((*id, Some(c)));
                    }
                }
            }
            for id in &order {
                let s = app.slot(*id).unwrap();
                let r = Rect::from_min_max(w2s(s.x, s.y), w2s(s.x + s.w, s.y + s.h));
                if r.contains(pt) {
                    return Some((*id, None));
                }
            }
            None
        };
        let hovered = ptr.and_then(|pt| hit(self, pt));
        if self.drag.is_none() {
            if let Some((_, c)) = hovered {
                ui.ctx().set_cursor_icon(match c {
                    Some(Corner::NW) | Some(Corner::SE) => CursorIcon::ResizeNwSe,
                    Some(_) => CursorIcon::ResizeNeSw,
                    None => CursorIcon::Grab,
                });
            }
        }
        // tray chip dropped / tray pick placed on a monitor
        let drop = resp.dnd_release_payload::<u32>().map(|p| *p);
        // hover_pos() is None while another widget (a tray chip) is dragged: use the raw pointer
        let raw_ptr = ui.input(|i| i.pointer.latest_pos()).filter(|p| area.contains(*p));
        let mut place_req: Option<(u32, Pos2)> = drop.zip(raw_ptr);
        if resp.clicked() && self.tray_pick.is_some() {
            if let Some(pt) = ptr {
                place_req = Some((self.tray_pick.take().unwrap(), pt));
            }
        }
        if let Some((id, pt)) = place_req {
            let w = s2w(pt);
            let vis = self.place_mons();
            if let Some(m) = self.env.monitors.iter().find(|m| Rect::from_min_size(pos2(m.x as f32, m.y as f32), vec2(m.w as f32, m.h as f32)).contains(w)).and_then(|m| vis.iter().find(|v| v.name == m.name)).cloned() {
                self.change(|l, _| {
                    if let Some(s) = l.slots.iter_mut().find(|s| s.id == id) {
                        if !s.enabled {
                            model::apply_real_aspect(s);
                        }
                        s.enabled = true;
                        model::fit_in(s, (&m).into());
                    }
                });
                self.sel = Some(id);
            }
        } else if resp.drag_started_by(egui::PointerButton::Primary) {
            // hit-test where the button went down, not where the drag was recognised
            let start = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).or(ptr);
            if let Some(pt) = start {
                if let Some((id, corner)) = hit(self, pt) {
                    let s = self.slot(id).unwrap();
                    self.drag = Some(Drag { id, corner, start: pt, orig: s.rect(), before: self.layout.clone(), moved: false });
                    self.sel = Some(id);
                    self.key_corner = corner.map(|c| (id, c));
                } else if self.zoom > 1.0 {
                    self.drag = Some(Drag { id: 0, corner: None, start: pt, orig: (self.pan.x, self.pan.y, 0., 0.), before: self.layout.clone(), moved: false });
                }
            }
        } else if resp.clicked() {
            let h = ptr.and_then(|pt| hit(self, pt));
            self.sel = h.map(|h| h.0);
            // a click on a corner dot picks it for the arrow keys; a click inside goes back to moving
            self.key_corner = h.and_then(|(id, c)| c.map(|c| (id, c)));
        }
        if resp.double_clicked() {
            if let Some((id, _)) = ptr.and_then(|pt| hit(self, pt)) {
                self.change(|l, mons| {
                    if let Some(s) = l.slots.iter_mut().find(|s| s.id == id) {
                        if let Some(m) = model::monitor_under(s, mons) {
                            model::fit_in(s, m.into());
                        }
                    }
                });
            }
        }
        // wheel resize over a slot (one undo step per burst)
        let now = ui.input(|i| i.time);
        if let (Some(pt), Some((id, _))) = (ptr, hovered) {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy.abs() > 0.01 {
                if self.wheel_before.is_none() {
                    self.wheel_before = Some((self.layout.clone(), now));
                }
                let f = 1.0015f32.powf(dy).clamp(0.8, 1.25);
                // keep the centre of the slot as it was when the wheel burst started (no rounding drift)
                let c0 = self.wheel_before.as_ref().and_then(|(l, _)| l.slots.iter().find(|s| s.id == id)).map(|s| (s.x + s.w / 2., s.y + s.h / 2., s.h / s.w.max(1.0)));
                if let Some(s) = self.slot_mut(id) {
                    let (cx, cy, r0) = c0.unwrap_or((s.x + s.w / 2., s.y + s.h / 2., s.h / s.w.max(1.0)));
                    s.w = (s.w * f).max(40.0).round();
                    s.h = if s.lock { (s.w * r0).round() } else { (s.h * f).max(40.0).round() };
                    s.x = (cx - s.w / 2.).round();
                    s.y = (cy - s.h / 2.).round();
                }
                self.sel = Some(id);
                if let Some(wb) = self.wheel_before.as_mut() {
                    wb.1 = now;
                }
                let _ = pt;
            }
        }
        if let Some((_, t)) = &self.wheel_before {
            if now - t > 0.4 {
                let (before, _) = self.wheel_before.take().unwrap();
                self.commit(before);
            } else {
                ui.ctx().request_repaint();
            }
        }
        // dragging
        self.guides.clear();
        if let Some(d) = self.drag.as_mut() {
            if let Some(pt) = ui.input(|i| i.pointer.interact_pos()) {
                let dv = (pt - d.start) / scale;
                if dv.length() * scale > 1.0 {
                    d.moved = true;
                }
                let alt = ui.input(|i| i.modifiers.alt);
                let shift = ui.input(|i| i.modifiers.shift);
                if d.id == 0 {
                    self.pan = vec2(d.orig.0, d.orig.1) + (pt - d.start);
                } else {
                    let tol = if alt { -1.0 } else { 8.0 / scale };
                    let (xs, ys) = snap_lines(&model::visible_monitors(&self.env.monitors, &self.cfg.visible));
                    let (id, corner, o) = (d.id, d.corner, d.orig);
                    let mut guides = vec![];
                    let s = self.layout.slots.iter_mut().find(|s| s.id == id).unwrap();
                    match corner {
                        None => {
                            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                            let (mut nx, mut ny) = (o.0 + dv.x, o.1 + dv.y);
                            if let Some(v) = snap1(nx, &xs, tol) {
                                nx = v;
                                guides.push((true, v));
                            } else if let Some(v) = snap1(nx + o.2, &xs, tol) {
                                nx = v - o.2;
                                guides.push((true, v));
                            } else if let Some(v) = snap1(nx + o.2 / 2., &xs, tol) {
                                nx = v - o.2 / 2.;
                                guides.push((true, v));
                            }
                            if let Some(v) = snap1(ny, &ys, tol) {
                                ny = v;
                                guides.push((false, v));
                            } else if let Some(v) = snap1(ny + o.3, &ys, tol) {
                                ny = v - o.3;
                                guides.push((false, v));
                            } else if let Some(v) = snap1(ny + o.3 / 2., &ys, tol) {
                                ny = v - o.3 / 2.;
                                guides.push((false, v));
                            }
                            s.x = nx.round();
                            s.y = ny.round();
                        }
                        Some(c) => {
                            let left = matches!(c, Corner::NW | Corner::SW);
                            let top = matches!(c, Corner::NW | Corner::NE);
                            let ax = if left { o.0 + o.2 } else { o.0 };
                            let ay = if top { o.1 + o.3 } else { o.1 };
                            let mut px = if left { o.0 } else { o.0 + o.2 } + dv.x;
                            let mut py = if top { o.1 } else { o.1 + o.3 } + dv.y;
                            // locked shape is always kept; when unlocked, Shift keeps the current shape
                            let keep = s.lock || shift;
                            let a = o.2 / o.3.max(1.0); // keep the frame's current shape
                            let (w, h);
                            if keep {
                                if ((px - ax).abs() - o.2).abs() >= ((py - ay).abs() - o.3).abs() * a {
                                    if let Some(v) = snap1(px, &xs, tol) {
                                        px = v;
                                        guides.push((true, v));
                                    }
                                    w = (px - ax).abs().max(40.0);
                                    h = w / a;
                                } else {
                                    if let Some(v) = snap1(py, &ys, tol) {
                                        py = v;
                                        guides.push((false, v));
                                    }
                                    h = (py - ay).abs().max(40.0 / a);
                                    w = h * a;
                                }
                            } else {
                                if let Some(v) = snap1(px, &xs, tol) {
                                    px = v;
                                    guides.push((true, v));
                                }
                                if let Some(v) = snap1(py, &ys, tol) {
                                    py = v;
                                    guides.push((false, v));
                                }
                                w = (px - ax).abs().max(40.0);
                                h = (py - ay).abs().max(40.0);
                            }
                            s.w = w.round();
                            s.h = h.round();
                            s.x = (if left { ax - w } else { ax }).round();
                            s.y = (if top { ay - h } else { ay }).round();
                            if !s.lock && s.margin == [0.0; 4] {
                                s.aspect = s.w / s.h.max(1.0);
                            }
                            ui.ctx().set_cursor_icon(if matches!(c, Corner::NW | Corner::SE) { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw });
                        }
                    }
                    self.guides = guides;
                }
            }
            if ui.input(|i| i.pointer.any_released()) || !ui.input(|i| i.pointer.primary_down()) {
                let d = self.drag.take().unwrap();
                if d.id != 0 && d.moved {
                    self.commit(d.before);
                }
            }
        }

        // ---- slots
        let mut draw: Vec<&Slot> = self.layout.slots.iter().filter(|s| s.enabled && self.shown(s)).collect();
        draw.sort_by_key(|s| (Some(s.id) == self.sel, !s.center));
        let warn_ids: Vec<u32> = self.warnings().iter().filter_map(|w| w.slot()).collect();
        for s in draw {
            let r = Rect::from_min_max(w2s(s.x, s.y), w2s(s.x + s.w, s.y + s.h));
            let col = role_color(s.role());
            let selected = Some(s.id) == self.sel;
            let hov = hovered.map(|h| h.0) == Some(s.id);
            let (ix, iy, iw, ih) = s.image();
            let ri = Rect::from_min_max(w2s(ix, iy), w2s(ix + iw, iy + ih));
            let framed = !s.center && (ri.min - r.min).length() + (ri.max - r.max).length() > 0.5;
            if s.center {
                p.rect_filled(r, CornerRadius::same(3), alpha(ACCENT, 10));
            } else {
                p.rect_stroke(r.expand(2.0), CornerRadius::same(4), Stroke::new(5.0, alpha(col, if hov || selected { 80 } else { 40 })), StrokeKind::Outside);
                // black frame = slot area not covered by the picture
                p.rect_filled(r, CornerRadius::same(3), if framed { Color32::BLACK } else { Color32::from_rgba_unmultiplied(5, 9, 12, 235) });
                p.rect_filled(ri, CornerRadius::same(2), Color32::from_rgba_unmultiplied(5, 9, 12, 235));
                p.rect_filled(ri, CornerRadius::same(2), alpha(col, 34));
                if framed {
                    p.rect_stroke(ri, CornerRadius::same(2), Stroke::new(1.0, alpha(col, 160)), StrokeKind::Inside);
                }
            }
            let stroke = if selected { Stroke::new(1.5, Color32::WHITE) } else { Stroke::new(1.5, col) };
            if s.role() == Role::Other && !selected {
                let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                p.extend(Shape::dashed_line(&pts, stroke, 5.0, 3.0));
            } else {
                p.rect_stroke(r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            }
            if warn_ids.contains(&s.id) {
                p.rect_stroke(r.expand(3.0), CornerRadius::same(4), Stroke::new(2.0, RED), StrokeKind::Outside);
            }
            if selected {
                p.rect_stroke(r.expand(2.0), CornerRadius::same(4), Stroke::new(2.0, col), StrokeKind::Outside);
            }
            // title strip + text
            let tp = p.with_clip_rect(r.intersect(area));
            let strip = Rect::from_min_size(r.min, vec2(r.width(), 14.0_f32.min(r.height())));
            if !s.center {
                tp.rect_filled(strip, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, alpha(col, 60));
            }
            tp.text(strip.left_center() + vec2(5.0, 0.0), Align2::LEFT_CENTER, self.slot_label(s).to_uppercase(), FontId::proportional(10.0), Color32::WHITE);
            if s.lock && !s.center {
                draw_lock(&tp, strip.right_center() + vec2(-10.0, 0.0));
            }
            let ip = p.with_clip_rect(ri.intersect(area));
            let mut ty = strip.bottom().max(ri.top()) + 3.0;
            if ri.height() > 44.0 && !s.center {
                let max_lines = (((ri.bottom() - ty - 16.0) / 12.0).floor() as usize).max(1);
                let names = self.shown_names(s);
                let shown = names.len().min(max_lines);
                for n in names.iter().take(shown) {
                    ip.text(pos2(ri.left() + 5.0, ty), Align2::LEFT_TOP, n, FontId::monospace(10.0), col);
                    ty += 12.0;
                }
                if names.len() > shown {
                    ip.text(pos2(ri.left() + 5.0, ty), Align2::LEFT_TOP, format!("+{}", names.len() - shown), FontId::monospace(10.0), MUTED);
                }
            }
            if s.center {
                tp.text(strip.right_center() + vec2(-6.0, 0.0), Align2::RIGHT_CENTER, format!("{}×{}", s.w as i64, s.h as i64), FontId::monospace(10.0), alpha(ACCENT, 200));
            } else {
                ip.text(ri.right_bottom() + vec2(-5.0, -4.0), Align2::RIGHT_BOTTOM, format!("{}×{}", iw as i64, ih as i64), FontId::monospace(10.0), MUTED);
            }
            // handles
            if !s.center || selected {
                let active = self.key_corner.filter(|k| selected && k.0 == s.id).map(|k| k.1);
                for (c, q) in [(Corner::NW, r.left_top()), (Corner::NE, r.right_top()), (Corner::SW, r.left_bottom()), (Corner::SE, r.right_bottom())] {
                    if active == Some(c) {
                        p.circle_filled(q, 8.0, AMBER);
                        p.circle_stroke(q, 11.0, Stroke::new(2.0, alpha(AMBER, 150)));
                        p.circle_stroke(q, 8.0, Stroke::new(1.5, INPUT));
                        continue;
                    }
                    let over = ptr.is_some_and(|pt| (pt - q).length() < hit_tol + 2.0);
                    let sz = if over { 13.0 } else { 9.0 };
                    let a = if selected || hov { 255 } else { 140 };
                    p.rect_filled(Rect::from_center_size(q, vec2(sz, sz)), CornerRadius::same(2), alpha(if selected { Color32::WHITE } else { col }, a));
                    p.rect_stroke(Rect::from_center_size(q, vec2(sz, sz)), CornerRadius::same(2), Stroke::new(1.0, INPUT), StrokeKind::Inside);
                }
            }
        }
        // snap guides + live readout
        for (vertical, v) in &self.guides {
            if *vertical {
                let x = w2s(*v, 0.0).x;
                p.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], Stroke::new(1.0, alpha(ACCENT, 150)));
            } else {
                let y = w2s(0.0, *v).y;
                p.line_segment([pos2(area.left(), y), pos2(area.right(), y)], Stroke::new(1.0, alpha(ACCENT, 150)));
            }
        }
        if let (Some(d), Some(pt)) = (&self.drag, ptr) {
            if let Some(s) = self.slot(d.id) {
                let txt = format!("x {}  y {}  ·  {}×{}", s.x as i64, s.y as i64, s.w as i64, s.h as i64);
                let g = p.layout_no_wrap(txt, FontId::monospace(11.0), TEXT);
                let r = Rect::from_min_size(pt + vec2(16.0, 16.0), g.size() + vec2(12.0, 6.0));
                p.rect_filled(r, CornerRadius::same(5), PANEL3);
                p.rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0, LINE2), StrokeKind::Inside);
                p.galley(r.min + vec2(6.0, 3.0), g, TEXT);
            }
        }
        if resp.dnd_hover_payload::<u32>().is_some() {
            p.rect_stroke(area.shrink(2.0), CornerRadius::same(10), Stroke::new(2.0, alpha(AMBER, 160)), StrokeKind::Inside);
        }
    }

    // ------------------------------------------------------------ dialogs

    fn modals(&mut self, ctx: &egui::Context) {
        let Some(m) = self.modal.take() else { return };
        let mut keep = true;
        let mut next: Option<Modal> = None;
        let resp = egui::Modal::new(Id::new("modal")).backdrop_color(Color32::from_black_alpha(185)).show(ctx, |ui| {
            ui.set_width(560.0);
            let buttons = |ui: &mut egui::Ui, cancel: &str, ok: &str| -> (bool, bool) {
                let mut r = (false, false);
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    r.1 = ui.add(theme::primary_button(ok).min_size(vec2(110.0, 32.0))).clicked();
                    if !cancel.is_empty() {
                        r.0 = ui.add(egui::Button::new(cancel).min_size(vec2(90.0, 32.0))).clicked();
                    }
                });
                r
            };
            match &m {
                Modal::Welcome => {
                    ui.heading(self.t("welcome_title"));
                    ui.add_space(6.0);
                    for k in ["welcome_1", "welcome_2", "welcome_3"] {
                        ui.label(self.t(k));
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(self.t("welcome_safe")).color(MUTED).size(12.0));
                    let (_, ok) = buttons(ui, "", self.t("welcome_go"));
                    if ok {
                        keep = false;
                        self.cfg.welcome_done = true;
                        self.cfg.save();
                    }
                }
                Modal::ConfirmApply => {
                    let (w, h) = model::resolution(&self.layout, &self.env.monitors);
                    ui.heading(self.t("apply_title"));
                    ui.add_space(6.0);
                    ui.label(self.tf("apply_1", &[&format!("{}.lua", self.layout.filename)]));
                    ui.label(self.tf("apply_2", &[&format!("{w} × {h}")]));
                    let (ox, oy) = model::origin(&self.layout, &self.env.monitors);
                    ui.label(self.tf("apply_3", &[&format!("{ox}, {oy}")]));
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.t("apply_safe")).color(MUTED).size(12.0));
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("apply"));
                    if c {
                        keep = false;
                    }
                    if ok {
                        keep = false;
                        self.save_or_apply(true);
                    }
                }
                Modal::Applied { path, w, h, appset } => {
                    ui.heading(RichText::new(self.t("applied_title")).color(ACCENT));
                    ui.add_space(6.0);
                    ui.label(self.tf("applied_1", &[&format!("{w} × {h}")]));
                    if *appset {
                        ui.label(self.t("applied_appset"));
                    }
                    ui.add_space(4.0);
                    ui.label(self.t("applied_next"));
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.tf("label_colon", &[self.t("file_name"), path])).monospace().size(11.0).color(DIM));
                    let (_, ok) = buttons(ui, "", "OK");
                    if ok {
                        keep = false;
                    }
                }
                Modal::ConfirmRestoreGroup(g) => {
                    ui.heading(self.t("restore_title"));
                    ui.label(self.t("restore_one"));
                    ui.label(RichText::new(self.t("restore_safe")).color(MUTED).size(12.0));
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("restore"));
                    if c {
                        keep = false;
                        next = Some(Modal::History);
                    }
                    if ok {
                        keep = false;
                        let g = *g;
                        self.restore(Some(g));
                        if self.modal.is_none() {
                            next = Some(Modal::History);
                        }
                    }
                }
                Modal::ConfirmRestoreAll => {
                    ui.heading(self.t("restore_all"));
                    ui.label(self.t("restore_all_text"));
                    ui.label(RichText::new(self.t("restore_safe")).color(MUTED).size(12.0));
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("restore"));
                    if c {
                        keep = false;
                        next = Some(Modal::History);
                    }
                    if ok {
                        keep = false;
                        self.restore(None);
                        if self.modal.is_none() {
                            next = Some(Modal::History);
                        }
                    }
                }
                Modal::ConfirmQuit => {
                    ui.heading(self.t("quit_title"));
                    ui.label(self.t("quit_text"));
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("m_quit"));
                    if c {
                        keep = false;
                    }
                    if ok {
                        keep = false;
                        self.allow_close = true;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Modal::ConfirmImportSetup(i) => {
                    let name = self.env.setups.get(*i).map(|s| if s.name.is_empty() { s.file.clone() } else { s.name.clone() }).unwrap_or_default();
                    ui.heading(self.t("import_title"));
                    ui.label(self.tf("import_text", &[&name]));
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("import"));
                    if c {
                        keep = false;
                    }
                    if ok {
                        keep = false;
                        let i = *i;
                        self.import_setup(i);
                    }
                }
                Modal::ImportMismatch(c) => {
                    ui.heading(self.t("mismatch_title"));
                    let desc = |v: &[Monitor]| v.iter().map(|m| format!("{}×{}", m.w, m.h)).collect::<Vec<_>>().join(" + ");
                    ui.label(self.t("mismatch_text"));
                    ui.label(RichText::new(self.tf("label_colon", &[self.t("mismatch_saved"), &desc(&c.monitors)])).monospace().size(11.5));
                    ui.label(RichText::new(self.tf("label_colon", &[self.t("mismatch_now"), &desc(&self.env.monitors)])).monospace().size(11.5));
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::primary_button(self.t("adapt")).min_size(vec2(150.0, 32.0))).clicked() {
                            keep = false;
                            let (l, unplaced) = model::adapt_layout(&c.layout, &c.monitors, &self.env.monitors);
                            self.load_config(l);
                            if unplaced > 0 {
                                let t = self.tf("adapt_unplaced", &[&unplaced.to_string()]);
                                self.toast(t, false);
                            }
                        }
                        if ui.button(self.t("keep_coords")).clicked() {
                            keep = false;
                            self.load_config(c.layout.clone());
                        }
                        if ui.button(self.t("cancel")).clicked() {
                            keep = false;
                        }
                    });
                }
                Modal::Folders { install, saved } => {
                    let (mut i, mut s) = (install.clone(), saved.clone());
                    ui.heading(self.t("m_folders"));
                    ui.add_space(4.0);
                    for (lab, val, list, ok) in [(self.t("install_dir"), &mut i, &self.env.installs, 0), (self.t("saved_dir"), &mut s, &self.env.saved_list, 1)] {
                        ui.label(RichText::new(lab).size(12.0).color(MUTED));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(val).desired_width(400.0));
                            if ui.button(self.t("browse")).clicked() {
                                if let Some(p) = self.dialogs.pick_folder() {
                                    *val = p.display().to_string();
                                }
                            }
                        });
                        let valid = if ok == 0 { dcs::looks_like_install(Path::new(val.as_str())) } else { Path::new(val.as_str()).is_dir() };
                        ui.label(RichText::new(if valid { self.t("folder_ok") } else { self.t("folder_bad") }).size(11.5).color(if valid { ACCENT } else { AMBER }));
                        for c in list.iter() {
                            if ui.small_button(c.display().to_string()).clicked() {
                                *val = c.display().to_string();
                            }
                        }
                        ui.add_space(6.0);
                    }
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("save_folders"));
                    if c {
                        keep = false;
                    } else if ok {
                        keep = false;
                        self.cfg.install = i.trim().to_string();
                        self.cfg.saved = s.trim().to_string();
                        self.cfg.save();
                        self.detect(false);
                        self.toast(self.t("rescanned"), false);
                    } else {
                        next = Some(Modal::Folders { install: i, saved: s });
                        keep = false;
                    }
                }
                Modal::History => {
                    ui.heading(self.t("history_title"));
                    ui.label(RichText::new(self.t("history_text")).size(12.0).color(MUTED));
                    ui.add_space(6.0);
                    match &self.env.journal {
                        Err(e) => {
                            ui.label(RichText::new(self.err_text(e)).color(RED));
                        }
                        Ok(j) if j.is_empty() => {
                            ui.label(RichText::new(self.t("history_empty")).color(DIM));
                        }
                        Ok(j) => {
                            let mut groups: Vec<(u64, Vec<&JournalEntry>)> = vec![];
                            for e in j {
                                match groups.iter_mut().find(|g| g.0 == e.group) {
                                    Some(g) => g.1.push(e),
                                    None => groups.push((e.group, vec![e])),
                                }
                            }
                            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                for (g, es) in groups.iter().rev() {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            let act = match es[0].action.as_str() {
                                                "apply" => self.t("h_apply"),
                                                "save" => self.t("h_save"),
                                                _ => self.t("h_restore"),
                                            };
                                            ui.label(RichText::new(format!("{}  ·  {}", es[0].time, act)).strong());
                                            let files: Vec<String> = es.iter().map(|e| Path::new(&e.target).file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
                                            ui.label(RichText::new(files.join(", ")).monospace().size(11.0).color(MUTED));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if ui.button(self.t("undo_this")).on_hover_text(self.t("undo_this_tip")).clicked() {
                                                next = Some(Modal::ConfirmRestoreGroup(*g));
                                                keep = false;
                                            }
                                        });
                                    });
                                    ui.separator();
                                }
                            });
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.env.journal.as_ref().is_ok_and(|j| !j.is_empty()), theme::danger_button(self.t("restore_all"))).clicked() {
                            next = Some(Modal::ConfirmRestoreAll);
                            keep = false;
                        }
                        if ui.button(self.t("open_backup_folder")).clicked() {
                            platform::open_path(&dcs::journal_dir(&self.saved()));
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(self.t("close")).clicked() {
                                keep = false;
                            }
                        });
                    });
                }
                Modal::Shortcuts => {
                    ui.heading(self.t("m_shortcuts"));
                    egui::Grid::new("keys").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                        for k in ["k_drag", "k_corner", "k_shift", "k_alt", "k_wheel", "k_dbl", "k_arrows", "k_corner_keys", "k_del", "k_esc", "k_undo", "k_save", "k_open", "k_apply"] {
                            let (a, b) = self.t(k).split_once('|').unwrap_or((self.t(k), ""));
                            ui.label(RichText::new(a).monospace().color(ACCENT));
                            ui.label(b);
                            ui.end_row();
                        }
                    });
                    let (_, ok) = buttons(ui, "", self.t("close"));
                    if ok {
                        keep = false;
                    }
                }
                Modal::OriginalBackup => {
                    let path = self.cfg.original_backup.clone().unwrap_or_default();
                    ui.heading(self.t("orig_title"));
                    ui.add_space(4.0);
                    ui.label(self.t("orig_body"));
                    ui.add_space(6.0);
                    egui::Frame::new().fill(INPUT).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&path).monospace().size(12.0).color(ACCENT)).wrap());
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.t("orig_how")).size(12.0).color(MUTED));
                    let (open, ok) = buttons(ui, self.t("orig_open"), self.t("close"));
                    if open {
                        platform::open_path(std::path::Path::new(&path));
                    }
                    if ok {
                        keep = false;
                    }
                }
                Modal::Swap { a, b } => {
                    let (mut a, mut b) = (a.clone(), b.clone());
                    ui.heading(self.t("swap_title"));
                    ui.label(RichText::new(self.t("swap_intro")).size(12.5).color(MUTED));
                    ui.add_space(8.0);
                    let mons = self.env.monitors.clone();
                    let label = |n: &str| mons.iter().find(|m| m.name == n).map(|m| format!("{}  {}×{}", m.name.trim_start_matches("\\\\.\\"), m.w, m.h)).unwrap_or_default();
                    for (k, v) in [("swap_a", &mut a), ("swap_b", &mut b)] {
                        ui.horizontal(|ui| {
                            ui.label(self.t(k));
                            egui::ComboBox::from_id_salt(k).selected_text(label(v)).width(260.0).show_ui(ui, |ui| {
                                for m in &mons {
                                    ui.selectable_value(v, m.name.clone(), label(&m.name));
                                }
                            });
                        });
                    }
                    let ok_pair = a != b && !a.is_empty() && !b.is_empty();
                    let (c, ok) = buttons(ui, self.t("cancel"), self.t("swap_do"));
                    if c {
                        keep = false;
                    } else if ok && ok_pair {
                        keep = false;
                        self.swap_monitors(&a, &b);
                    } else {
                        self.modal = Some(Modal::Swap { a, b });
                    }
                }
                Modal::Diagnostic => {
                    ui.heading(self.t("diag_title"));
                    ui.label(RichText::new(self.t("diag_intro")).size(12.0).color(MUTED));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                        for (state, text) in self.diagnostic() {
                            ui.horizontal_top(|ui| {
                                let (col, sym) = match state {
                                    Diag::Ok => (ACCENT, ""),
                                    Diag::Warn => (AMBER, "!"),
                                    Diag::Fail => (RED, "×"),
                                    Diag::Info => (DIM, "i"),
                                };
                                dot(ui, col, sym);
                                ui.add(egui::Label::new(RichText::new(text).size(12.5)).wrap());
                            });
                            ui.add_space(3.0);
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.t("diag_still_black")).size(11.5).color(MUTED));
                    let (r, ok) = buttons(ui, self.t("diag_refresh"), self.t("close"));
                    if r {
                        self.refresh_files();
                    }
                    if ok {
                        keep = false;
                    }
                }
                Modal::Wifi => {
                    ui.heading(self.t("wifi_title"));
                    if self.wifi_window(ui) {
                        keep = false;
                    }
                }
                Modal::About => {
                    ui.heading(format!("DCS Display Mapper {}", env!("CARGO_PKG_VERSION")));
                    ui.label(self.t("about_text"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary_button(self.t("link_kofi"))).on_hover_text(KOFI_URL).clicked() {
                            platform::open_path(std::path::Path::new(KOFI_URL));
                        }
                        if ui.button(self.t("link_discord")).on_hover_text(DISCORD_URL).clicked() {
                            platform::open_path(std::path::Path::new(DISCORD_URL));
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let mut au = self.cfg.auto_update;
                        if ui.checkbox(&mut au, self.t("auto_update")).on_hover_text(self.t("auto_update_tip")).changed() {
                            self.set_auto_update(au);
                        }
                        if ui.button(self.t("m_check_updates")).clicked() {
                            self.check_updates_clicked();
                        }
                    });
                    ui.label(RichText::new(self.t(if self.cfg.auto_update { "privacy_on" } else { "privacy_off" })).size(11.5).color(MUTED));
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.tf("label_colon", &[self.t("config_file"), &Config::path().display().to_string()])).monospace().size(11.0).color(DIM));
                    let (_, ok) = buttons(ui, "", self.t("close"));
                    if ok {
                        keep = false;
                    }
                }
                Modal::Error(e) => {
                    ui.heading(RichText::new(self.t("error")).color(RED));
                    ui.label(e);
                    let (_, ok) = buttons(ui, "", "OK");
                    if ok {
                        keep = false;
                    }
                }
            }
        });
        if resp.should_close() && !matches!(m, Modal::Welcome | Modal::Folders { .. }) {
            keep = false;
        }
        if let Some(n) = next {
            if self.modal.is_none() {
                self.modal = Some(n);
            }
        } else if keep && self.modal.is_none() {
            self.modal = Some(m);
        }
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some((msg, err, t0)) = self.toast.as_mut() else { return };
        if *t0 < 0.0 {
            *t0 = now;
        }
        let life = if *err { 7.0 } else { 3.0 };
        if now - *t0 > life {
            self.toast = None;
            return;
        }
        let (msg, err) = (msg.clone(), *err);
        egui::Area::new(Id::new("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -150.0)).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
            egui::Frame::new().fill(if err { Color32::from_rgb(0x2A, 0x15, 0x14) } else { PANEL3 }).stroke(Stroke::new(1.0, if err { RED } else { LINE2 })).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, if err { RED } else { ACCENT }, if err { "!" } else { "" });
                    ui.label(msg);
                });
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    /// Display pictures on a monitor, in that monitor's pixels (holes of the cockpit panel).
    fn panel_holes(&self, m: &Monitor) -> Vec<[f32; 4]> {
        self.layout
            .slots
            .iter()
            .filter(|s| s.enabled && !s.center)
            .map(|s| s.image())
            .filter(|&(x, y, w, h)| x < (m.x + m.w) as f32 && x + w > m.x as f32 && y < (m.y + m.h) as f32 && y + h > m.y as f32)
            .map(|(x, y, w, h)| [x - m.x as f32, y - m.y as f32, w, h])
            .collect()
    }

    /// Cockpit panel texture for this monitor, if ready; starts (or refreshes) its rendering.
    fn panel_texture(&mut self, ctx: &egui::Context, m: &Monitor) -> Option<egui::TextureHandle> {
        use std::hash::{Hash, Hasher};
        let holes = self.panel_holes(m);
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        (m.w, m.h).hash(&mut hs);
        for h in &holes {
            for v in h {
                (v.round() as i64).hash(&mut hs);
            }
        }
        format!("{:?}", self.cfg.panel).hash(&mut hs);
        let key = hs.finish();
        let pc = &mut self.panels;
        let (tx, rx) = pc.tx_rx.get_or_insert_with(std::sync::mpsc::channel);
        while let Ok((name, k, w, h, px)) = rx.try_recv() {
            pc.busy.remove(&name);
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            let tex = ctx.load_texture(format!("ddm-panel-{name}"), img, egui::TextureOptions::LINEAR);
            pc.done.insert(name, (k, tex));
        }
        let ready = pc.done.get(&m.name).map(|(k, t)| (*k, t.clone()));
        let stale = ready.as_ref().is_none_or(|(k, _)| *k != key);
        // one rendering at a time per monitor; when it ends a newer one starts if the layout moved on
        if stale && !pc.busy.contains_key(&m.name) && m.w > 0 && m.h > 0 {
            pc.busy.insert(m.name.clone(), key);
            let (tx, name, st, w, h) = (tx.clone(), m.name.clone(), self.cfg.panel.clone(), m.w as usize, m.h as usize);
            let seed = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let px = crate::panel::render(w, h, &holes, &st, seed);
                let _ = tx.send((name, key, w, h, px));
                ctx2.request_repaint();
            });
        }
        ready.map(|(_, t)| t)
    }

    // ------------------------------------------------------------ bezels

    /// Bezel set on this frame, by its first display name (not for cockpit views).
    fn slot_bezel(&self, s: &Slot) -> Option<crate::bezel::BezelCfg> {
        if s.center || !s.enabled {
            return None;
        }
        s.names.first().and_then(|n| self.cfg.bezels.get(n)).cloned()
    }

    fn bezels_active(&self) -> bool {
        (self.cfg.bezels_always || self.env.dcs_running) && !self.env.monitors.is_empty() && self.layout.slots.iter().any(|s| self.slot_bezel(s).is_some())
    }

    /// Bezel picture for this frame, `width` px wide; rendered in the background, the previous
    /// one is kept on screen meanwhile.
    fn bezel_texture(&mut self, ctx: &egui::Context, key: &str, b: &crate::bezel::BezelCfg, width: usize) -> Option<egui::TextureHandle> {
        use std::hash::{Hash, Hasher};
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        (width, format!("{:?}", b.kind), (b.wear * 100.0).round() as i32, self.cfg.bezel_night).hash(&mut hs);
        let k = hs.finish();
        let bc = &mut self.bezel_tex;
        let (tx, rx) = bc.tx_rx.get_or_insert_with(std::sync::mpsc::channel);
        while let Ok((name, kk, w, h, px)) = rx.try_recv() {
            bc.busy.remove(&name);
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            let tex = ctx.load_texture(format!("ddm-bezel-{name}"), img, egui::TextureOptions::LINEAR);
            bc.done.insert(name, (kk, tex));
        }
        let ready = bc.done.get(key).map(|(kk, t)| (*kk, t.clone()));
        let stale = ready.as_ref().is_none_or(|(kk, _)| *kk != k);
        if stale && !bc.busy.contains_key(key) && (40..=6000).contains(&width) {
            bc.busy.insert(key.to_string(), k);
            let (tx, name, b, night) = (tx.clone(), key.to_string(), b.clone(), self.cfg.bezel_night);
            let seed = name.bytes().fold(11u32, |a, c| a.wrapping_mul(31).wrapping_add(c as u32));
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let px = crate::bezel::render_lit(b.kind, width, b.wear, seed, night);
                let (w, h) = crate::bezel::size(b.kind, width);
                let _ = tx.send((name, k, w, h, px));
                ctx2.request_repaint();
            });
        }
        ready.map(|(_, t)| t)
    }

    /// The bezels on the monitors: four always-on-top strips around each picture (the picture
    /// itself stays DCS's). With touch on they take presses without taking the focus from DCS.
    fn bezel_windows(&mut self, ctx: &egui::Context) {
        if !self.bezels_active() {
            return;
        }
        let ppp = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.1);
        let now = ctx.input(|i| i.time);
        if now - self.bezel_tex.noact > 1.0 {
            self.bezel_tex.noact = now;
            crate::platform::no_activate("DCS Display Mapper - bezel");
        }
        let slots: Vec<Slot> = self.layout.slots.clone();
        for s in slots {
            let Some(b) = self.slot_bezel(&s) else { continue };
            let key = s.names[0].clone();
            let img = s.image();
            let (ox, oy, ow, oh) = crate::bezel::outer_for(b.kind, img);
            let Some(tex) = self.bezel_texture(ctx, &key, &b, ow as usize) else { continue };
            let (cx, cy) = (img.0 + img.2 / 2.0, img.1 + img.3 / 2.0);
            let Some(m) = self.env.monitors.iter().find(|m| cx >= m.x as f32 && cx < (m.x + m.w) as f32 && cy >= m.y as f32 && cy < (m.y + m.h) as f32).cloned() else { continue };
            let l = crate::bezel::layout(b.kind, ow);
            let (hx, hy, hw, hh) = (ox + l.hole[0], oy + l.hole[1], l.hole[2], l.hole[3]);
            let strips = [(ox, oy, ow, hy - oy), (ox, hy + hh, ow, oy + oh - hy - hh), (ox, hy, hx - ox, hh), (hx + hw, hy, ox + ow - hx - hw, hh)];
            let bg = if self.masks_active() && self.cfg.bg_panel { self.panel_texture(ctx, &m).map(|t| t.id()) } else { None };
            for (k, (x, y, w, h)) in strips.into_iter().enumerate() {
                // each strip stays on the picture's monitor
                let (x0, y0) = (x.max(m.x as f32), y.max(m.y as f32));
                let (x1, y1) = ((x + w).min((m.x + m.w) as f32), (y + h).min((m.y + m.h) as f32));
                if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
                    continue;
                }
                let uv = Rect::from_min_max(pos2((x0 - ox) / ow, (y0 - oy) / oh), pos2((x1 - ox) / ow, (y1 - oy) / oh));
                let (mx, my, mw, mh) = (m.x as f32, m.y as f32, m.w as f32, m.h as f32);
                let bg_uv = Rect::from_min_max(pos2((x0 - mx) / mw, (y0 - my) / mh), pos2((x1 - mx) / mw, (y1 - my) / mh));
                let vid = egui::ViewportId::from_hash_of(("ddm-bezel", &key, k));
                let vb = egui::ViewportBuilder::default()
                    .with_title("DCS Display Mapper - bezel")
                    .with_decorations(false)
                    .with_resizable(false)
                    .with_taskbar(false)
                    .with_active(false)
                    .with_window_level(egui::WindowLevel::AlwaysOnTop)
                    .with_mouse_passthrough(!b.touch)
                    .with_position(pos2(x0 / ppp, y0 / ppp))
                    .with_inner_size(vec2((x1 - x0) / ppp, (y1 - y0) / ppp));
                let tex_id = tex.id();
                let touch = self.bezel_touch.clone();
                let (kind, left, on) = (b.kind, b.left, b.touch);
                let origin = (x0 - ox, y0 - oy);
                ctx.show_viewport_deferred(vid, vb, move |ui, _| {
                    let r = ui.ctx().content_rect();
                    let p = ui.painter();
                    p.rect_filled(r.expand(4.0), CornerRadius::ZERO, Color32::BLACK);
                    if let Some(t) = bg {
                        p.image(t, r, bg_uv, Color32::WHITE);
                    }
                    p.image(tex_id, r, uv, Color32::WHITE);
                    if on {
                        bezel_touch_input(ui.ctx(), vid, &touch, kind, ow, left, origin);
                    }
                });
            }
        }
    }

    fn bezel_ui(&mut self, ui: &mut egui::Ui, s: &Slot, v: &mut Slot, changed: &mut bool) {
        use crate::bezel::{BezelCfg, BezelKind};
        let Some(key) = s.names.first().cloned() else { return };
        ui.separator();
        theme::section(ui, self.t("sec_bezel"));
        ui.add(egui::Label::new(RichText::new(self.t("bezel_hint")).size(11.5).color(MUTED)).wrap());
        let cur = self.cfg.bezels.get(&key).cloned();
        let name = |me: &Self, k: Option<BezelKind>| {
            me.t(match k {
                None => "bezel_none",
                Some(BezelKind::F16Mfd) => "bezel_f16",
                Some(BezelKind::F18Ddi) => "bezel_f18",
            })
        };
        let mut kind = cur.as_ref().map(|b| b.kind);
        egui::ComboBox::from_id_salt("bezel_kind").selected_text(name(self, kind)).width(200.0).show_ui(ui, |ui| {
            for k in [None, Some(BezelKind::F16Mfd), Some(BezelKind::F18Ddi)] {
                ui.selectable_value(&mut kind, k, name(self, k));
            }
        });
        let mut b = match (kind, cur.clone()) {
            (None, _) => {
                if cur.is_some() {
                    self.cfg.bezels.remove(&key);
                    self.cfg.save();
                }
                return;
            }
            (Some(k), Some(mut b)) => {
                b.kind = k;
                b
            }
            (Some(k), None) => BezelCfg { kind: k, left: !s.names.iter().any(|n| n.to_ascii_uppercase().contains("RIGHT")), wear: 0.6, touch: true },
        };
        ui.horizontal(|ui| {
            ui.radio_value(&mut b.left, true, self.t("bezel_left"));
            ui.radio_value(&mut b.left, false, self.t("bezel_right"));
        });
        ui.horizontal(|ui| {
            ui.label(self.t("bezel_wear"));
            ui.add(egui::Slider::new(&mut b.wear, 0.0..=1.0).show_value(false));
            let w = self.t(if b.wear < 0.2 {
                "wear_new"
            } else if b.wear < 0.7 {
                "wear_used"
            } else {
                "wear_worn"
            });
            ui.label(RichText::new(w).size(11.5).color(MUTED));
        });
        ui.checkbox(&mut b.touch, self.t("bezel_touch")).on_hover_text(self.t("bezel_touch_tip"));
        if b.touch {
            let ok = crate::dcsbios::installed(&self.saved());
            ui.add(egui::Label::new(RichText::new(self.t(if ok { "dcsbios_ok" } else { "dcsbios_missing" })).size(11.5).color(if ok { ACCENT } else { AMBER })).wrap());
            if b.kind == BezelKind::F18Ddi {
                ui.add(egui::Label::new(RichText::new(self.t("bezel_ddi_note")).size(11.0).color(DIM)).wrap());
            }
            let last = self.bezel_touch.lock().map(|t| t.last.clone()).unwrap_or_default();
            if !last.is_empty() {
                ui.label(RichText::new(self.tf("bezel_last", &[&last])).monospace().size(11.0).color(DIM));
            }
        }
        // the bezel on its monitor
        let img = v.image();
        let (ox, oy, ow, oh) = crate::bezel::outer_for(b.kind, img);
        let (cx, cy) = (img.0 + img.2 / 2.0, img.1 + img.3 / 2.0);
        if let Some(m) = self.env.monitors.iter().find(|m| cx >= m.x as f32 && cx < (m.x + m.w) as f32 && cy >= m.y as f32 && cy < (m.y + m.h) as f32).cloned() {
            let fits = ox >= m.x as f32 - 0.5 && oy >= m.y as f32 - 0.5 && ox + ow <= (m.x + m.w) as f32 + 0.5 && oy + oh <= (m.y + m.h) as f32 + 0.5;
            if !fits {
                ui.add(egui::Label::new(RichText::new(self.t("bezel_overflow")).size(11.5).color(AMBER)).wrap());
            }
            if ui.button(self.t("bezel_fit")).on_hover_text(self.t("bezel_fit_tip")).clicked() {
                let (px, py, pw, ph) = crate::bezel::fit_picture(b.kind, img, (m.x as f32, m.y as f32, m.w as f32, m.h as f32));
                let [ml, mt, mr, mb] = v.margin;
                v.x = px - ml;
                v.y = py - mt;
                v.w = pw + ml + mr;
                v.h = ph + mt + mb;
                v.lock = true;
                v.aspect = 1.0;
                *changed = true;
            }
        }
        // for every bezel
        let mut night = self.cfg.bezel_night;
        let mut always = self.cfg.bezels_always;
        ui.checkbox(&mut night, self.t("bezel_night"));
        ui.checkbox(&mut always, self.t("bezel_always")).on_hover_text(self.t("bezel_always_tip"));
        if night != self.cfg.bezel_night || always != self.cfg.bezels_always {
            self.cfg.bezel_night = night;
            self.cfg.bezels_always = always;
            self.cfg.save();
        }
        if Some(&b) != cur.as_ref() {
            self.cfg.bezels.insert(key, b);
            self.cfg.save();
        }
    }

    pub fn masks_active(&self) -> bool {
        self.cfg.masks_on && (self.cfg.masks_always || self.env.dcs_running) && !self.env.monitors.is_empty()
    }

    /// Black click-through windows kept at the BOTTOM of the window stack (just above the Windows
    /// wallpaper) on the secondary monitors: DCS draws its pictures on top of them.
    fn mask_windows(&mut self, ctx: &egui::Context) {
        if !self.masks_active() {
            return;
        }
        let ppp = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.1);
        for (i, (x, y, w, h)) in model::background_rects(&self.layout, &self.env.monitors, self.cfg.masks_all).into_iter().enumerate() {
            let tex = if self.cfg.bg_panel {
                let m = self.env.monitors.iter().find(|m| m.x as f32 == x && m.y as f32 == y).cloned();
                m.and_then(|m| self.panel_texture(ctx, &m)).map(|t| t.id())
            } else {
                None
            };
            let vb = egui::ViewportBuilder::default()
                .with_title("DCS Display Mapper - background")
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_window_level(egui::WindowLevel::AlwaysOnBottom)
                .with_mouse_passthrough(true)
                .with_position(pos2(x / ppp, y / ppp))
                .with_inner_size(vec2(w / ppp, h / ppp));
            ctx.show_viewport_deferred(egui::ViewportId::from_hash_of(("ddm-mask", i)), vb, move |ui, _| {
                let r = ui.ctx().content_rect();
                ui.painter().rect_filled(r.expand(4.0), CornerRadius::ZERO, Color32::BLACK);
                if let Some(t) = tex {
                    ui.painter().image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            });
        }
    }

    fn masks_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut on = self.cfg.masks_on;
            if ui.checkbox(&mut on, RichText::new(self.t("masks_on")).strong()).on_hover_text(self.t("masks_tip")).changed() {
                self.cfg.masks_on = on;
                self.cfg.save();
            }
            ui.add_enabled_ui(self.cfg.masks_on, |ui| {
                let mut only = !self.cfg.masks_always;
                if ui.checkbox(&mut only, self.t("masks_only_dcs")).changed() {
                    self.cfg.masks_always = !only;
                    self.cfg.save();
                }
                let mut all = self.cfg.masks_all;
                if ui.checkbox(&mut all, self.t("masks_all")).changed() {
                    self.cfg.masks_all = all;
                    self.cfg.save();
                }
                ui.separator();
                let mut panel = self.cfg.bg_panel;
                egui::ComboBox::from_id_salt("bg_kind")
                    .selected_text(if panel { self.t("bg_panel") } else { self.t("bg_black") })
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut panel, false, self.t("bg_black"));
                        ui.selectable_value(&mut panel, true, self.t("bg_panel"));
                    });
                if panel != self.cfg.bg_panel {
                    self.cfg.bg_panel = panel;
                    self.cfg.save();
                }
                if self.cfg.bg_panel {
                    let mut st = self.cfg.panel.clone();
                    egui::ComboBox::from_id_salt("bg_color")
                        .selected_text(self.t(panel_color_key(st.color)))
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for c in crate::panel::PanelColor::ALL {
                                ui.selectable_value(&mut st.color, c, self.t(panel_color_key(c)));
                            }
                        });
                    ui.label(self.t("panel_wear"));
                    let mut pct = (st.wear * 100.0).round();
                    let r = ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %").step_by(5.0));
                    st.wear = pct / 100.0;
                    ui.checkbox(&mut st.screws, self.t("panel_screws"));
                    if st != self.cfg.panel {
                        self.cfg.panel = st;
                        // the slider saves on release, the others at once
                        if !r.dragged() {
                            self.cfg.save();
                        }
                    }
                    if r.drag_stopped() {
                        self.cfg.save();
                    }
                }
            });
            if self.cfg.masks_on {
                let n = model::background_rects(&self.layout, &self.env.monitors, self.cfg.masks_all).len();
                let (txt, col) = if !self.masks_active() {
                    (self.t("masks_waiting").to_string(), DIM)
                } else if n == 0 {
                    (self.t("masks_none_needed").to_string(), MUTED)
                } else {
                    (self.tf("masks_active", &[&n.to_string()]), ACCENT)
                };
                ui.label(RichText::new(txt).size(11.5).color(col));
            }
        });
    }

    /// The Bindings tab, isolated: a panic inside it is caught and shown, the rest of the app keeps running.
    /// Advanced exports, step 1: read-only scan and report.
    fn advanced_tab(&mut self, ui: &mut egui::Ui) {
        use crate::advanced::Status;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(20))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(980.0);
                ui.heading(RichText::new(self.t("adv_title")).color(TEXT).strong());
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(self.t("adv_intro")).color(TEXT)).wrap());
                ui.add_space(6.0);
                egui::Frame::new().fill(alpha(AMBER, 18)).stroke(Stroke::new(1.0, alpha(AMBER, 120))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(self.t("adv_warn")).color(TEXT).size(12.5)).wrap());
                });
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(self.t("adv_step1")).color(ACCENT).strong()).wrap());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if self.adv.is_some() { self.t("adv_rescan") } else { self.t("adv_scan") };
                    if ui.add(theme::primary_button(label)).clicked() {
                        let sc = crate::advanced::scan(&self.install(), &self.saved());
                        let rep = crate::advanced::report(&sc, &platform::local_stamp());
                        self.adv = Some((sc, rep, None));
                    }
                    if let Some(rep) = self.adv.as_ref().map(|a| a.1.clone()) {
                        if ui.button(self.t("adv_save")).on_hover_text(self.t("adv_save_tip")).clicked() {
                            let dir = platform::config_dir().join("advanced-exports");
                            let name = format!("scan-{}.txt", platform::local_stamp().replace([':', ' '], "-"));
                            let path = dir.join(name);
                            match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, rep.as_bytes())) {
                                Ok(()) => {
                                    platform::open_path(&dir);
                                    if let Some(a) = &mut self.adv {
                                        a.2 = Some(path);
                                    }
                                }
                                Err(e) => self.modal = Some(Modal::Error(e.to_string())),
                            }
                        }
                        if ui.button(self.t("adv_copy")).clicked() {
                            ui.ctx().copy_text(rep);
                            let t = self.t("adv_copied").to_string();
                            self.toast(t, false);
                        }
                    }
                });
                let Some((sc, _, saved)) = self.adv.clone() else { return };
                if let Some(p) = saved {
                    ui.label(RichText::new(self.tf("adv_saved", &[&p.display().to_string()])).size(12.0).color(MUTED));
                }
                ui.add_space(8.0);
                let exported = sc.modules.iter().flat_map(|m| &m.indicators).filter(|i| matches!(i.status, Status::Exported(_))).count();
                ui.label(RichText::new(self.tf("adv_summary", &[&sc.modules.len().to_string(), &sc.candidates().to_string(), &exported.to_string(), &sc.dcs_version])).color(TEXT).strong());
                let mut only = self.adv_hud_only;
                ui.checkbox(&mut only, self.tf("adv_hud_only", &[&sc.hud_view().to_string()])).on_hover_text(self.t("adv_hud_view_tip"));
                self.adv_hud_only = only;
                ui.add_space(6.0);
                for m in &sc.modules {
                    if only && !m.indicators.iter().any(|i| i.hud_view) {
                        continue;
                    }
                    let cand = m.indicators.iter().filter(|i| i.status == Status::Candidate && !i.hud).count();
                    let head = match m.device_init_readable {
                        Some(false) => format!("{}  ·  {}", m.name, self.t("adv_locked")),
                        _ => self.tf("adv_module", &[&m.name, &cand.to_string(), &m.indicators.len().to_string()]),
                    };
                    egui::CollapsingHeader::new(RichText::new(head).color(if cand > 0 { TEXT } else { MUTED })).id_salt(("adv", &m.folder)).show(ui, |ui| {
                        egui::Grid::new(("advg", &m.folder)).num_columns(3).spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
                            for i in m.indicators.iter().filter(|i| !only || i.hud_view) {
                                ui.label(RichText::new(&i.short).monospace().color(TEXT));
                                let (txt, col) = match &i.status {
                                    Status::Exported(n) if n.is_empty() => (self.t("adv_exported").to_string(), ACCENT),
                                    Status::Exported(n) => (format!("{} {}", self.t("adv_exported"), n.join(", ")), ACCENT),
                                    Status::Candidate if i.hud => (self.t("adv_hud").to_string(), MUTED),
                                    Status::Candidate => (self.t("adv_candidate").to_string(), AMBER),
                                    Status::Compiled => (self.t("adv_compiled").to_string(), MUTED),
                                    Status::Missing => (self.t("adv_missing").to_string(), MUTED),
                                };
                                ui.label(RichText::new(txt).color(col));
                                let mut extra = vec![];
                                if i.hud_view {
                                    extra.push(self.t("adv_hud_view").to_string());
                                }
                                if let Some(p) = &i.patched_by {
                                    extra.push(self.tf("adv_patched", &[p]));
                                }
                                if let Some(a) = i.aspect {
                                    extra.push(crate::aspects::ratio_text(a));
                                }
                                ui.label(RichText::new(extra.join("  ·  ")).size(12.0).color(MUTED)).on_hover_text(&i.rel);
                                ui.end_row();
                            }
                        });
                        if m.indirect > 0 {
                            ui.label(RichText::new(self.tf("adv_indirect", &[&m.indirect.to_string()])).size(12.0).color(MUTED));
                        }
                    });
                }
            });
        });
    }

    fn bindings_tab(&mut self, ui: &mut egui::Ui) {
        let l = self.lang();
        if let Some(msg) = self.bind.crashed.clone() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(20))).show(ui, |ui| {
                ui.label(RichText::new(crate::bindings::text::btf(l, "crashed", &[&msg])).color(RED_TEXT));
                if ui.button(crate::bindings::text::bt(l, "retry")).clicked() {
                    self.bind = Default::default();
                }
            });
            return;
        }
        let c = crate::bindings::ui::Ctx { lang: l, saved: self.saved(), dcs_running: self.env.dcs_running, stamp: platform::local_stamp(), dialogs: self.dialogs.as_ref() };
        let bind = &mut self.bind;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bind.draw(ui, &c)));
        if let Err(p) = r {
            let msg = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into());
            self.bind = Default::default();
            self.bind.crashed = Some(msg);
        }
    }

    /// One frame of the whole UI (also used by the tests).
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        if let Some(w) = &self.wifi {
            w.set_regions(self.wifi_regions());
        }
        if now - self.last_poll > 2.0 {
            self.last_poll = now;
            let was = self.env.dcs_running;
            self.env.dcs_running = platform::dcs_running();
            // monitors plugged in or out (same 2 s watch as BMS Glass)
            // acted on once the same set is seen twice in a row: Windows passes through odd
            // states while a monitor is being plugged in
            let mons = platform::monitors();
            if !mons.is_empty() && mons != self.env.monitors {
                if self.mon_seen.as_ref() == Some(&mons) {
                    self.mon_seen = None;
                    self.env.monitors = mons;
                    self.check_monitors(false);
                } else {
                    self.mon_seen = Some(mons);
                }
            } else {
                self.mon_seen = None;
            }
            if was && !self.env.dcs_running {
                self.refresh_files(); // DCS may have rewritten its files on exit
                if self.mon_apply_pending {
                    self.mon_apply_pending = false;
                    self.apply_quietly();
                }
            } else if !self.env.dcs_running && self.cfg.applied.is_some() {
                // a DCS update or the DCS options screen may change them while the app is open
                self.env.options = dcs::read_options(&self.saved());
                self.env.setups = dcs::list_setups(&self.install(), &self.saved());
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        // window title + close guard
        let title = format!("DCS Display Mapper — {}{}", self.layout.name, if self.dirty() { " *" } else { "" });
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.modal = Some(Modal::ConfirmQuit);
        }
        if self.sel.is_some_and(|id| !self.layout.slots.iter().any(|s| s.id == id && s.enabled)) {
            self.sel = None; // e.g. after an undo that sent the selected display back to the tray
        }
        if self.mode == Mode::Advanced {
            self.menu_bar(ui);
            self.update_banner(ui);
            self.monitor_banner(ui);
            self.advanced_tab(ui);
            self.modals(&ctx);
            self.toasts(&ctx);
            self.mask_windows(&ctx);
            self.bezel_windows(&ctx);
            return;
        }
        if self.mode == Mode::Bindings {
            self.menu_bar(ui);
            self.update_banner(ui);
            self.monitor_banner(ui);
            self.bindings_tab(ui);
            self.modals(&ctx);
            self.toasts(&ctx);
            self.mask_windows(&ctx);
            self.bezel_windows(&ctx);
            return;
        }
        if self.backup_notice && std::env::var_os("DDM_SKIP_VISIBLE").is_some() {
            self.backup_notice = false; // automated tests
        }
        if self.backup_notice && self.modal.is_none() {
            self.backup_notice = false;
            self.modal = Some(Modal::OriginalBackup);
        }
        if self.vis.is_none() && !self.vis_prompted && std::env::var_os("DDM_SKIP_VISIBLE").is_some() {
            self.vis_prompted = true; // automated tests
        }
        if self.vis.is_none() && !self.vis_prompted && self.modal.is_none() && self.cfg.welcome_done && !self.env.monitors.is_empty() {
            self.vis_prompted = true;
            self.start_visible(true); // first launch or a new monitor: check what is visible
        }
        if self.vis.is_none() {
            self.handle_keys(&ctx);
        }
        self.menu_bar(ui);
        self.update_banner(ui);
        self.monitor_banner(ui);
        self.step_bar(ui);
        self.action_bar(ui);
        self.left_panel(ui);
        self.inspector(ui);
        self.canvas(ui);
        self.modals(&ctx);
        self.visible_wizard(&ctx);
        self.toasts(&ctx);
        self.mask_windows(&ctx);
        self.bezel_windows(&ctx);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

/// Button with a drawn triangle (0 up, 1 right, 2 down, 3 left) — fonts lack arrow glyphs.
/// Presses on a bezel window: what lands, is held (repeats, long hold, drag) and lifts.
fn bezel_touch_input(ctx: &egui::Context, vid: egui::ViewportId, touch: &std::sync::Mutex<BezelTouch>, kind: crate::bezel::BezelKind, width: f32, left: bool, origin: (f32, f32)) {
    let (pressed, down, pos, now, ppp) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos(), i.time, i.pixels_per_point));
    let Ok(mut t) = touch.lock() else { return };
    if pressed {
        if let Some(p) = pos {
            let (bx, by) = (origin.0 + p.x * ppp, origin.1 + p.y * ppp);
            if let Some((_, a)) = crate::bezel::touch_action(kind, width, left, bx, by) {
                for l in &a.press {
                    t.send(l);
                }
                if let Some(r) = &a.repeat {
                    t.send(r);
                }
                t.held = Some(Held { window: vid, action: a, t0: now, last: now, long_done: false, drag: 0.0, last_pos: p });
            }
        }
    }
    if !t.held.as_ref().is_some_and(|h| h.window == vid) {
        return;
    }
    if down {
        let mut out = vec![];
        if let Some(h) = t.held.as_mut() {
            if let Some(r) = &h.action.repeat {
                if now - h.t0 > 0.35 && now - h.last >= 0.1 {
                    h.last = now;
                    out.push(r.clone());
                }
            }
            if let (Some(l), false) = (&h.action.long, h.long_done) {
                if now - h.t0 >= 2.0 {
                    h.long_done = true;
                    out.push(l.clone());
                }
            }
            if let (Some(name), Some(p)) = (&h.action.drag, pos) {
                // right or up turns clockwise
                h.drag += ((p.x - h.last_pos.x) - (p.y - h.last_pos.y)) * ppp;
                h.last_pos = p;
                while h.drag >= 10.0 {
                    h.drag -= 10.0;
                    out.push(format!("{name} +3200"));
                }
                while h.drag <= -10.0 {
                    h.drag += 10.0;
                    out.push(format!("{name} -3200"));
                }
            }
        }
        for l in out {
            t.send(&l);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
    } else if let Some(h) = t.held.take() {
        for l in &h.action.release {
            t.send(l);
        }
    }
}

fn arrow_button(ui: &mut egui::Ui, dir: u8) -> egui::Response {
    let r = ui.add_sized([30.0, 26.0], egui::Button::new(""));
    let c = r.rect.center();
    let col = if r.hovered() { ACCENT } else { TEXT };
    let pts = match dir {
        0 => vec![c + vec2(0.0, -5.0), c + vec2(6.0, 4.0), c + vec2(-6.0, 4.0)],
        1 => vec![c + vec2(5.0, 0.0), c + vec2(-4.0, 6.0), c + vec2(-4.0, -6.0)],
        2 => vec![c + vec2(0.0, 5.0), c + vec2(-6.0, -4.0), c + vec2(6.0, -4.0)],
        _ => vec![c + vec2(-5.0, 0.0), c + vec2(4.0, -6.0), c + vec2(4.0, 6.0)],
    };
    ui.painter().add(Shape::convex_polygon(pts, col, Stroke::NONE));
    r
}

fn center_button(ui: &mut egui::Ui) -> egui::Response {
    let r = ui.add_sized([30.0, 26.0], egui::Button::new(""));
    let c = r.rect.center();
    let col = if r.hovered() { ACCENT } else { TEXT };
    ui.painter().circle_stroke(c, 6.0, Stroke::new(1.5, col));
    ui.painter().circle_filled(c, 2.0, col);
    r
}

/// "Carré 1:1", "Rectangle 4:3", "Rectangle 1.42:1"…
fn shape_name(l: Lang, a: f32) -> String {
    let known = [(1.0, "1:1"), (4.0 / 3.0, "4:3"), (3.0 / 4.0, "3:4"), (5.0 / 4.0, "5:4"), (4.0 / 5.0, "4:5"), (16.0 / 9.0, "16:9"), (16.0 / 10.0, "16:10"), (2.0, "2:1"), (3.0, "3:1")];
    let ratio = known.iter().find(|(k, _)| (a / k - 1.0).abs() < 0.01).map(|(_, n)| n.to_string()).unwrap_or_else(|| crate::aspects::ratio_text(a));
    let square = (a - 1.0).abs() < 0.01;
    match (l, square) {
        (Lang::Fr, true) => format!("Carré {ratio}"),
        (Lang::En, true) => format!("Square {ratio}"),
        (_, false) => format!("Rectangle {ratio}"),
    }
}

/// Split chips into rows that fit `width` (egui cannot wrap container widgets by itself).
fn chip_rows(ui: &egui::Ui, labels: &[String], font: FontId, extra: f32, width: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = vec![vec![]];
    let mut used = 0.0;
    for (i, l) in labels.iter().enumerate() {
        let w = ui.fonts_mut(|f| f.layout_no_wrap(l.clone(), font.clone(), Color32::WHITE).size().x) + extra;
        if used + w > width && !rows.last().unwrap().is_empty() {
            rows.push(vec![]);
            used = 0.0;
        }
        rows.last_mut().unwrap().push(i);
        used += w + 6.0;
    }
    rows
}

/// Small filled circle with an optional 1-char mark (fonts lack emoji/symbol glyphs).
fn dot(ui: &mut egui::Ui, col: Color32, mark: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 7.0, col);
    if !mark.is_empty() {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, mark, FontId::proportional(11.0), Color32::BLACK);
    }
}

fn snap_lines(mons: &[Monitor]) -> (Vec<f32>, Vec<f32>) {
    let mut xs = vec![0.0];
    let mut ys = vec![0.0];
    for m in mons {
        xs.extend([m.x as f32, (m.x + m.w) as f32, m.x as f32 + m.w as f32 / 2.0]);
        ys.extend([m.y as f32, (m.y + m.h) as f32, m.y as f32 + m.h as f32 / 2.0]);
    }
    (xs, ys)
}

fn snap1(v: f32, list: &[f32], tol: f32) -> Option<f32> {
    list.iter().copied().filter(|c| (v - c).abs() <= tol).min_by(|a, b| (v - a).abs().total_cmp(&(v - b).abs()))
}

pub fn role_color(r: Role) -> Color32 {
    match r {
        Role::Main => ACCENT,
        Role::Left => CYAN,
        Role::Right => VIOLET,
        Role::Center => AMBER,
        Role::Other => SLATE,
    }
}

fn draw_lock(p: &egui::Painter, c: Pos2) {
    let body = Rect::from_center_size(c + vec2(0.0, 1.5), vec2(7.0, 5.5));
    p.rect_filled(body, CornerRadius::same(1), Color32::from_white_alpha(210));
    let pts: Vec<Pos2> = (0..=10).map(|i| {
        let a = std::f32::consts::PI * (i as f32 / 10.0);
        pos2(c.x - 2.3 * a.cos(), body.top() - 2.6 * a.sin())
    }).collect();
    p.add(Shape::line(pts, Stroke::new(1.2, Color32::from_white_alpha(210))));
}

#[cfg(test)]
mod key_tests {
    use super::*;

    fn slot(lock: bool) -> Slot {
        Slot { id: 1, names: vec![], x: 100., y: 100., w: 400., h: 300., lock, aspect: 4. / 3., enabled: true, center: false, margin: [0.0; 4], view_dx: 0.0 }
    }

    #[test]
    fn corner_keys_keep_the_opposite_corner() {
        let mut s = slot(false);
        key_resize(&mut s, Corner::SE, 10., 0.);
        assert_eq!(s.rect(), (100., 100., 410., 300.));
        key_resize(&mut s, Corner::NW, -10., -10.);
        assert_eq!(s.rect(), (90., 90., 420., 310.));
        key_resize(&mut s, Corner::NE, 0., 10.);
        assert_eq!(s.rect(), (90., 100., 420., 300.));
        key_resize(&mut s, Corner::SW, 20., 0.);
        assert_eq!(s.rect(), (110., 100., 400., 300.));
        // locked 4:3, grow from the top-left: bottom-right stays at (500, 400)
        let mut s = slot(true);
        key_resize(&mut s, Corner::NW, -40., 0.);
        assert_eq!((s.w, s.h), (440., 330.));
        assert_eq!((s.x + s.w, s.y + s.h), (500., 400.));
        key_resize(&mut s, Corner::NW, 0., 30.);
        assert_eq!((s.w, s.h), (400., 300.));
        assert_eq!((s.x + s.w, s.y + s.h), (500., 400.));
        // never below the minimum
        let mut s = slot(false);
        key_resize(&mut s, Corner::SE, -1000., 0.);
        assert_eq!(s.w, 16.);
    }
}
