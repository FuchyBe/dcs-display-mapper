//! Photorealistic display bezels (option): F-16 MFD and F/A-18 DDI drawn around an exported
//! display. Fully procedural: a height field (bezel body, pushbuttons in their wells, rockers,
//! knobs, screws, painted legends) is lit from the top-left, then worn where hands actually go:
//! the most-pressed buttons get polished caps and rubbed paint on the bezel next to them, the
//! legends near them fade, grime settles in the gaps. The display opening is transparent.

use crate::panel::{fbm, hash, rrect_sd, smooth, Rng};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BezelKind {
    F16Mfd,
    F18Ddi,
}

/// Bezel chosen for one exported display (saved in the configuration, by display name).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BezelCfg {
    pub kind: BezelKind,
    /// left display (MFD_L_…, LEFT_DDI_…) or right
    pub left: bool,
    /// 0 = new … 1 = very worn
    pub wear: f32,
    /// touches sent to DCS through DCS-BIOS
    pub touch: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CtlShape {
    Button,
    /// up/down rocker
    Rocker,
    /// rotary knob with a pointer
    Knob,
    /// fixed square pad in a corner
    Pad,
}

#[derive(Clone, Debug)]
pub struct Ctl {
    /// e.g. "OSB 12", "GAIN", "PB 18", "BRT"
    pub id: String,
    pub shape: CtlShape,
    /// x, y, w, h in bezel pixels
    pub rect: [f32; 4],
    /// how much it is pressed in service, 0..1 (drives the wear)
    pub usage: f32,
    /// rotation about the centre, radians (diagonal rockers)
    pub angle: f32,
}

#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    /// centre
    pub x: f32,
    pub y: f32,
    /// cap height in px
    pub h: f32,
}

#[derive(Clone, Debug)]
pub struct BezelLayout {
    pub side: f32,
    /// height (the DDI is taller than wide)
    pub height: f32,
    /// top corners cut at 45° by this much (0 = square)
    pub chamfer: f32,
    /// raised legend plates
    pub plates: Vec<[f32; 4]>,
    /// painted strokes (chevrons…) with their half-width
    pub marks: Vec<([f32; 4], f32)>,
    /// gap of the dark well around each button
    pub well_gap: f32,
    /// display opening (x, y, w, h)
    pub hole: [f32; 4],
    pub controls: Vec<Ctl>,
    pub labels: Vec<Label>,
    pub screws: Vec<(f32, f32)>,
    /// ambient light sensors (gold rings)
    pub sensors: Vec<(f32, f32)>,
}

/// height / width of the bezel
pub fn aspect(kind: BezelKind) -> f32 {
    match kind {
        BezelKind::F16Mfd => 1.0,
        BezelKind::F18Ddi => 1.07,
    }
}

fn text_width(t: &str, h: f32) -> f32 {
    let u = h / 6.0;
    (t.chars().map(|c| glyph(c).1 + 1.6).sum::<f32>() - 1.6) * u
}

fn local(c: &Ctl, px: f32, py: f32) -> (f32, f32) {
    if c.angle == 0.0 {
        return (px, py);
    }
    let (cx, cy) = (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0);
    let (dx, dy) = (px - cx, py - cy);
    let (ca, sa) = (c.angle.cos(), c.angle.sin());
    (cx + dx * ca + dy * sa, cy - dx * sa + dy * ca)
}

pub fn layout(kind: BezelKind, side: f32) -> BezelLayout {
    let s = side;
    match kind {
        BezelKind::F16Mfd => {
            // after the real MFD: a thin frame, square OSB caps that fill its depth, the four
            // rockers at the ends of the side columns with their legend on the cap, light
            // sensors next to the top corners, screws next to the bottom ones
            let hole = [0.10 * s, 0.10 * s, 0.80 * s, 0.80 * s];
            let usage = [
                0.6, 0.3, 0.4, 0.35, 0.3, // 1-5
                0.2, 0.2, 0.25, 0.2, 0.25, // 6-10
                0.5, 1.0, 0.95, 1.0, 0.8, // 11-15 (DCLT, formats, SWAP)
                0.3, 0.35, 0.4, 0.7, 0.7, // 16-20 (range up/down)
            ];
            let (b, off) = (0.080 * s, 0.050 * s);
            let pos = [0.29f32, 0.395, 0.5, 0.605, 0.71];
            let mut controls = vec![];
            for i in 0..20 {
                let t = pos[i % 5] * s;
                let (cx, cy) = match i / 5 {
                    0 => (t, off),
                    1 => (s - off, t),
                    2 => (s - t, s - off),
                    _ => (off, s - t),
                };
                controls.push(Ctl { angle: 0.0, id: format!("OSB {}", i + 1), shape: CtlShape::Button, rect: [cx - b / 2.0, cy - b / 2.0, b, b], usage: usage[i] });
            }
            let (rw, rh) = (0.080 * s, 0.125 * s);
            let mut labels = vec![];
            for (name, cx, cy, u) in [("GAIN", 0.05, 0.165, 0.35), ("SYM", 0.95, 0.165, 0.45), ("BRT", 0.05, 0.835, 0.6), ("CON", 0.95, 0.835, 0.3)] {
                let (cx, cy) = (cx * s, cy * s);
                controls.push(Ctl { angle: 0.0, id: name.into(), shape: CtlShape::Rocker, rect: [cx - rw / 2.0, cy - rh / 2.0, rw, rh], usage: u });
                labels.push(Label { text: name.into(), x: cx, y: cy, h: 0.014 * s });
            }
            // corner pads (not buttons)
            let p = 0.066 * s;
            for (cx, cy) in [(0.05, 0.05), (0.95, 0.05), (0.05, 0.95), (0.95, 0.95)] {
                controls.push(Ctl { angle: 0.0, id: "pad".into(), shape: CtlShape::Pad, rect: [cx * s - p / 2.0, cy * s - p / 2.0, p, p], usage: 0.0 });
            }
            let screws = vec![(0.175 * s, 0.95 * s), (0.825 * s, 0.95 * s)];
            let sensors = vec![(0.175 * s, 0.05 * s), (0.825 * s, 0.05 * s)];
            BezelLayout { side: s, height: s, chamfer: 0.0, plates: vec![], marks: vec![], well_gap: 0.004 * s, hole, controls, labels, screws, sensors }
        }
        BezelKind::F18Ddi => {
            // after the real DDI: top corners cut at 45° carrying the DAY/NGT and SYM rockers,
            // OFF/BRT knob on a plate at the top, GAIN and CONT rockers at the bottom corners,
            // light-grey pushbuttons each in its dark frame with a centre index bar, legends on
            // small raised plates
            let hh = s * aspect(kind);
            let hole = [0.14 * s, 0.225 * s, 0.72 * s, 0.72 * s];
            // clockwise from the top-left; the MENU button is the middle of the bottom row
            let usage = [
                0.5, 0.55, 0.5, 0.45, 0.4, // top
                0.45, 0.4, 0.4, 0.35, 0.4, // right
                0.45, 0.5, 1.0, 0.5, 0.45, // bottom (MENU in the middle)
                0.55, 0.6, 0.65, 0.6, 0.55, // left (weapon pages)
            ];
            let b = 0.085 * s;
            let px_ = [0.21f32, 0.355, 0.5, 0.645, 0.79];
            let py_ = [0.24f32, 0.40, 0.56, 0.70, 0.85];
            let mut controls = vec![];
            for i in 0..20 {
                let k = i % 5;
                let (cx, cy) = match i / 5 {
                    0 => (hole[0] + hole[2] * px_[k], 0.165 * s),
                    1 => (0.93 * s, hole[1] + hole[3] * py_[k]),
                    2 => (hole[0] + hole[2] * px_[4 - k], 1.005 * s),
                    _ => (0.07 * s, hole[1] + hole[3] * py_[4 - k]),
                };
                let pb = match i / 5 {
                    0 => 6 + k,
                    1 => 11 + k,
                    2 => 16 + k,
                    _ => 5 - k,
                };
                controls.push(Ctl { angle: 0.0, id: format!("PB {pb}"), shape: CtlShape::Button, rect: [cx - b / 2.0, cy - b / 2.0, b, b], usage: usage[i] });
            }
            let (rw, rl) = (0.075 * s, 0.135 * s);
            let mut marks = vec![];
            let q = std::f32::consts::FRAC_PI_4;
            for (name, cx, cy, ang, u) in [("DAY/NGT", 0.137, 0.137, q, 0.35), ("SYM", 0.863, 0.137, -q, 0.3), ("GAIN", 0.07, 0.985, 0.0, 0.45), ("CONT", 0.93, 0.985, 0.0, 0.4)] {
                let (cx, cy) = (cx * s, cy * s);
                controls.push(Ctl { angle: ang, id: name.into(), shape: CtlShape::Rocker, rect: [cx - rw / 2.0, cy - rl / 2.0, rw, rl], usage: u });
                // chevrons at both ends of the rocker, pointing outward
                let (ca, sa) = (ang.cos(), ang.sin());
                let tr = |x: f32, y: f32| (cx + x * ca - y * sa, cy + x * sa + y * ca);
                for sg in [-1.0f32, 1.0] {
                    // a chevron at each end, along the rocker's axis, pointing outward
                    let (ax, ay) = tr(-0.24 * rw, sg * 0.13 * rl);
                    let (bx, by) = tr(0.0, sg * 0.34 * rl);
                    let (dx, dy) = tr(0.24 * rw, sg * 0.13 * rl);
                    marks.push(([ax, ay, bx, by], 0.0045 * s));
                    marks.push(([bx, by, dx, dy], 0.0045 * s));
                }
            }
            let k = 0.07 * s;
            controls.push(Ctl { angle: 0.0, id: "OFF/BRT".into(), shape: CtlShape::Knob, rect: [0.5 * s - k / 2.0, 0.042 * s - k / 2.0, k, k], usage: 0.6 });
            let lh = 0.0135 * s;
            let labels: Vec<Label> = [("DAY", 0.262, 0.062), ("NGT", 0.068, 0.262), ("SYM", 0.738, 0.062), ("OFF", 0.41, 0.075), ("BRT", 0.59, 0.075), ("GAIN", 0.19, 1.032), ("CONT", 0.81, 0.972)]
                .iter()
                .map(|&(t, x, y)| Label { text: t.into(), x: x * s, y: y * s, h: lh })
                .collect();
            let mut plates: Vec<[f32; 4]> = labels
                .iter()
                .filter(|l| l.text != "OFF" && l.text != "BRT")
                .map(|l| {
                    let w = text_width(&l.text, l.h);
                    [l.x - w / 2.0 - 0.6 * l.h, l.y - 1.05 * l.h, w + 1.2 * l.h, 2.1 * l.h]
                })
                .collect();
            // the knob's own plate
            plates.push([0.36 * s, 0.008 * s, 0.28 * s, 0.092 * s]);
            let screws = vec![(0.045 * s, 0.215 * s), (0.955 * s, 0.215 * s), (0.045 * s, 0.31 * s), (0.955 * s, 0.31 * s)];
            BezelLayout { side: s, height: hh, chamfer: 0.20 * s, plates, marks, well_gap: 0.009 * s, hole, controls, labels, screws, sensors: vec![] }
        }
    }
}

