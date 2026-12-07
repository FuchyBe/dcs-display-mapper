//! The "Bindings" tab: status banner, then three sub-tabs (my bindings, repair, backups).

use super::repair::{self, Plan};
use super::scan::{self, BindRow, DevState, FileDevice, Inventory};
use super::snapshot::{self, Snapshot};
use super::text::{bt, btf, err};
use super::{press, Device};
use crate::app::Dialogs;
use crate::i18n::Lang;
use crate::theme::{self, *};
use eframe::egui::{self, vec2, Align, Color32, CornerRadius, RichText, Stroke};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, PartialEq, Default)]
enum Sub {
    #[default]
    Mine,
    Repair,
    Backups,
}

struct Pressing {
    lost: String,
    rx: Receiver<Result<String, String>>,
    since: f64,
}

#[derive(Default)]
pub struct BindingsUi {
    loaded_for: Option<PathBuf>,
    inv: Inventory,
    connected: Vec<Device>,
    devs: Vec<FileDevice>,
    snaps: Vec<Snapshot>,
    log: Vec<snapshot::LogLine>,
    sub: Sub,
    module: Option<String>,
    file: Option<PathBuf>,
    rows: Vec<BindRow>,
    rows_err: Option<String>,
    search: String,
    /// lost GUID -> chosen target GUID
    targets: Vec<(String, String)>,
    plan: Option<Plan>,
    /// "keep the old binding on duplicates" unchecked (default: checked)
    new_wins: bool,
    pressing: Option<Pressing>,
    undo: Option<Snapshot>,
    confirm_restore: Option<Snapshot>,
    msg: Option<(String, bool)>,
    /// set when the module panicked: shown instead of the tab until "Retry"
    pub crashed: Option<String>,
}

pub struct Ctx<'a> {
    pub lang: Lang,
    pub saved: PathBuf,
    pub dcs_running: bool,
    pub stamp: String,
    pub dialogs: &'a dyn Dialogs,
}

fn fr(l: Lang) -> bool {
    matches!(l, Lang::Fr)
}