// ---------------------------------------------------------------- legends (MS33558-like stroke font)

fn glyph(c: char) -> (&'static [[f32; 4]], f32) {
    // segments on a 4×6 grid (y down), advance width
    match c {
        'A' => (&[[0., 6., 2., 0.], [2., 0., 4., 6.], [0.8, 3.8, 3.2, 3.8]], 4.),
        'B' => (&[[0., 0., 0., 6.], [0., 0., 3., 0.], [3., 0., 4., 1.], [4., 1., 4., 2.], [4., 2., 3., 3.], [0., 3., 3., 3.], [3., 3., 4., 4.], [4., 4., 4., 5.], [4., 5., 3., 6.], [3., 6., 0., 6.]], 4.),
        'C' => (&[[4., 1., 3., 0.], [3., 0., 1., 0.], [1., 0., 0., 1.], [0., 1., 0., 5.], [0., 5., 1., 6.], [1., 6., 3., 6.], [3., 6., 4., 5.]], 4.),
        'D' => (&[[0., 0., 0., 6.], [0., 0., 2.5, 0.], [2.5, 0., 4., 1.5], [4., 1.5, 4., 4.5], [4., 4.5, 2.5, 6.], [2.5, 6., 0., 6.]], 4.),
        'F' => (&[[0., 0., 0., 6.], [0., 0., 4., 0.], [0., 3., 3., 3.]], 4.),
        'G' => (&[[4., 1., 3., 0.], [3., 0., 1., 0.], [1., 0., 0., 1.], [0., 1., 0., 5.], [0., 5., 1., 6.], [1., 6., 3., 6.], [3., 6., 4., 5.], [4., 5., 4., 3.5], [4., 3.5, 2.2, 3.5]], 4.),
        'H' => (&[[0., 0., 0., 6.], [4., 0., 4., 6.], [0., 3., 4., 3.]], 4.),
        'I' => (&[[0., 0., 0., 6.]], 0.),
        'M' => (&[[0., 6., 0., 0.], [0., 0., 2., 3.5], [2., 3.5, 4., 0.], [4., 0., 4., 6.]], 4.),
        'N' => (&[[0., 6., 0., 0.], [0., 0., 4., 6.], [4., 6., 4., 0.]], 4.),
        'O' => (&[[1., 0., 3., 0.], [3., 0., 4., 1.], [4., 1., 4., 5.], [4., 5., 3., 6.], [3., 6., 1., 6.], [1., 6., 0., 5.], [0., 5., 0., 1.], [0., 1., 1., 0.]], 4.),
        'R' => (&[[0., 6., 0., 0.], [0., 0., 3., 0.], [3., 0., 4., 1.], [4., 1., 4., 2.], [4., 2., 3., 3.], [3., 3., 0., 3.], [2., 3., 4., 6.]], 4.),
        'S' => (&[[4., 1., 3., 0.], [3., 0., 1., 0.], [1., 0., 0., 1.], [0., 1., 0., 2.], [0., 2., 1., 3.], [1., 3., 3., 3.], [3., 3., 4., 4.], [4., 4., 4., 5.], [4., 5., 3., 6.], [3., 6., 1., 6.], [1., 6., 0., 5.]], 4.),
        'T' => (&[[0., 0., 4., 0.], [2., 0., 2., 6.]], 4.),
        'U' => (&[[0., 0., 0., 5.], [0., 5., 1., 6.], [1., 6., 3., 6.], [3., 6., 4., 5.], [4., 5., 4., 0.]], 4.),
        'Y' => (&[[0., 0., 2., 3.], [4., 0., 2., 3.], [2., 3., 2., 6.]], 4.),
        _ => (&[], 3.),
    }
}

/// Stroke segments of the legends, in bezel pixels, with the stroke half-width.
fn legend_segments(l: &BezelLayout) -> Vec<([f32; 4], f32)> {
    let mut out = vec![];
    for lb in &l.labels {
        let u = lb.h / 6.0;
        let gap = 1.6;
        let width: f32 = lb.text.chars().map(|c| glyph(c).1 + gap).sum::<f32>() - gap;
        let mut x0 = lb.x - width * u / 2.0;
        let y0 = lb.y - lb.h / 2.0;
        for c in lb.text.chars() {
            let (segs, adv) = glyph(c);
            for sg in segs {
                out.push(([x0 + sg[0] * u, y0 + sg[1] * u, x0 + sg[2] * u, y0 + sg[3] * u], u * 0.42));
            }
            x0 += (adv + gap) * u;
        }
    }
    out
}

fn seg_dist(px: f32, py: f32, s: [f32; 4]) -> f32 {
    let (vx, vy) = (s[2] - s[0], s[3] - s[1]);
    let l2 = (vx * vx + vy * vy).max(1e-6);
    let t = (((px - s[0]) * vx + (py - s[1]) * vy) / l2).clamp(0.0, 1.0);
    (px - (s[0] + vx * t)).hypot(py - (s[1] + vy * t))
}

fn tri_sd(px: f32, py: f32, cx: f32, cy: f32, r: f32, up: bool) -> f32 {
    // small filled triangle, apex up or down; approximate signed distance
    let dy = if up { py - cy } else { cy - py };
    let a = (px - cx).abs() * 1.0 - (dy + r * 0.6) * 0.577;
    a.max(dy - r * 0.45)
}

// ---------------------------------------------------------------- surface

#[derive(Clone, Copy, PartialEq)]
enum Mat {
    Body,
    Cap,
    Knob,
    Screw,
    Sensor,
    Recess,
    Outside,
    Hole,
}

struct Scene {
    l: BezelLayout,
    s: f32,
    seed: u32,
    wear: f32,
    legends: Vec<([f32; 4], f32)>,
    body_rgb: [f32; 3],
    cap_rgb: [f32; 3],
    ddi: bool,
    /// night lighting: cabin dark, legends and OSB stripes back-lit in NVIS green
    night: bool,
}

struct Surf {
    h: f32,
    mat: Mat,
    /// index of the control the pixel belongs to (caps, wells, knobs)
    ctl: i32,
    /// 0..1 coverage of the bezel (alpha)
    cov: f32,
}

impl Scene {
    fn surf(&self, px: f32, py: f32) -> Surf {
        let s = self.s;
        let sd_out = self.outer_sd(px, py);
        let cov_out = smooth(0.7, -0.7, sd_out);
        let hole = self.l.hole;
        // opening: the picture is inset a little behind a black glass frame
        let sd_hole = rrect_sd(px, py, hole, 0.008 * s);
        if sd_hole < -0.5 {
            return Surf { h: -0.03 * s, mat: Mat::Hole, ctl: -1, cov: 0.0 };
        }
        if sd_out > 0.7 {
            return Surf { h: -0.03 * s, mat: Mat::Outside, ctl: -1, cov: 0.0 };
        }
        let cov = cov_out * smooth(-0.5, 0.5, sd_hole);
        // body: rounded bevel at the outer edge
        let bev = 0.007 * s;
        let mut h = -bev + bev * (1.0 - (1.0 - (-sd_out / bev).clamp(0.0, 1.0)).powi(2)).sqrt();
        let mut mat = Mat::Body;
        // stepped recess around the opening
        let lip = 0.009 * s;
        if sd_hole < lip {
            let t = (sd_hole / lip).clamp(0.0, 1.0);
            let step = if t < 0.45 { -0.018 * s } else { -0.018 * s * smooth(1.0, 0.55, t) };
            h += step;
            if t < 0.45 {
                mat = Mat::Recess;
            }
        }
        // raised legend plates
        for p in &self.l.plates {
            let sp = rrect_sd(px, py, *p, 0.006 * s);
            if sp < 1.0 {
                h += 0.0035 * s * smooth(1.0, -1.2, sp);
            }
        }
        let mut ctl = -1;
        for (i, c) in self.l.controls.iter().enumerate() {
            let r = c.rect;
            match c.shape {
                CtlShape::Button | CtlShape::Rocker | CtlShape::Pad => {
                    let (px, py) = local(c, px, py);
                    let rad = r[2].min(r[3]) * 0.18;
                    let gap = self.l.well_gap;
                    let well = [r[0] - gap, r[1] - gap, r[2] + 2.0 * gap, r[3] + 2.0 * gap];
                    let sw = rrect_sd(px, py, well, rad + gap);
                    if sw < 1.0 {
                        let sc = rrect_sd(px, py, r, rad);
                        // the well: a dark gap that drops into the bezel
                        let wh = -0.012 * s * smooth(1.0, -1.5, sw);
                        h = h.min(h + wh);
                        if sw < 0.0 {
                            mat = Mat::Recess;
                            ctl = i as i32;
                        }
                        if sc < 0.8 {
                            let a = smooth(0.8, -0.8, sc);
                            // cap: flat top with a rounded shoulder
                            let sh = 0.006 * s;
                            let top = 0.010 * s - sh + sh * (1.0 - (1.0 - (-sc / sh).clamp(0.0, 1.0)).powi(2)).sqrt();
                            let mut top = top;
                            if c.shape == CtlShape::Rocker {
                                // two halves tilted away from the pivot, with a ridge in the middle
                                let cy = r[1] + r[3] / 2.0;
                                let d = (py - cy).abs() / (r[3] / 2.0);
                                top += 0.006 * s * d - 0.004 * s * smooth(0.12, 0.0, d);
                            } else {
                                // slight dish worn into the top
                                let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                                let d = ((px - cx) / (r[2] / 2.0)).hypot((py - cy) / (r[3] / 2.0));
                                top -= 0.0007 * s * (1.0 - d * d).max(0.0) * (0.3 + c.usage * self.wear);
                            }
                            h = h * (1.0 - a) + top * a;
                            if a > 0.5 {
                                mat = Mat::Cap;
                                ctl = i as i32;
                            }
                        }
                    }
                }
                CtlShape::Knob => {
                    let (cx, cy, rr) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, r[2] / 2.0);
                    let d = (px - cx).hypot(py - cy);
                    // skirt + knurled grip + domed top
                    if d < rr * 1.25 {
                        let ang = (py - cy).atan2(px - cx);
                        let skirt = 0.006 * s * smooth(rr * 1.25, rr * 1.15, d);
                        let knurl = 1.0 - 0.06 * (0.5 + 0.5 * (ang * 36.0).cos()) * smooth(rr * 0.78, rr * 0.92, d);
                        let grip = if d < rr { (0.035 * s) * knurl * smooth(rr, rr - 1.2, d) } else { 0.0 };
                        let dome = if d < rr * 0.8 { 0.004 * s * (1.0 - (d / (rr * 0.8)).powi(2)) } else { 0.0 };
                        let hk = (skirt).max(grip + dome);
                        if hk > 0.0 {
                            h = h.max(h + hk);
                            mat = if d < rr { Mat::Knob } else { mat };
                            ctl = i as i32;
                        }
                    }
                }
            }
        }
        for &(sx, sy) in &self.l.screws {
            let r = 0.011 * s;
            let d = (px - sx).hypot(py - sy);
            if d < r + 1.0 {
                let a = smooth(r + 0.8, r - 0.8, d);
                // countersunk Phillips head
                let mut hs = 0.003 * s * (1.0 - (d / r).powi(2)).max(0.0);
                let (dx, dy) = ((px - sx).abs(), (py - sy).abs());
                if (dx < 0.12 * r && dy < 0.55 * r) || (dy < 0.12 * r && dx < 0.55 * r) {
                    hs -= 0.006 * s * (1.0 - dx.max(dy) / (0.55 * r));
                }
                h = h * (1.0 - a) + (h + hs) * a;
                if a > 0.5 {
                    mat = Mat::Screw;
                }
            }
        }
        for &(sx, sy) in &self.l.sensors {
            let r = 0.016 * s;
            let d = (px - sx).hypot(py - sy);
            if d < r + 1.0 {
                let a = smooth(r + 0.8, r - 0.8, d);
                // gold rim around a dark domed lens
                let hs = if d > r * 0.62 { 0.004 * s } else { 0.002 * s * (1.0 - (d / (r * 0.62)).powi(2)) };
                h = h * (1.0 - a) + (h + hs) * a;
                if a > 0.5 {
                    mat = Mat::Sensor;
                }
            }
        }
        Surf { h, mat, ctl, cov }
    }

    fn outer_sd(&self, px: f32, py: f32) -> f32 {
        let s = self.s;
        let mut d = rrect_sd(px, py, [0.0, 0.0, s, self.l.height], 0.025 * s);
        let c = self.l.chamfer;
        if c > 0.0 {
            let k = std::f32::consts::FRAC_1_SQRT_2;
            d = d.max((c - px - py) * k).max((c - (s - px) - py) * k);
        }
        d
    }

    /// where fingers rest on the bezel: next to each button, on its outer side, by usage
    fn touch(&self, px: f32, py: f32) -> f32 {
        let s = self.s;
        let mut t: f32 = 0.0;
        for c in &self.l.controls {
            let (cx, cy) = (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0);
            // push the blob away from the display, where the finger pad comes from
            let (hx, hy) = (self.l.hole[0] + self.l.hole[2] / 2.0, self.l.hole[1] + self.l.hole[3] / 2.0);
            let (vx, vy) = (cx - hx, cy - hy);
            let n = vx.hypot(vy).max(1.0);
            let (bx, by) = (cx + vx / n * 0.015 * s, cy + vy / n * 0.015 * s);
            let rad = if c.shape == CtlShape::Knob { 0.045 * s } else { 0.045 * s };
            let d = (px - bx).hypot(py - by) / rad;
            t += c.usage * (-d * d).exp();
        }
        t
    }
}