impl BindingsUi {
    pub fn reload(&mut self, saved: &Path) {
        self.inv = scan::scan(saved);
        self.connected = super::devices::connected();
        self.devs = scan::devices_in_files(&self.inv, &self.connected);
        self.snaps = snapshot::list(saved);
        self.log = snapshot::read_log(saved);
        self.loaded_for = Some(saved.to_path_buf());
        if self.module.as_ref().is_none_or(|m| !self.inv.modules.iter().any(|x| &x.name == m)) {
            self.module = self.inv.modules.first().map(|m| m.name.clone());
            self.file = None;
        }
        if self.file.as_ref().is_some_and(|f| !f.exists()) {
            self.file = None;
        }
        if self.file.is_none() {
            self.file = self.module_files().first().map(|f| f.path.clone());
        }
        self.load_rows();
        self.plan = None;
    }
    fn module_files(&self) -> Vec<scan::DiffFile> {
        let mut v = self.inv.modules.iter().find(|m| Some(&m.name) == self.module.as_ref()).map(|m| m.files.clone()).unwrap_or_default();
        // joysticks first, unreadable files last
        let rank = |f: &scan::DiffFile| (f.error.is_some(), f.category != "joystick", f.device.to_lowercase());
        v.sort_by_key(rank);
        v
    }
    fn load_rows(&mut self) {
        self.rows.clear();
        self.rows_err = None;
        if let Some(f) = &self.file {
            match scan::read_rows(f) {
                Ok(r) => self.rows = r,
                Err(e) => self.rows_err = Some(e),
            }
        }
    }
    fn lost(&self) -> Vec<FileDevice> {
        self.devs.iter().filter(|d| d.state != DevState::Connected).cloned().collect()
    }
    fn reason(l: Lang, r: &str) -> String {
        let t = bt(l, &format!("r_{r}"));
        if t == "?" { r.to_string() } else { t.to_string() }
    }
    fn state_of(&self, guid: Option<&String>) -> Option<&FileDevice> {
        guid.and_then(|g| self.devs.iter().find(|d| &d.guid == g))
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, c: &Ctx) {
        let l = c.lang;
        if std::env::var_os("DDM_TEST_PANIC_BINDINGS").is_some() {
            panic!("test panic");
        }
        if self.loaded_for.as_deref() != Some(c.saved.as_path()) {
            self.reload(&c.saved);
        }
        self.poll_press(ui.ctx(), c);
        let lost = self.lost();
        let real_lost = lost.iter().filter(|d| d.state != DevState::Missing).count();
        // ---- header: status + tabs
        egui::Panel::top("b_head").frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            let (col, text) = if self.inv.modules.is_empty() {
                (AMBER, bt(l, "st_noinput").to_string())
            } else if real_lost > 0 {
                let names: Vec<String> = lost.iter().filter(|d| d.state != DevState::Missing).map(|d| d.name.clone()).collect();
                (AMBER, btf(l, "st_lost", &[&real_lost.to_string(), &names.join(", ")]))
            } else {
                (ACCENT, bt(l, "st_ok").to_string())
            };
            egui::Frame::new().fill(alpha(col, 24)).stroke(Stroke::new(1.0, alpha(col, 150))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&text).strong().size(14.5).color(if col == ACCENT { ACCENT } else { Color32::from_rgb(0xFF, 0xD6, 0x99) }));
                        let last = self.snaps.first().map(|s| btf(l, "last_backup", &[&s.time])).unwrap_or_else(|| bt(l, "no_backup").to_string());
                        let dcs = if c.dcs_running { bt(l, "dcs_on") } else { bt(l, "dcs_off") };
                        ui.label(RichText::new(format!("{last}  ·  {dcs}")).size(12.0).color(MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(bt(l, "reload")).clicked() {
                            self.reload(&c.saved);
                        }
                        if real_lost > 0 {
                            if ui.add(theme::primary_button(bt(l, "repair_btn"))).clicked() {
                                self.sub = Sub::Repair;
                            }
                            if ui.button(bt(l, "snap_now")).clicked() {
                                self.snapshot(c, "manual");
                            }
                        } else if ui.add(theme::primary_button(bt(l, "snap_now"))).clicked() {
                            self.snapshot(c, "manual");
                        }
                    });
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (s, k) in [(Sub::Mine, "tab_mine"), (Sub::Repair, "tab_repair"), (Sub::Backups, "tab_backups")] {
                    let on = self.sub == s;
                    let label = if s == Sub::Repair && real_lost > 0 { format!("{}  ({})", bt(l, k), real_lost) } else { bt(l, k).to_string() };
                    let b = egui::Button::new(RichText::new(label).strong().color(if on { ACCENT_TEXT } else { TEXT })).fill(if on { ACCENT } else { PANEL }).corner_radius(CornerRadius::same(6));
                    if ui.add(b).clicked() {
                        self.sub = s;
                    }
                }
                if let Some((m, e)) = &self.msg {
                    ui.add_space(12.0);
                    ui.label(RichText::new(m).size(12.5).color(if *e { RED_TEXT } else { ACCENT }));
                }
            });
        });
        match self.sub {
            Sub::Mine => self.tab_mine(ui, c),
            Sub::Repair => self.tab_repair(ui, c),
            Sub::Backups => self.tab_backups(ui, c),
        }
        self.modals(ui, c);
    }

    fn snapshot(&mut self, c: &Ctx, reason: &str) {
        match snapshot::create(&c.saved, reason, &c.stamp) {
            Ok(s) => self.msg = Some((btf(c.lang, "snap_done", &[&s.time]), false)),
            Err(e) => self.msg = Some((err(c.lang, &e), true)),
        }
        self.snaps = snapshot::list(&c.saved);
        self.log = snapshot::read_log(&c.saved);
    }

    // ------------------------------------------------------------ my bindings
    fn tab_mine(&mut self, ui: &mut egui::Ui, c: &Ctx) {
        let l = c.lang;
        egui::Panel::left("b_ac").exact_size(250.0).resizable(false).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            theme::section(ui, bt(l, "aircraft"));
            egui::ScrollArea::vertical().id_salt("b_mods").show(ui, |ui| {
                let mods: Vec<(String, usize, bool)> = self
                    .inv
                    .modules
                    .iter()
                    .map(|m| {
                        let n: usize = m.files.iter().map(|f| f.keys + f.axes).sum();
                        let bad = m.files.iter().any(|f| self.state_of(f.guid.as_ref()).is_some_and(|d| matches!(d.state, DevState::Orphan { .. } | DevState::OrphanAmbiguous { .. })));
                        (m.name.clone(), n, bad)
                    })
                    .collect();
                for (name, n, bad) in mods {
                    let on = self.module.as_ref() == Some(&name);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(on, scan::pretty_module(&name)).on_hover_text(format!("Config\\Input\\{name}")).clicked() && !on {
                            self.module = Some(name.clone());
                            self.file = self.module_files().first().map(|f| f.path.clone());
                            self.load_rows();
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(n.to_string()).size(11.0).color(DIM)).on_hover_text(bt(l, "count_tip"));
                            if bad {
                                ui.label(RichText::new("!").strong().color(AMBER)).on_hover_text(bt(l, "lost_here"));
                            }
                        });
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(14))).show(ui, |ui| {
            if self.inv.modules.is_empty() {
                ui.label(RichText::new(bt(l, "st_noinput")).color(AMBER));
                return;
            }
            let files = self.module_files();
            ui.label(RichText::new(self.module.as_deref().map(scan::pretty_module).unwrap_or_default()).heading().strong());
            // device chips
            ui.horizontal_wrapped(|ui| {
                for f in &files {
                    let on = self.file.as_ref() == Some(&f.path);
                    let st = self.state_of(f.guid.as_ref());
                    let col = match st.map(|d| &d.state) {
                        Some(DevState::Connected) => ACCENT,
                        Some(DevState::Missing) => SLATE,
                        Some(_) => AMBER,
                        None => CYAN,
                    };
                    let name = match f.category.as_str() {
                        "keyboard" => bt(l, "dev_keyboard").to_string(),
                        "mouse" => bt(l, "dev_mouse").to_string(),
                        "trackir" | "headtracker" => bt(l, "dev_head").to_string(),
                        _ => f.device.clone(),
                    };
                    let b = egui::Button::new(RichText::new(format!("{name}  ·  {}", f.keys + f.axes)).color(if on { ACCENT_TEXT } else { col }).size(12.5)).fill(if on { col } else { alpha(col, 18) }).stroke(Stroke::new(1.0, alpha(col, 150))).corner_radius(CornerRadius::same(10));
                    if ui.add(b).on_hover_text(f.guid.clone().unwrap_or_default()).clicked() {
                        self.file = Some(f.path.clone());
                        self.load_rows();
                    }
                }
            });
            ui.add_space(4.0);
            let cur_ok = self.rows_err.is_none();
            if let Some(d) = self.state_of(self.file.as_ref().and_then(|p| files.iter().find(|f| &f.path == p)).and_then(|f| f.guid.as_ref())).cloned() {
                if d.state != DevState::Connected && cur_ok {
                    egui::Frame::new().fill(alpha(AMBER, 22)).stroke(Stroke::new(1.0, alpha(AMBER, 140))).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(if d.state == DevState::Missing { bt(l, "file_missing") } else { bt(l, "file_lost") }).color(Color32::from_rgb(0xFF, 0xD6, 0x99)));
                            if d.state != DevState::Missing && ui.button(bt(l, "repair_btn")).clicked() {
                                self.sub = Sub::Repair;
                            }
                        });
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.label(bt(l, "search"));
                ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(240.0).hint_text(bt(l, "search_hint")));
                ui.label(RichText::new(bt(l, "readonly_note")).size(11.5).color(DIM));
            });
            ui.add_space(6.0);
            if let Some(e) = &self.rows_err {
                ui.label(RichText::new(btf(l, "file_unreadable", &[e])).color(RED_TEXT));
                return;
            }
            let q = self.search.to_lowercase();
            let rows: Vec<&BindRow> = self.rows.iter().filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q) || r.key.to_lowercase().contains(&q) || scan::pretty_key(&r.key, fr(l)).to_lowercase().contains(&q)).collect();
            if rows.is_empty() {
                ui.label(RichText::new(bt(l, "no_rows")).color(DIM));
                return;
            }
            egui::ScrollArea::vertical().id_salt("b_rows").show(ui, |ui| {
                egui::Grid::new("b_grid").striped(true).num_columns(3).spacing(vec2(18.0, 6.0)).min_col_width(120.0).show(ui, |ui| {
                    ui.label(RichText::new(bt(l, "col_control")).strong().color(MUTED));
                    ui.label(RichText::new(bt(l, "col_function")).strong().color(MUTED));
                    ui.label(RichText::new(bt(l, "col_modifier")).strong().color(MUTED));
                    ui.end_row();
                    for r in rows {
                        let col = if r.removed { DIM } else if r.axis { CYAN } else { TEXT };
                        ui.label(RichText::new(scan::pretty_key(&r.key, fr(l))).color(col).strong()).on_hover_text(&r.key);
                        let mut f = RichText::new(if r.name.is_empty() { r.id.clone() } else { r.name.clone() }).color(col);
                        if r.removed {
                            f = f.strikethrough();
                        }
                        let resp = ui.label(f);
                        if r.removed {
                            resp.on_hover_text(bt(l, "removed_tip"));
                        } else {
                            resp.on_hover_text(bt(l, "edit_tip"));
                        }
                        ui.label(RichText::new(r.reformers.iter().map(|m| m.split(" - ").next().unwrap_or(m)).map(|k| scan::pretty_key(k, fr(l))).collect::<Vec<_>>().join(" + ")).size(12.0).color(MUTED));
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(bt(l, "diff_note")).size(11.5).color(DIM));
            });
        });
    }

    // ------------------------------------------------------------ repair
    fn tab_repair(&mut self, ui: &mut egui::Ui, c: &Ctx) {
        let l = c.lang;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(16))).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("b_rep").show(ui, |ui| {
                ui.label(RichText::new(bt(l, "repair_intro")).size(13.0).color(MUTED));
                ui.add_space(8.0);
                if let Some(u) = self.undo.clone() {
                    egui::Frame::new().fill(alpha(ACCENT, 20)).stroke(Stroke::new(1.0, alpha(ACCENT, 140))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(bt(l, "repaired")).strong().color(ACCENT));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(!c.dcs_running, egui::Button::new(bt(l, "undo_repair"))).clicked() {
                                    match snapshot::restore(&c.saved, &u.path, c.dcs_running, &c.stamp) {
                                        Ok(_) => self.msg = Some((bt(l, "repair_undone").into(), false)),
                                        Err(e) => self.msg = Some((err(l, &e), true)),
                                    }
                                    self.undo = None;
                                    self.reload(&c.saved);
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                }
                let lost = self.lost();
                let (orphans, missing): (Vec<FileDevice>, Vec<FileDevice>) = lost.into_iter().filter(|d| d.keys + d.axes > 0).partition(|d| d.state != DevState::Missing);
                if orphans.is_empty() {
                    ui.label(RichText::new(bt(l, "nothing_to_repair")).size(14.0).color(ACCENT));
                }
                for d in &orphans {
                    self.repair_card(ui, c, d);
                    ui.add_space(10.0);
                }
                if !missing.is_empty() {
                    ui.add_space(6.0);
                    egui::CollapsingHeader::new(RichText::new(btf(l, "missing_head", &[&missing.len().to_string()])).color(MUTED)).id_salt("b_missing").show(ui, |ui| {
                        ui.label(RichText::new(bt(l, "missing_note")).size(12.0).color(DIM));
                        ui.add_space(6.0);
                        for d in &missing {
                            self.repair_card(ui, c, d);
                            ui.add_space(8.0);
                        }
                    });
                }
            });
        });
    }

    fn repair_card(&mut self, ui: &mut egui::Ui, c: &Ctx, d: &FileDevice) {
        let l = c.lang;
        let col = if d.state == DevState::Missing { SLATE } else { AMBER };
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, alpha(col, 150))).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&d.name).strong().size(15.0));
            let aircraft: Vec<String> = d.modules.iter().map(|m| scan::pretty_module(m)).collect();
            ui.label(btf(l, "lost_summary", &[&d.keys.to_string(), &d.axes.to_string(), &aircraft.join(", ")]));
            egui::CollapsingHeader::new(RichText::new(bt(l, "tech_details")).size(11.5).color(DIM)).id_salt(("td", &d.guid)).show(ui, |ui| {
                ui.label(RichText::new(btf(l, "old_id", &[&d.guid])).monospace().size(11.0).color(DIM));
                if d.in_modifiers {
                    ui.label(RichText::new(bt(l, "in_modifiers")).size(11.0).color(DIM));
                }
            });
            ui.add_space(6.0);
            // candidates: same name first, then the other plugged-in devices
            let mut cands: Vec<Device> = self.connected.iter().filter(|x| x.name == d.name).cloned().collect();
            let same = cands.len();
            cands.extend(self.connected.iter().filter(|x| x.name != d.name).cloned());
            if cands.is_empty() {
                ui.label(RichText::new(bt(l, "plug_it")).color(MUTED));
                return;
            }
            let chosen = self.targets.iter().find(|(g, _)| g == &d.guid).map(|(_, t)| t.clone()).or_else(|| if same == 1 { Some(cands[0].guid.clone()) } else { None });
            ui.label(RichText::new(if same == 1 { bt(l, "pick_probable") } else if same > 1 { bt(l, "pick_ambiguous") } else { bt(l, "pick_other") }).size(12.5));
            let mut sel = chosen.clone();
            #[allow(deprecated)]
            let show_all_id = egui::Id::new(("b_all", &d.guid));
            let mut show_all = same == 0 || ui.ctx().data(|x| x.get_temp::<bool>(show_all_id)).unwrap_or(false) || chosen.as_ref().is_some_and(|g| cands[same..].iter().any(|x| &x.guid == g));
            for (i, cd) in cands.iter().enumerate() {
                if i >= same && !show_all {
                    break;
                }
                let mut tag = if i < same { bt(l, "same_name").to_string() } else { bt(l, "other_name").to_string() };
                if cands.iter().filter(|x| x.name == cd.name).count() > 1 {
                    let g = cd.guid.trim_matches(|ch| ch == '{' || ch == '}');
                    tag = format!("{tag}  ·  n° …{}", &g[g.len().saturating_sub(4)..]);
                }
                ui.radio_value(&mut sel, Some(cd.guid.clone()), RichText::new(format!("{}   {}", cd.name, tag)).color(if i < same { TEXT } else { MUTED })).on_hover_text(&cd.guid);
            }
            if same > 0 && cands.len() > same && !show_all && ui.small_button(bt(l, "show_others")).clicked() {
                show_all = true;
                ui.ctx().data_mut(|x| x.insert_temp(show_all_id, show_all));
            }
            if sel != chosen {
                if let Some(g) = sel.clone() {
                    self.targets.retain(|(x, _)| x != &d.guid);
                    self.targets.push((d.guid.clone(), g));
                    self.plan = None;
                }
            }
            ui.horizontal(|ui| {
                let busy = self.pressing.is_some();
                if ui.add_enabled(!busy, egui::Button::new(bt(l, "press_btn"))).on_hover_text(bt(l, "press_tip")).clicked() {
                    let hwnd = press::app_window();
                    self.pressing = Some(Pressing { lost: d.guid.clone(), rx: press::listen(self.connected.clone(), hwnd), since: ui.ctx().input(|i| i.time) });
                }
                if let Some(g) = sel.clone() {
                    if ui.button(bt(l, "preview_btn")).clicked() {
                        if let Some(to) = self.connected.iter().find(|x| x.guid == g) {
                            self.plan = Some(repair::plan(&self.inv, &d.guid, to));
                        }
                    }
                }
            });
            // preview
            if let Some(p) = self.plan.clone().filter(|p| p.from_guid == d.guid) {
                ui.add_space(6.0);
                egui::Frame::new().fill(INPUT).stroke(Stroke::new(1.0, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(btf(l, "preview_title", &[&p.from_name, &p.to_name])).strong());
                    for m in &p.moves {
                        let what = if m.merge { btf(l, "mv_merge", &[&m.conflicts.len().to_string()]) } else { bt(l, "mv_rename").to_string() };
                        ui.label(RichText::new(format!("• {} — {} ({})", scan::pretty_module(&m.module), what, btf(l, "bindings_n", &[&m.keys.to_string(), &m.axes.to_string()]))).size(12.5));
                        if !m.conflicts.is_empty() {
                            ui.label(RichText::new(format!("    {}", m.conflicts.join(", "))).size(11.5).color(AMBER));
                        }
                    }
                    if !p.modifiers.is_empty() {
                        ui.label(RichText::new(btf(l, "mv_modifiers", &[&p.modifiers.len().to_string()])).size(12.5));
                    }
                    if p.conflicts() > 0 {
                        let mut ow = !self.new_wins;
                        ui.checkbox(&mut ow, bt(l, "old_wins"));
                        self.new_wins = !ow;
                    }
                    if p.from_name != p.to_name {
                        ui.label(RichText::new(bt(l, "name_differs")).size(12.0).color(AMBER));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let r = ui.add_enabled(!c.dcs_running, theme::primary_button(bt(l, "do_repair")));
                        let r = if c.dcs_running { r.on_disabled_hover_text(bt(l, "err_dcs_running")) } else { r };
                        if r.clicked() {
                            match repair::apply(&c.saved, &self.inv, &p, !self.new_wins, c.dcs_running, &c.stamp) {
                                Ok(before) => {
                                    self.undo = Some(before);
                                    self.msg = Some((bt(l, "repaired").into(), false));
                                }
                                Err(e) => self.msg = Some((err(l, &e), true)),
                            }
                            self.targets.retain(|(x, _)| x != &p.from_guid);
                            self.reload(&c.saved);
                        }
                        ui.label(RichText::new(bt(l, "auto_backup")).size(11.5).color(DIM));
                    });
                });
            }
        });
    }

    fn poll_press(&mut self, ctx: &egui::Context, c: &Ctx) {
        let Some(p) = &self.pressing else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if let Ok(r) = p.rx.try_recv() {
            let lost = p.lost.clone();
            self.pressing = None;
            match r {
                Ok(g) => {
                    let name = self.connected.iter().find(|d| d.guid.eq_ignore_ascii_case(&g)).map(|d| d.name.clone()).unwrap_or_else(|| g.clone());
                    self.targets.retain(|(x, _)| x != &lost);
                    self.targets.push((lost, g));
                    self.plan = None;
                    self.msg = Some((btf(c.lang, "press_found", &[&name]), false));
                }
                Err(e) => self.msg = Some((err(c.lang, &e), true)),
            }
        }
    }

    // ------------------------------------------------------------ backups
    fn tab_backups(&mut self, ui: &mut egui::Ui, c: &Ctx) {
        let l = c.lang;
        egui::Panel::right("b_log").exact_size(420.0).resizable(false).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::same(10)).stroke(Stroke::new(1.0, LINE))).show(ui, |ui| {
            theme::section(ui, bt(l, "log"));
            egui::ScrollArea::vertical().id_salt("log").show(ui, |ui| {
                if self.log.is_empty() {
                    ui.label(RichText::new(bt(l, "log_empty")).color(DIM));
                }
                for line in self.log.iter().take(300) {
                    let a: Vec<&str> = line.args.iter().map(|s| s.as_str()).collect();
                    let text = match (line.kind.as_str(), a.as_slice()) {
                        ("snapshot", [r, f, n]) => btf(l, "log_snapshot", &[&Self::reason(l, r), f, n]),
                        ("restore", [f, n, b]) => btf(l, "log_restore", &[f, n, b]),
                        ("export", [f, to]) => btf(l, "log_export", &[f, to]),
                        ("import", [f, n]) => btf(l, "log_import", &[f, n]),
                        ("repair", [name, from, to, n]) => btf(l, "log_repair", &[name, from, to, n]),
                        _ => format!("{} {}", line.kind, line.args.join(" ")),
                    };
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(&line.time).monospace().size(10.5).color(DIM));
                        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(MUTED)).wrap());
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(16))).show(ui, |ui| {
            ui.label(RichText::new(bt(l, "backups_intro")).size(13.0).color(MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button(bt(l, "snap_now"))).clicked() {
                    self.snapshot(c, "manual");
                }
                if ui.button(bt(l, "snap_import")).clicked() {
                    if let Some(p) = c.dialogs.open_zip() {
                        match snapshot::import(&c.saved, &p, &c.stamp) {
                            Ok((s, skip)) if skip.is_empty() => self.msg = Some((btf(l, "imported", &[&s.files.to_string()]), false)),
                            Ok((s, skip)) => self.msg = Some((btf(l, "imported_skip", &[&s.files.to_string(), &skip.len().to_string(), &skip.join(", ")]), true)),
                            Err(e) => self.msg = Some((err(l, &e), true)),
                        }
                        self.reload(&c.saved);
                    }
                }
            });
            if c.dcs_running {
                ui.label(RichText::new(bt(l, "dcs_running")).size(12.0).color(AMBER));
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("snaps").show(ui, |ui| {
                if self.snaps.is_empty() {
                    ui.label(RichText::new(bt(l, "snap_none")).color(AMBER));
                }
                let snaps = self.snaps.clone();
                for s in &snaps {
                    theme::card().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&s.time).monospace().color(TEXT));
                            ui.label(RichText::new(Self::reason(l, &s.reason)).size(12.0).color(if s.reason == "manual" { ACCENT } else { MUTED }));
                            ui.label(RichText::new(btf(l, "snap_files", &[&s.files.to_string(), &(s.bytes.div_ceil(1024)).to_string()])).size(11.5).color(DIM));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button(bt(l, "export")).clicked() {
                                    let name = s.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                    if let Some(to) = c.dialogs.save_zip(&name) {
                                        match snapshot::export(&c.saved, &s.path, &to, &c.stamp) {
                                            Ok(()) => self.msg = Some((btf(l, "exported", &[&to.display().to_string()]), false)),
                                            Err(e) => self.msg = Some((err(l, &e), true)),
                                        }
                                        self.log = snapshot::read_log(&c.saved);
                                    }
                                }
                                if ui.add_enabled(!c.dcs_running, egui::Button::new(RichText::new(bt(l, "restore")).size(12.0))).on_disabled_hover_text(bt(l, "err_dcs_running")).clicked() {
                                    self.confirm_restore = Some(s.clone());
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        });
    }

    fn modals(&mut self, ui: &mut egui::Ui, c: &Ctx) {
        let l = c.lang;
        if let Some(p) = &self.pressing {
            let left = (press::WAIT_S as f64 - (ui.ctx().input(|i| i.time) - p.since)).max(0.0);
            #[allow(deprecated)]
            let id = egui::Id::new("b_press");
            egui::Modal::new(id).show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.heading(bt(l, "press_title"));
                ui.label(bt(l, "press_body"));
                ui.add(egui::ProgressBar::new((left / press::WAIT_S as f64) as f32).text(format!("{left:.0} s")));
            });
        }
        if let Some(s) = self.confirm_restore.clone() {
            let mut keep = true;
            #[allow(deprecated)]
            let id = egui::Id::new("b_restore");
            egui::Modal::new(id).show(ui.ctx(), |ui| {
                ui.set_width(460.0);
                ui.heading(bt(l, "restore_title"));
                ui.add_space(6.0);
                ui.label(btf(l, "restore_body", &[&s.time, &s.files.to_string()]));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(bt(l, "cancel")).clicked() {
                        keep = false;
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::primary_button(bt(l, "restore"))).clicked() {
                            keep = false;
                            match snapshot::restore(&c.saved, &s.path, c.dcs_running, &c.stamp) {
                                Ok(_) => self.msg = Some((bt(l, "restored").into(), false)),
                                Err(e) => self.msg = Some((err(l, &e), true)),
                            }
                            self.reload(&c.saved);
                        }
                    });
                });
            });
            if !keep || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                self.confirm_restore = None;
            }
        }
    }
}