/// soft green halo around the back-lit legends (two box blurs ≈ gaussian)
fn glow(out: &mut [u8], em: &[f32], side: usize, rows: usize, r: usize) {
    let blur = |src: &[f32]| -> Vec<f32> {
        let mut tmp = vec![0f32; src.len()];
        let mut dst = vec![0f32; src.len()];
        let k = (2 * r + 1) as f32;
        for y in 0..rows {
            let mut acc = 0.0;
            for x in 0..(r + 1).min(side) {
                acc += src[y * side + x];
            }
            for x in 0..side {
                tmp[y * side + x] = acc / k;
                if x + r + 1 < side {
                    acc += src[y * side + x + r + 1];
                }
                if x >= r {
                    acc -= src[y * side + x - r];
                }
            }
        }
        for x in 0..side {
            let mut acc = 0.0;
            for y in 0..(r + 1).min(rows) {
                acc += tmp[y * side + x];
            }
            for y in 0..rows {
                dst[y * side + x] = acc / k;
                if y + r + 1 < rows {
                    acc += tmp[(y + r + 1) * side + x];
                }
                if y >= r {
                    acc -= tmp[(y - r) * side + x];
                }
            }
        }
        dst
    };
    let g = blur(&blur(em));
    for (i, &v) in g.iter().enumerate() {
        if out[i * 4 + 3] == 0 || v <= 0.0 {
            continue;
        }
        let add = [0.10 * v, 0.45 * v, 0.14 * v];
        for k in 0..3 {
            out[i * 4 + k] = (out[i * 4 + k] as f32 + add[k] * 255.0).min(255.0) as u8;
        }
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Render a bezel `side`×`side` px. Returns RGBA; the display opening and the outside of the
/// rounded corners are transparent.
/// Pixel size of a bezel `width` px wide.
pub fn size(kind: BezelKind, width: usize) -> (usize, usize) {
    (width, (width as f32 * aspect(kind)).round() as usize)
}

pub fn render(kind: BezelKind, side: usize, wear: f32, seed: u32) -> Vec<u8> {
    render_lit(kind, side, wear, seed, false)
}

/// Same, day or night lighting.
pub fn render_lit(kind: BezelKind, width: usize, wear: f32, seed: u32, night: bool) -> Vec<u8> {
    let (side, rows) = size(kind, width);
    let s = side as f32;
    let l = layout(kind, s);
    let mut legends = legend_segments(&l);
    legends.extend(l.marks.iter().copied());
    let ddi = kind == BezelKind::F18Ddi;
    let sc = Scene {
        l,
        s,
        seed,
        wear: wear.clamp(0.0, 1.0),
        legends,
        body_rgb: if ddi { [0.075, 0.078, 0.082] } else { [0.085, 0.088, 0.092] },
        cap_rgb: if ddi { [0.40, 0.41, 0.41] } else { [0.15, 0.16, 0.18] },
        ddi,
        night,
    };
    let n = side * rows;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let rows_per = rows.div_ceil(threads).max(1);
    // ---- pass 1: height field and materials
    let mut hgt = vec![0f32; n];
    let mut mats = vec![(Mat::Outside, -1i32, 0f32); n];
    std::thread::scope(|scp| {
        for ((ci, hc), mc) in hgt.chunks_mut(rows_per * side).enumerate().zip(mats.chunks_mut(rows_per * side)) {
            let sc = &sc;
            scp.spawn(move || {
                for (k, (hv, mv)) in hc.iter_mut().zip(mc.iter_mut()).enumerate() {
                    let (x, y) = (k % side, ci * rows_per + k / side);
                    let sf = sc.surf(x as f32 + 0.5, y as f32 + 0.5);
                    *hv = sf.h;
                    *mv = (sf.mat, sf.ctl, sf.cov);
                }
            });
        }
    });
    // ---- pass 2: lighting and wear
    let mut out = vec![0u8; n * 4];
    let mut emits = vec![0f32; n];
    let hs = &hgt;
    let ms = &mats;
    let at = |x: i64, y: i64| -> f32 {
        let (x, y) = (x.clamp(0, side as i64 - 1) as usize, y.clamp(0, rows as i64 - 1) as usize);
        hs[y * side + x]
    };
    let lv = {
        let v = [-0.45f32, -0.55, 0.70];
        let m = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / m, v[1] / m, v[2] / m]
    };
    let hv = {
        let v = [lv[0], lv[1], lv[2] + 1.0];
        let m = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / m, v[1] / m, v[2] / m]
    };
    // light elevation slope, for cast shadows
    let tan_el = lv[2] / (lv[0] * lv[0] + lv[1] * lv[1]).sqrt();
    let ldir = {
        let m = (lv[0] * lv[0] + lv[1] * lv[1]).sqrt();
        (lv[0] / m, lv[1] / m)
    };
    std::thread::scope(|scp| {
        for ((ci, oc), ec) in out.chunks_mut(rows_per * side * 4).enumerate().zip(emits.chunks_mut(rows_per * side)) {
            let sc = &sc;
            let at = &at;
            scp.spawn(move || {
                for ((k, px_out), em_out) in oc.chunks_mut(4).enumerate().zip(ec.iter_mut()) {
                    let (x, y) = (k % side, ci * rows_per + k / side);
                    let i = y * side + x;
                    let (mat, ctl, cov) = ms[i];
                    if cov <= 0.0 {
                        continue;
                    }
                    let (xi, yi) = (x as i64, y as i64);
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let h0 = hs[i];
                    let seed = sc.seed;
                    let wear = sc.wear;
                    let mut emit = 0.0f32;
                    let s = sc.s;
                    // micro relief: crinkle paint on the body, smoother on caps
                    let micro = match mat {
                        Mat::Body | Mat::Recess => 0.0016 * s * (fbm(px, py, 3.0, 2, seed ^ 31) - 0.5) + 0.0008 * s * (fbm(px, py, 14.0, 2, seed ^ 32) - 0.5),
                        Mat::Knob | Mat::Cap => 0.0004 * s * (fbm(px, py, 2.5, 2, seed ^ 33) - 0.5),
                        _ => 0.0,
                    };
                    let mic = |xx: f32, yy: f32| match mat {
                        Mat::Body | Mat::Recess => 0.0005 * s * (fbm(xx, yy, 2.0, 2, seed ^ 31) - 0.5) + 0.0005 * s * (fbm(xx, yy, 9.0, 2, seed ^ 32) - 0.5),
                        Mat::Knob | Mat::Cap => 0.0004 * s * (fbm(xx, yy, 2.5, 2, seed ^ 33) - 0.5),
                        _ => 0.0,
                    };
                    let dhx = (at(xi + 1, yi) + mic(px + 1.0, py) - at(xi - 1, yi) - mic(px - 1.0, py)) * 0.5;
                    let dhy = (at(xi, yi + 1) + mic(px, py + 1.0) - at(xi, yi - 1) - mic(px, py - 1.0)) * 0.5;
                    let _ = micro;
                    let nm = (dhx * dhx + dhy * dhy + 1.0).sqrt();
                    let nv = [-dhx / nm, -dhy / nm, 1.0 / nm];
                    // ambient occlusion
                    let r = (0.012 * s).max(3.0);
                    let mut occ = 0.0;
                    for a in 0..8 {
                        let ang = a as f32 * std::f32::consts::TAU / 8.0;
                        let (ox, oy) = ((ang.cos() * r) as i64, (ang.sin() * r) as i64);
                        occ += ((at(xi + ox, yi + oy) - h0) / r).max(0.0).min(1.0);
                    }
                    let ao = 1.0 - (occ / 8.0 * 1.4).min(0.7);
                    // cast shadow toward the bottom-right
                    let mut shadow: f32 = 1.0;
                    for st in 1..=10 {
                        let t = st as f32 * 0.004 * s;
                        let (sx, sy) = (px + ldir.0 * t, py + ldir.1 * t);
                        let hh = at(sx as i64, sy as i64);
                        if hh > h0 + t * tan_el * 0.55 {
                            shadow = shadow.min(0.45 + 0.04 * st as f32);
                        }
                    }
                    let ctl_ref = if ctl >= 0 { Some(&sc.l.controls[ctl as usize]) } else { None };
                    let usage = ctl_ref.map(|c| c.usage).unwrap_or(0.0);
                    let touch = sc.touch(px, py);
                    // ---- albedo, gloss
                    let mut alb;
                    let mut spec = 0.05;
                    let mut expo = 18.0;
                    match mat {
                        Mat::Body | Mat::Recess => {
                            let mott = 1.0 + 0.10 * (fbm(px, py, 0.25 * s, 3, seed) - 0.5) + 0.08 * (hash(x as i32, y as i32, seed ^ 9) - 0.5);
                            alb = [sc.body_rgb[0] * mott, sc.body_rgb[1] * mott, sc.body_rgb[2] * mott];
                            // burnished paint where fingers rest: smoother, lighter, glossier
                            let pol = smooth(0.2, 0.9, touch * wear * (0.55 + 0.6 * fbm(px * 0.5, py * 0.5, 0.02 * s, 3, seed ^ 41) + 0.25 * fbm(px * 0.35, py * 2.2, 0.01 * s, 2, seed ^ 42)));
                            alb = mix(alb, [0.20, 0.205, 0.21], pol * 0.75);
                            spec += 0.35 * pol;
                            expo += 40.0 * pol;
                            // chips to grey primer, then bare aluminium: edges and the most rubbed spots
                            let edge = (sc.outer_sd(px, py) / (0.008 * s)).exp();
                            let v = fbm(px, py, 0.035 * s, 4, seed ^ 3) * 0.55 + (touch * 0.45 + edge * 0.6) * wear;
                            let t1 = 0.92 - 0.18 * wear;
                            let chip = smooth(t1 - 0.012, t1 + 0.012, v);
                            let deep = smooth(t1 + 0.07, t1 + 0.09, v);
                            alb = mix(alb, [0.34, 0.35, 0.33], chip);
                            alb = mix(alb, [0.62, 0.63, 0.64], deep);
                            spec = spec * (1.0 - deep) + 0.45 * deep;
                            expo = expo * (1.0 - deep) + 70.0 * deep;
                            if mat == Mat::Recess {
                                alb = [alb[0] * 0.55, alb[1] * 0.55, alb[2] * 0.55];
                            }
                        }
                        Mat::Cap => {
                            let c = ctl_ref.unwrap();
                            let (px, py) = local(c, px, py);
                            let r = c.rect;
                            let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                            let d = ((px - cx) / (r[2] / 2.0)).abs().max(((py - cy) / (r[3] / 2.0)).abs());
                            alb = if c.shape == CtlShape::Pad { [sc.cap_rgb[0] * 0.7, sc.cap_rgb[1] * 0.7, sc.cap_rgb[2] * 0.7] } else { sc.cap_rgb };
                            {
                                // lighter moulded chamfer around the square face
                                alb = mix(alb, [alb[0] * 1.5, alb[1] * 1.5, alb[2] * 1.5], smooth(0.78, 0.9, d));
                            }
                            // polished where the finger lands, worn to lighter plastic at the rim
                            let pol = smooth(1.0, 0.2, d) * usage * wear;
                            {
                                // hand grime and polish darken the face where the finger lands
                                let g = pol * (0.55 + 0.6 * fbm(px, py, 0.01 * s, 3, seed ^ (ctl as u32 * 13 + 5)));
                                alb = mix(alb, [0.07, 0.072, 0.078], (g * 0.75).min(0.7));
                            }
                            spec = 0.08 + 0.32 * pol;
                            expo = 22.0 + 50.0 * pol;
                            let rim = smooth(0.70, 0.98, d) * (fbm(px, py, 0.006 * s, 3, seed ^ (ctl as u32 * 7 + 1)) - 1.0 + usage * wear * 1.05).max(0.0) * 1.8;
                            alb = mix(alb, [0.24, 0.245, 0.25], (rim * 1.6).min(0.8));
                            // DDI pushbuttons: white index bar across the middle, back-lit at night
                            if sc.ddi && c.shape == CtlShape::Button {
                                let (hx, hy) = (sc.l.hole[0] + sc.l.hole[2] / 2.0, sc.l.hole[1] + sc.l.hole[3] / 2.0);
                                let vert = (cy - hy).abs() > (cx - hx).abs();
                                let (u, v) = ((px - cx) / (r[2] / 2.0), (py - cy) / (r[3] / 2.0));
                                let (across, along) = if vert { (u.abs(), v.abs()) } else { (v.abs(), u.abs()) };
                                let bar = smooth(0.12, 0.08, across) * smooth(0.50, 0.45, along);
                                let fade = 1.0 - smooth(0.35, 0.95, usage * wear * 0.85 + 0.45 * (fbm(px, py, 0.004 * s, 2, seed ^ 53) - 0.5));
                                alb = mix(alb, [0.88, 0.90, 0.86], bar * fade * 0.95);
                                emit = emit.max(bar * fade);
                            }
                            // F-16 OSB and rockers: thin white square outline around the face, back-lit at night
                            if !sc.ddi && matches!(c.shape, CtlShape::Button | CtlShape::Rocker) {
                                let line = smooth(0.705, 0.725, d) * smooth(0.765, 0.745, d);
                                // the finger rubs the outline off on the side it comes from (away from the display)
                                let (hx, hy) = (sc.l.hole[0] + sc.l.hole[2] / 2.0, sc.l.hole[1] + sc.l.hole[3] / 2.0);
                                let (ox, oy) = (cx - hx, cy - hy);
                                let on = ox.hypot(oy).max(1.0);
                                let outer = (((px - cx) * ox + (py - cy) * oy) / on / (r[2].max(r[3]) / 2.0)).clamp(-1.0, 1.0);
                                let fade = 1.0 - smooth(0.35, 0.95, usage * wear * (0.55 + 0.45 * outer) + 0.45 * (fbm(px, py, 0.004 * s, 2, seed ^ 52) - 0.5));
                                alb = mix(alb, [0.82, 0.82, 0.78], line * fade * 0.95);
                                emit = emit.max(line * fade);
                            }
                        }
                        Mat::Knob => {
                            alb = [0.07, 0.07, 0.072];
                            let c = ctl_ref.unwrap();
                            let (cx, cy) = (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0);
                            let d = (px - cx).hypot(py - cy) / (c.rect[2] / 2.0);
                            // knurl tips polished by fingers
                            let ang = (py - cy).atan2(px - cx);
                            let tip = smooth(0.82, 0.95, d) * (0.5 + 0.5 * (ang * 36.0).cos()).powi(3);
                            alb = mix(alb, [0.30, 0.30, 0.31], tip * usage * wear * 0.9);
                            spec = 0.12 + 0.3 * tip * usage * wear;
                            expo = 30.0;
                            // pointer line on the top
                            let pa = if c.id == "MODE" { if sc.night { 0.30f32 } else { -0.55 } } else if c.id == "BRT" { -0.9 } else { -1.8 };
                            let (ux, uy) = (pa.cos(), pa.sin());
                            let along = (px - cx) * ux + (py - cy) * uy;
                            let across = (-(px - cx) * uy + (py - cy) * ux).abs();
                            if along > 0.1 * c.rect[2] / 2.0 && along < 0.72 * c.rect[2] / 2.0 && across < 0.035 * c.rect[2] {
                                alb = [0.80, 0.80, 0.76];
                                emit = 1.0;
                            }
                        }
                        Mat::Sensor => {
                            let (sx, sy) = sc.l.sensors.iter().copied().fold((0.0f32, 0.0f32), |acc, p| if (p.0 - px).hypot(p.1 - py) < (acc.0 - px).hypot(acc.1 - py) { p } else { acc });
                            let d = (px - sx).hypot(py - sy) / (0.016 * s);
                            if d > 0.62 {
                                alb = [0.50, 0.42, 0.18];
                                spec = 0.45;
                                expo = 35.0;
                            } else {
                                alb = [0.05, 0.05, 0.045];
                                spec = 0.6;
                                expo = 60.0;
                            }
                        }
                        Mat::Screw => {
                            alb = [0.20, 0.20, 0.205];
                            spec = 0.35;
                            expo = 40.0;
                        }
                        _ => {
                            alb = [0.0, 0.0, 0.0];
                        }
                    }
                    // legends: white paint, worn by the fingers that pass over them
                    if matches!(mat, Mat::Body | Mat::Cap) {
                        let mut ld = f32::MAX;
                        let mut hw = 1.0;
                        for (sg, w) in &sc.legends {
                            let d = seg_dist(px, py, *sg);
                            if d - w < ld {
                                ld = d - w;
                                hw = *w;
                            }
                        }
                        let _ = hw;
                        // rocker arrows (F-16): engraved-white triangles above and below each rocker
                        if !sc.ddi {
                            for c in &sc.l.controls {
                                if c.shape == CtlShape::Rocker {
                                    let (cx, cy) = (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0);
                                    let r = 0.006 * s;
                                    let r = r * 1.6;
                                    ld = ld.min(tri_sd(px, py, cx, cy - c.rect[3] * 0.30, r, true));
                                    ld = ld.min(tri_sd(px, py, cx, cy + c.rect[3] * 0.30, r, false));
                                }
                            }
                        }
                        let paint = smooth(0.6, -0.6, ld);
                        if paint > 0.0 {
                            let v = fbm(px, py, 0.008 * s, 3, seed ^ 61) * 0.6 + (touch * 0.55 + usage * 0.35) * wear;
                            let keep = 1.0 - smooth(0.62, 0.78, v);
                            let dirt = 0.85 + 0.15 * fbm(px, py, 0.004 * s, 2, seed ^ 62);
                            alb = mix(alb, [0.80 * dirt, 0.80 * dirt, 0.76 * dirt], paint * keep);
                            emit = emit.max(paint * keep);
                        }
                    }
                    // grime in the crevices and fingerprint haze
                    let grime = (1.0 - ao).min(0.6) * (0.5 + wear) * (0.6 + 0.8 * fbm(px, py, 0.01 * s, 3, seed ^ 71));
                    alb = mix(alb, [0.075, 0.065, 0.05], (grime * 0.9).min(0.7));
                    let smudge = (fbm(px, py, 0.012 * s, 4, seed ^ 81) - 0.45).max(0.0) * 2.5 * touch.min(1.2) * wear;
                    spec += 0.10 * smudge;
                    // ---- light
                    let ndl = (nv[0] * lv[0] + nv[1] * lv[1] + nv[2] * lv[2]).max(0.0);
                    let ndh = (nv[0] * hv[0] + nv[1] * hv[1] + nv[2] * hv[2]).max(0.0);
                    let diff = 0.30 * ao + 0.95 * ndl * shadow * ao.sqrt();
                    let sp = spec * ndh.powf(expo) * shadow * 1.6 + 0.02 * smudge;
                    let mut c = [alb[0] * diff + sp, alb[1] * diff + sp, alb[2] * diff + sp * 1.02];
                    // soft room reflection: a faint gradient on glossy areas
                    // glossy surfaces mirror the bright canopy above: brighter toward the top, streaky
                    let sky = 0.55 + 0.45 * (1.0 - py / s) + 0.25 * (fbm(px * 0.3, py * 3.0, 0.05 * s, 2, seed ^ 91) - 0.5);
                    let env = 0.30 * spec * sky * (0.4 + 0.6 * nv[2].powi(4));
                    for v in c.iter_mut() {
                        *v += env;
                    }
                    if sc.night {
                        // dark cabin: a little moonlight, the lit legends glow green
                        for v in c.iter_mut() {
                            *v *= 0.10;
                        }
                        c[0] += 0.22 * emit;
                        c[1] += 0.95 * emit;
                        c[2] += 0.32 * emit;
                    }
                    *em_out = emit * cov;
                    let gam = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 1.15) * 255.0) as u8;
                    px_out[0] = gam(c[0]);
                    px_out[1] = gam(c[1]);
                    px_out[2] = gam(c[2]);
                    px_out[3] = (cov.clamp(0.0, 1.0) * 255.0) as u8;
                }
            });
        }
    });
    // ---- fine scratches on the bezel face, mostly around the busy buttons
    let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ seed as u64);
    if night {
        glow(&mut out, &emits, side, rows, (0.006 * s).max(2.0) as usize);
    }
    let count = (if night { 0.0 } else { 60.0 } * sc.wear) as usize;
    for _ in 0..count {
        let (x0, y0) = (rng.range(0.0, s), rng.range(0.0, rows as f32));
        if sc.touch(x0, y0) * rng.next() < 0.12 {
            continue;
        }
        let ang = rng.range(0.0, std::f32::consts::TAU);
        let ln = rng.range(0.01, 0.05) * s;
        let a = rng.range(0.03, 0.08);
        let steps = ln.ceil() as usize;
        for st in 0..=steps {
            let t = st as f32 / steps as f32;
            let (x, y) = ((x0 + ln * ang.cos() * t) as i64, (y0 + ln * ang.sin() * t) as i64);
            if x < 0 || y < 0 || x >= side as i64 || y >= rows as i64 {
                continue;
            }
            let i = y as usize * side + x as usize;
            if mats[i].0 != Mat::Body {
                continue;
            }
            for k in 0..3 {
                out[i * 4 + k] = (out[i * 4 + k] as f32 + a * 255.0).min(255.0) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezels_have_a_clear_opening_and_twenty_buttons() {
        for kind in [BezelKind::F16Mfd, BezelKind::F18Ddi] {
            let l = layout(kind, 800.0);
            assert_eq!(l.controls.iter().filter(|c| c.shape == CtlShape::Button).count(), 20);
            let px = render(kind, 400, 0.7, 3);
            assert_eq!(px.len(), size(kind, 400).0 * size(kind, 400).1 * 4);
            let a = |x: usize, y: usize| px[(y * 400 + x) * 4 + 3];
            assert_eq!(a(200, 300), 0, "opening is transparent");
            assert_eq!(a(0, 0), 0, "rounded corner is transparent");
            assert_eq!(a(200, 20), 255, "bezel is opaque");
            assert_eq!(px, render(kind, 400, 0.7, 3));
        }
    }
}

#[cfg(test)]
mod dump {
    /// DDM_BEZEL_DUMP=/tmp/bz cargo test --release bezel::dump -- --nocapture
    #[test]
    fn dump_rgba() {
        let Ok(path) = std::env::var("DDM_BEZEL_DUMP") else { return };
        let side: usize = std::env::var("DDM_BEZEL_SIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
        for (name, kind) in [("f16", super::BezelKind::F16Mfd), ("f18", super::BezelKind::F18Ddi)] {
            for (wn, w, night) in [("new", 0.05f32, false), ("worn", 0.85, false), ("night", 0.85, true)] {
                let t = std::time::Instant::now();
                let px = super::render_lit(kind, side, w, 5, night);
                eprintln!("{name} {wn} {side}: {:?}", t.elapsed());
                std::fs::write(format!("{path}_{name}_{wn}_{side}.rgba"), px).unwrap();
            }
        }
    }

    /// DDM_XENEON_DUMP=/tmp/xe cargo test --release bezel::dump::xeneon -- --nocapture
    #[test]
    fn xeneon() {
        let Ok(path) = std::env::var("DDM_XENEON_DUMP") else { return };
        for (name, kind, color) in [("f16", super::BezelKind::F16Mfd, crate::panel::PanelColor::Gull), ("f18", super::BezelKind::F18Ddi, crate::panel::PanelColor::Black)] {
            let st = crate::panel::PanelStyle { color, wear: 0.6, screws: true };
            let bg = crate::panel::render(2560, 720, &[], &st, 9);
            std::fs::write(format!("{path}_{name}_panel.rgba"), bg).unwrap();
            let wpx = if kind == super::BezelKind::F18Ddi { 654 } else { 700 };
            let px = super::render(kind, wpx, 0.75, 5);
            std::fs::write(format!("{path}_{name}_bezel700.rgba"), px).unwrap();
        }
    }
}

// ---------------------------------------------------------------- placement and touch

/// Where the bezel goes for a picture at `img` (x, y, w, h, desktop px): the opening fits the
/// picture's shorter side, centred on it. Returns (x, y, w, h) of the whole bezel.
pub fn outer_for(kind: BezelKind, img: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let l = layout(kind, 1.0);
    let side = img.2.min(img.3);
    let w = side / l.hole[2];
    let h = w * aspect(kind);
    let (cx, cy) = (img.0 + img.2 / 2.0, img.1 + img.3 / 2.0);
    let x = cx - w * (l.hole[0] + l.hole[2] / 2.0);
    let y = cy - w * (l.hole[1] + l.hole[3] / 2.0);
    (x.round(), y.round(), w.round(), h.round())
}

/// The largest picture (x, y, w, h) whose bezel fits inside `mon` (x, y, w, h), keeping the
/// picture's centre where possible.
pub fn fit_picture(kind: BezelKind, img: (f32, f32, f32, f32), mon: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let l = layout(kind, 1.0);
    let (mw, mh) = (mon.2, mon.3);
    // bezel width at most mw, height at most mh
    let bw = mw.min(mh / aspect(kind));
    let side = (bw * l.hole[2]).floor();
    let w = side / l.hole[2];
    let h = w * aspect(kind);
    let (cx, cy) = (img.0 + img.2 / 2.0, img.1 + img.3 / 2.0);
    let mut ox = cx - w * (l.hole[0] + l.hole[2] / 2.0);
    let mut oy = cy - w * (l.hole[1] + l.hole[3] / 2.0);
    ox = ox.clamp(mon.0, mon.0 + mw - w);
    oy = oy.clamp(mon.1, mon.1 + mh - h);
    ((ox + w * l.hole[0]).round(), (oy + w * l.hole[1]).round(), side.round(), side.round())
}

/// What a touch does in DCS, through DCS-BIOS (text lines sent to UDP 127.0.0.1:7778).
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// sent when the finger lands
    pub press: Vec<String>,
    /// sent when it lifts
    pub release: Vec<String>,
    /// sent again every ~100 ms while held (knobs, contrast)
    pub repeat: Option<String>,
    /// sent once after a long hold (2 s): the DDI knob held down goes to OFF
    pub long: Option<String>,
    /// finger drag turns the knob: control name (±3200 per step)
    pub drag: Option<String>,
}

fn act(press: &[String], release: &[String]) -> Action {
    Action { press: press.to_vec(), release: release.to_vec(), repeat: None, long: None, drag: None }
}

/// The control under (x, y) (bezel pixels, bezel `width` px wide) and what touching it does.
/// `left` = left display (MFD_L_…, LEFT_DDI_…), else right.
pub fn touch_action(kind: BezelKind, width: f32, left: bool, x: f32, y: f32) -> Option<(String, Action)> {
    let l = layout(kind, width);
    let s = width;
    for c in &l.controls {
        let (lx, ly) = local(c, x, y);
        let r = c.rect;
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let pad = l.well_gap + 0.004 * s;
        match c.shape {
            CtlShape::Knob => {
                // the knob itself (drag), and a wider band either side (tap: − on the left, + on the right)
                let rr = r[2] / 2.0;
                let inside = (x - cx).hypot(y - cy) <= rr * 1.15;
                let band = (x - cx).abs() <= rr * 3.2 && (y - cy).abs() <= rr * 1.3;
                if !(inside || band) {
                    continue;
                }
                let (pot, off) = match (kind, c.id.as_str()) {
                    (BezelKind::F18Ddi, "OFF/BRT") => (ddi(left, "BRT_CTL"), Some(format!("{} 0", ddi(left, "BRT_SELECT")))),
                    _ => continue,
                };
                let mut a = act(&[], &[]);
                if inside {
                    a.drag = Some(pot);
                } else if x < cx {
                    a.repeat = Some(format!("{pot} -3200"));
                    a.long = off;
                } else {
                    a.repeat = Some(format!("{pot} +3200"));
                }
                return Some((c.id.clone(), a));
            }
            _ => {
                if (lx - cx).abs() > r[2] / 2.0 + pad || (ly - cy).abs() > r[3] / 2.0 + pad {
                    continue;
                }
                let up = ly < cy;
                let a = match (kind, c.shape) {
                    (BezelKind::F16Mfd, CtlShape::Button) => {
                        let n: u32 = c.id.trim_start_matches("OSB ").parse().ok()?;
                        let name = format!("MFD_{}_{n}", if left { "L" } else { "R" });
                        act(&[format!("{name} 1")], &[format!("{name} 0")])
                    }
                    (BezelKind::F16Mfd, CtlShape::Rocker) => {
                        let name = format!("MFD_{}_{}_SW", if left { "L" } else { "R" }, c.id);
                        act(&[format!("{name} {}", if up { 2 } else { 0 })], &[format!("{name} 1")])
                    }
                    (BezelKind::F18Ddi, CtlShape::Button) => {
                        let n: u32 = c.id.trim_start_matches("PB ").parse().ok()?;
                        let name = format!("{}{n:02}", ddi(left, "PB_"));
                        act(&[format!("{name} 1")], &[format!("{name} 0")])
                    }
                    (BezelKind::F18Ddi, CtlShape::Rocker) => match c.id.as_str() {
                        // DAY/NGT rocker → brightness selector (DAY on the upper half, NIGHT on the lower)
                        "DAY/NGT" => act(&[format!("{} {}", ddi(left, "BRT_SELECT"), if up { 2 } else { 1 })], &[]),
                        "CONT" => {
                            let mut a = act(&[], &[]);
                            a.repeat = Some(format!("{} {}3200", ddi(left, "CONT_CTL"), if up { "+" } else { "-" }));
                            a
                        }
                        // GAIN and SYM have no counterpart on the F/A-18C DDI
                        _ => return None,
                    },
                    _ => return None,
                };
                return Some((format!("{}{}", c.id, if c.shape == CtlShape::Rocker { if up { " ▲" } else { " ▼" } } else { "" }), a));
            }
        }
    }
    None
}

fn ddi(left: bool, what: &str) -> String {
    format!("{}_DDI_{what}", if left { "LEFT" } else { "RIGHT" })
}

#[cfg(test)]
mod touch_tests {
    use super::*;

    fn at(kind: BezelKind, id: &str) -> (f32, f32) {
        let l = layout(kind, 1000.0);
        let c = l.controls.iter().find(|c| c.id == id).unwrap();
        (c.rect[0] + c.rect[2] / 2.0, c.rect[1] + c.rect[3] / 2.0)
    }

    #[test]
    fn osb_and_pushbuttons_map_to_dcs_bios() {
        let (x, y) = at(BezelKind::F16Mfd, "OSB 14");
        let (_, a) = touch_action(BezelKind::F16Mfd, 1000.0, true, x, y).unwrap();
        assert_eq!(a.press, vec!["MFD_L_14 1"]);
        assert_eq!(a.release, vec!["MFD_L_14 0"]);
        // OSB 14 is on the bottom row, OSB 1 top-left, OSB 20 left column top
        assert!(y > 900.0);
        let (x1, y1) = at(BezelKind::F16Mfd, "OSB 1");
        assert!(x1 < 400.0 && y1 < 100.0);
        // DDI: MENU = PB 18 in the middle of the bottom row; PB 1 top of the left column
        let (x, y) = at(BezelKind::F18Ddi, "PB 18");
        assert!((x - 500.0).abs() < 2.0 && y > 950.0);
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, false, x, y).unwrap();
        assert_eq!(a.press, vec!["RIGHT_DDI_PB_18 1"]);
        let (x, y) = at(BezelKind::F18Ddi, "PB 1");
        assert!(x < 100.0 && y < 500.0);
        let (x6, y6) = at(BezelKind::F18Ddi, "PB 6");
        assert!(x6 < 400.0 && y6 < 200.0);
        // rockers: upper half up
        let (x, y) = at(BezelKind::F16Mfd, "GAIN");
        let (_, a) = touch_action(BezelKind::F16Mfd, 1000.0, false, x, y - 20.0).unwrap();
        assert_eq!(a.press, vec!["MFD_R_GAIN_SW 2"]);
        assert_eq!(a.release, vec!["MFD_R_GAIN_SW 1"]);
        let (_, a) = touch_action(BezelKind::F16Mfd, 1000.0, false, x, y + 20.0).unwrap();
        assert_eq!(a.press, vec!["MFD_R_GAIN_SW 0"]);
        // display hole: nothing
        assert!(touch_action(BezelKind::F16Mfd, 1000.0, true, 500.0, 500.0).is_none());
        // DDI knob: band left = −, right = +, the knob itself = drag
        let (x, y) = at(BezelKind::F18Ddi, "OFF/BRT");
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, true, x - 80.0, y).unwrap();
        assert_eq!(a.repeat.as_deref(), Some("LEFT_DDI_BRT_CTL -3200"));
        assert_eq!(a.long.as_deref(), Some("LEFT_DDI_BRT_SELECT 0"));
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, true, x + 80.0, y).unwrap();
        assert_eq!(a.repeat.as_deref(), Some("LEFT_DDI_BRT_CTL +3200"));
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, true, x, y).unwrap();
        assert_eq!(a.drag.as_deref(), Some("LEFT_DDI_BRT_CTL"));
        // diagonal DAY/NGT rocker: upper-right half = DAY
        let (x, y) = at(BezelKind::F18Ddi, "DAY/NGT");
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, true, x + 20.0, y - 20.0).unwrap();
        assert_eq!(a.press, vec!["LEFT_DDI_BRT_SELECT 2"]);
        let (_, a) = touch_action(BezelKind::F18Ddi, 1000.0, true, x - 20.0, y + 20.0).unwrap();
        assert_eq!(a.press, vec!["LEFT_DDI_BRT_SELECT 1"]);
    }

    #[test]
    fn bezel_wraps_the_picture_and_fits_a_monitor() {
        // F-16: a 576 px picture gives a 720 px bezel
        let o = outer_for(BezelKind::F16Mfd, (100.0, 72.0, 576.0, 576.0));
        assert_eq!(o, (28.0, 0.0, 720.0, 720.0));
        // too big for a 2560×720 monitor: shrunk until the bezel fits
        let p = fit_picture(BezelKind::F18Ddi, (100.0, 50.0, 700.0, 700.0), (0.0, 0.0, 2560.0, 720.0));
        let o = outer_for(BezelKind::F18Ddi, p);
        assert!(o.3 <= 721.0 && o.1 >= -1.0 && o.0 >= -1.0, "{o:?}");
    }
}
