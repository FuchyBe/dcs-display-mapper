//! Decorative cockpit panel drawn behind DCS on the secondary monitors (option instead of black):
//! painted metal with grain, wear (zinc-chromate primer and bare metal showing through, mostly at
//! the edges and around the fasteners), a plain bezel around each exported display, and Dzus
//! quarter-turn fasteners. Fully procedural and generic: no real aircraft markings.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PanelColor {
    #[default]
    Gull,
    Dark,
    Black,
}

impl PanelColor {
    pub const ALL: [PanelColor; 3] = [PanelColor::Gull, PanelColor::Dark, PanelColor::Black];
    fn rgb(self) -> [f32; 3] {
        match self {
            PanelColor::Gull => [0.40, 0.42, 0.44],
            PanelColor::Dark => [0.20, 0.21, 0.22],
            PanelColor::Black => [0.075, 0.075, 0.08],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelStyle {
    pub color: PanelColor,
    /// 0 = new, 1 = very worn
    pub wear: f32,
    pub screws: bool,
}

impl Default for PanelStyle {
    fn default() -> Self {
        PanelStyle { color: PanelColor::Gull, wear: 0.6, screws: true }
    }
}

// ---------------------------------------------------------------- noise

pub(crate) fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

pub(crate) fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash(xi, yi, seed);
    let b = hash(xi + 1, yi, seed);
    let c = hash(xi, yi + 1, seed);
    let d = hash(xi + 1, yi + 1, seed);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

/// Fractal noise in 0..1; `scale` = size of the largest features in pixels.
pub(crate) fn fbm(x: f32, y: f32, scale: f32, octaves: u32, seed: u32) -> f32 {
    let (mut amp, mut tot, mut sum, mut s) = (1.0, 0.0, 0.0, scale);
    for o in 0..octaves {
        sum += amp * vnoise(x / s, y / s, seed.wrapping_add(o * 101));
        tot += amp;
        amp *= 0.5;
        s = (s * 0.5).max(1.0);
    }
    sum / tot
}

pub(crate) fn smooth(e0: f32, e1: f32, v: f32) -> f32 {
    let t = ((v - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Distance from (px,py) to a rectangle (0 inside).
pub(crate) fn rect_dist(px: f32, py: f32, r: [f32; 4]) -> f32 {
    let dx = (r[0] - px).max(0.0).max(px - (r[0] + r[2]));
    let dy = (r[1] - py).max(0.0).max(py - (r[1] + r[3]));
    (dx * dx + dy * dy).sqrt()
}

/// Signed distance to a rounded rectangle (negative inside).
pub(crate) fn rrect_sd(px: f32, py: f32, r: [f32; 4], rad: f32) -> f32 {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let qx = (px - cx).abs() - (r[2] / 2.0 - rad);
    let qy = (py - cy).abs() - (r[3] / 2.0 - rad);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
}

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / 16_777_216.0
    }
    pub(crate) fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// Bezel width around a display of this size.
pub fn bezel_width(w: f32, h: f32) -> f32 {
    (w.min(h) * 0.07).clamp(16.0, 60.0)
}

/// Fastener positions for a monitor of `w`×`h` with these display holes (monitor coordinates).
pub fn screw_positions(w: f32, h: f32, holes: &[[f32; 4]]) -> Vec<(f32, f32)> {
    let m = 40.0_f32.min(w * 0.04).max(18.0);
    let mut v = vec![(m, m), (w - m, m), (m, h - m), (w - m, h - m), (w / 2.0, m), (w / 2.0, h - m), (m, h / 2.0), (w - m, h / 2.0)];
    for r in holes {
        let b = bezel_width(r[2], r[3]);
        let o = b + 26.0;
        v.extend([(r[0] - o, r[1] - o), (r[0] + r[2] + o, r[1] - o), (r[0] - o, r[1] + r[3] + o), (r[0] + r[2] + o, r[1] + r[3] + o)]);
    }
    // keep those on the monitor, off every bezel, and not on top of another one
    let mut out: Vec<(f32, f32)> = vec![];
    for (x, y) in v {
        let on_screen = x > 18.0 && y > 18.0 && x < w - 18.0 && y < h - 18.0;
        let clear = holes.iter().all(|r| {
            let b = bezel_width(r[2], r[3]);
            rect_dist(x, y, [r[0] - b, r[1] - b, r[2] + 2.0 * b, r[3] + 2.0 * b]) > 22.0
        });
        if on_screen && clear && out.iter().all(|(a, c)| (a - x).hypot(c - y) > 44.0) {
            out.push((x, y));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn pixel(x: usize, y: usize, wf: f32, hf: f32, base: [f32; 3], wear: f32, seed: u32, screws: &[(f32, f32)], bezels: &[([f32; 4], [f32; 4], f32)], bez_rgb: [f32; 3], primer: [f32; 3], metal: [f32; 3]) -> [f32; 3] {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    // ---- painted panel
    let mott = fbm(px, py, 380.0, 3, seed) - 0.5;
    let grain = hash(x as i32, y as i32, seed ^ 0x77) - 0.5;
    let lum = 1.0 + mott * (0.10 + 0.10 * wear) + grain * 0.05;
    let mut c = [base[0] * lum, base[1] * lum, base[2] * lum];

    // where hands and tools go: panel edges, around the bezels, around the fasteners
    let d_edge = px.min(py).min(wf - px).min(hf - py);
    let d_bez = bezels.iter().map(|(o, _, _)| rect_dist(px, py, *o)).fold(f32::MAX, f32::min);
    let mut near = 0.8 * (-d_edge / 30.0).exp() + 0.8 * (-d_bez / 22.0).exp();
    near *= 0.25 + 2.4 * (fbm(px, py, 170.0, 2, seed ^ 11) - 0.35).max(0.0);
    let d_screw = screws.iter().map(|(sx, sy)| (px - sx).hypot(py - sy)).fold(f32::MAX, f32::min);
    if d_screw < 90.0 {
        let ring = (-(d_screw - 15.0).max(0.0) / 11.0).exp() * (0.15 + 1.6 * (fbm(px, py, 22.0, 3, seed ^ 12) - 0.25)).clamp(0.0, 1.6);
        near += ring * (1.2 + 1.0 * wear);
    }
    if wear > 0.01 {
        let v = fbm(px, py, 26.0, 4, seed ^ 3) * 0.55 + near * 0.75;
        let t_chip = 1.08 - 0.25 * wear;
        let t_deep = 1.18 - 0.22 * wear;
        let chip = smooth(t_chip - 0.01, t_chip + 0.01, v);
        let deep = smooth(t_deep - 0.01, t_deep + 0.01, v) * wear;
        // thin dark rim where the top coat breaks
        let rim = smooth(t_chip - 0.05, t_chip - 0.01, v) * (1.0 - chip) * 0.45;
        let a = chip * (0.5 + wear).min(1.0);
        let pm = 0.85 + 0.25 * fbm(px, py, 8.0, 2, seed ^ 6);
        let mm = 0.85 + 0.3 * fbm(px, py, 6.0, 2, seed ^ 4);
        for k in 0..3 {
            c[k] = c[k] * (1.0 - a) + primer[k] * pm * a;
            c[k] = c[k] * (1.0 - deep) + metal[k] * mm * deep;
            c[k] *= 1.0 - rim;
        }
        // grime
        let g = fbm(px, py, 120.0, 3, seed ^ 5) * near.min(2.0) * 0.18 * wear;
        for v in c.iter_mut() {
            *v *= 1.0 - g;
        }
    }
    // light: a little brighter top-left, darker at the very edge
    let light = (1.06 - 0.10 * py / hf - 0.04 * px / wf) * (0.88 + 0.12 * (d_edge / 10.0).min(1.0));
    for v in c.iter_mut() {
        *v *= light;
    }

    // ---- bezels: drop shadow, frame with bevel, inner lip, recess
    for (outer, hole, b) in bezels {
        let sh = rrect_sd(px - 8.0, py - 12.0, *outer, 18.0);
        if sh < 30.0 {
            let s = 0.5 * (1.0 - smooth(-6.0, 28.0, sh));
            for v in c.iter_mut() {
                *v *= 1.0 - s;
            }
        }
        let sd = rrect_sd(px, py, *outer, 18.0);
        if sd <= 0.5 {
            let cov = smooth(0.5, -0.5, sd);
            let mut f = bez_rgb;
            let depth = -sd;
            // bevel on the outer edge
            if depth < 9.0 {
                let k = 1.0 - depth / 9.0;
                let e = [py - outer[1], outer[0] + outer[2] - px, outer[1] + outer[3] - py, px - outer[0]];
                let mut best = 0;
                for j in 1..4 {
                    if e[j] < e[best] {
                        best = j;
                    }
                }
                // light from the top-left: top +, left +, right -, bottom --
                let add = [0.10, -0.10, -0.16, 0.05][best] * k;
                for v in f.iter_mut() {
                    *v = (*v + add).max(0.0);
                }
            }
            let n = 0.96 + 0.06 * fbm(px, py, 40.0, 3, seed ^ 21);
            for v in f.iter_mut() {
                *v *= n;
            }
            // inner lip and glass recess
            let lip = rect_dist(px, py, [hole[0] - 14.0, hole[1] - 14.0, hole[2] + 28.0, hole[3] + 28.0]);
            if lip <= 0.0 {
                f = [f[0] * 0.8, f[1] * 0.8, f[2] * 0.8];
            }
            if rect_dist(px, py, [hole[0] - 6.0, hole[1] - 6.0, hole[2] + 12.0, hole[3] + 12.0]) <= 0.0 {
                f = [0.04, 0.04, 0.045];
            }
            let _ = b;
            for k in 0..3 {
                c[k] = c[k] * (1.0 - cov) + f[k] * cov;
            }
        }
    }
    c
}

/// Render the panel for a monitor of `w`×`h` px. `holes` are the display pictures in monitor
/// coordinates. Returns RGBA bytes.
pub fn render(w: usize, h: usize, holes: &[[f32; 4]], st: &PanelStyle, seed: u32) -> Vec<u8> {
    let wear = st.wear.clamp(0.0, 1.0);
    let base = st.color.rgb();
    let (wf, hf) = (w as f32, h as f32);
    let screws = if st.screws { screw_positions(wf, hf, holes) } else { vec![] };
    let bezels: Vec<([f32; 4], [f32; 4], f32)> = holes
        .iter()
        .map(|r| {
            let b = bezel_width(r[2], r[3]);
            ([r[0] - b, r[1] - b, r[2] + 2.0 * b, r[3] + 2.0 * b], *r, b)
        })
        .collect();
    let bez_rgb = [(base[0] * 0.55).max(0.13), (base[1] * 0.55).max(0.13), (base[2] * 0.55).max(0.135)];
    let primer = [0.62, 0.60, 0.30];
    let metal = [0.60, 0.61, 0.62];
    let mut img = vec![0f32; w * h * 3];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let rows_per = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in img.chunks_mut(rows_per * w * 3).enumerate() {
            let (screws, bezels) = (&screws, &bezels);
            sc.spawn(move || {
                let y_start = ci * rows_per;
                for (ry, row) in chunk.chunks_mut(w * 3).enumerate() {
                    let y = y_start + ry;
                    for x in 0..w {
                        let c = pixel(x, y, wf, hf, base, wear, seed, screws, bezels, bez_rgb, primer, metal);
                        row[x * 3..x * 3 + 3].copy_from_slice(&c);
                    }
                }
            });
        }
    });
    // ---- scratches (and screwdriver slips around the fasteners)
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed as u64);
    let n = (110.0 * wear * (wf * hf) / (1920.0 * 1080.0)) as usize;
    let outers: Vec<[f32; 4]> = bezels.iter().map(|(o, _, _)| *o).collect();
    let line = |img: &mut Vec<f32>, x0: f32, y0: f32, x1: f32, y1: f32, a: f32| {
        let steps = ((x1 - x0).hypot(y1 - y0)).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let (x, y) = ((x0 + (x1 - x0) * t) as i64, (y0 + (y1 - y0) * t) as i64);
            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && outers.iter().all(|o| rect_dist(x as f32, y as f32, *o) > 1.0) {
                let i = (y as usize * w + x as usize) * 3;
                for k in 0..3 {
                    img[i + k] = (img[i + k] + a).min(1.0);
                }
            }
        }
    };
    for _ in 0..n {
        let (x0, y0) = (rng.range(0.0, wf), rng.range(0.0, hf));
        let ang = rng.range(-0.3, 0.9);
        let ln = rng.range(15.0, 120.0);
        let a = rng.range(0.02, 0.06);
        line(&mut img, x0, y0, x0 + ln * ang.cos(), y0 + ln * ang.sin(), a);
    }
    for &(sx, sy) in &screws {
        for _ in 0..(1.0 + 4.0 * wear) as usize {
            let r0 = rng.range(17.0, 34.0);
            let a0 = rng.range(0.0, std::f32::consts::TAU);
            let span = rng.range(0.3, 1.2);
            let mut prev = (sx + r0 * a0.cos(), sy + r0 * a0.sin());
            for k in 1..=8 {
                let a = a0 + span * k as f32 / 8.0;
                let p = (sx + r0 * a.cos(), sy + r0 * a.sin());
                line(&mut img, prev.0, prev.1, p.0, p.1, 0.09);
                prev = p;
            }
        }
    }

    // ---- fasteners
    let r = 15.0_f32;
    for &(sx, sy) in &screws {
        let ang = rng.range(0.0, std::f32::consts::PI);
        let (dx, dy) = (ang.cos() * (r - 3.0), ang.sin() * (r - 3.0));
        let tarn = rng.range(0.0, std::f32::consts::TAU);
        let mut marks: Vec<(f32, f32, f32, f32)> = vec![];
        for side in [-1.0f32, 1.0] {
            let (ox, oy) = (-ang.sin() * 2.6 * side, ang.cos() * 2.6 * side);
            for _ in 0..3 {
                let (mut t0, mut t1) = (rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
                if t0 > t1 {
                    std::mem::swap(&mut t0, &mut t1);
                }
                marks.push((sx + dx * t0 + ox, sy + dy * t0 + oy, sx + dx * t1 + ox, sy + dy * t1 + oy));
            }
        }
        for _ in 0..(2.0 + 4.0 * wear) as usize {
            let (a1, r1, l1, b1) = (rng.range(0.0, 6.3), rng.range(2.0, r - 2.0), rng.range(3.0, 9.0), rng.range(0.0, 6.3));
            let (x1, y1) = (sx + r1 * a1.cos(), sy + r1 * a1.sin());
            marks.push((x1, y1, x1 + l1 * b1.cos(), y1 + l1 * b1.sin()));
        }
        let x0 = (sx - r - 6.0).max(0.0) as usize;
        let y0 = (sy - r - 6.0).max(0.0) as usize;
        let x1 = ((sx + r + 6.0) as usize).min(w - 1);
        let y1 = ((sy + r + 6.0) as usize).min(h - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = (px - sx).hypot(py - sy);
                let i = (y * w + x) * 3;
                if d > r + 4.0 {
                    continue;
                }
                if d > r {
                    // countersink: dark ring
                    let k = smooth(r + 4.0, r + 3.0, d);
                    for c in 0..3 {
                        img[i + c] = img[i + c] * (1.0 - k) + 0.07 * k;
                    }
                    continue;
                }
                // head: domed, lit from the top-left
                let (hx, hy) = ((px - sx) / r, (py - sy) / r);
                let shade = 0.36 + 0.34 * (1.0 - ((hx + 0.35).powi(2) + (hy + 0.35).powi(2)).sqrt()).max(0.0);
                let mut col = [shade, shade, shade * 1.02];
                // tarnished (handled) side
                let a = (py - sy).atan2(px - sx);
                let da = ((a - tarn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
                if da < 1.3 {
                    let k = (1.0 - da / 1.3) * (0.15 + 0.2 * wear);
                    col = [col[0] * (1.0 - k) + 0.27 * k, col[1] * (1.0 - k) + 0.26 * k, col[2] * (1.0 - k) + 0.2 * k];
                }
                // slot
                let t = (((px - sx) * dx + (py - sy) * dy) / (dx * dx + dy * dy)).clamp(-1.0, 1.0);
                let ds = (px - (sx + dx * t)).hypot(py - (sy + dy * t));
                if ds < 2.0 {
                    col = [0.1, 0.1, 0.1];
                }
                // burrs and scratches
                for &(ax, ay, bx, by) in &marks {
                    let (vx, vy) = (bx - ax, by - ay);
                    let l2 = (vx * vx + vy * vy).max(1e-3);
                    let tt = (((px - ax) * vx + (py - ay) * vy) / l2).clamp(0.0, 1.0);
                    if (px - (ax + vx * tt)).hypot(py - (ay + vy * tt)) < 0.6 && ds >= 2.0 {
                        col = [col[0] * 0.4 + 0.42, col[1] * 0.4 + 0.42, col[2] * 0.4 + 0.43];
                    }
                }
                let edge = smooth(r, r - 1.0, d);
                for c in 0..3 {
                    img[i + c] = img[i + c] * (1.0 - edge) + col[c] * edge;
                }
            }
        }
    }

    let mut out = Vec::with_capacity(w * h * 4);
    for p in img.chunks_exact(3) {
        out.extend([(p[0].clamp(0.0, 1.0) * 255.0) as u8, (p[1].clamp(0.0, 1.0) * 255.0) as u8, (p[2].clamp(0.0, 1.0) * 255.0) as u8, 255]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_panel_with_holes_and_screws() {
        let holes = [[170.0, 200.0, 640.0, 640.0], [1110.0, 200.0, 640.0, 640.0]];
        let st = PanelStyle::default();
        let t = std::time::Instant::now();
        let px = render(1920, 1080, &holes, &st, 1);
        assert_eq!(px.len(), 1920 * 1080 * 4);
        // the display hole is dark (DCS draws there), the panel is not
        let at = |x: usize, y: usize| px[(y * 1920 + x) * 4] as u32;
        assert!(at(490, 520) < 20);
        assert!(at(960, 980) > 50);
        // same input, same picture
        assert_eq!(px, render(1920, 1080, &holes, &st, 1));
        let s = screw_positions(1920.0, 1080.0, &holes);
        assert!(s.len() >= 12, "{}", s.len());
        eprintln!("render 1920x1080: {:?}", t.elapsed());
    }

    #[test]
    fn screws_stay_off_the_bezels() {
        let holes = [[0.0, 0.0, 800.0, 800.0]];
        for (x, y) in screw_positions(800.0, 800.0, &holes) {
            assert!(x > 18.0 && y > 18.0 && x < 782.0 && y < 782.0);
        }
        assert!(screw_positions(800.0, 800.0, &holes).is_empty());
    }
}

#[cfg(test)]
mod dump {
    /// DDM_PANEL_DUMP=/tmp/x.ppm cargo test --release panel::dump -- --nocapture
    #[test]
    fn dump_ppm() {
        let Ok(path) = std::env::var("DDM_PANEL_DUMP") else { return };
        let holes = [[170.0, 200.0, 640.0, 640.0], [1110.0, 200.0, 640.0, 640.0]];
        for (i, st) in [
            super::PanelStyle { color: super::PanelColor::Gull, wear: 0.75, screws: true },
            super::PanelStyle { color: super::PanelColor::Black, wear: 0.7, screws: true },
            super::PanelStyle { color: super::PanelColor::Gull, wear: 0.1, screws: true },
        ]
        .iter()
        .enumerate()
        {
            let px = super::render(1920, 1080, &holes, st, 7);
            let mut out = format!("P6 1920 1080 255\n").into_bytes();
            for p in px.chunks_exact(4) {
                out.extend(&p[..3]);
            }
            std::fs::write(format!("{path}.{i}.ppm"), out).unwrap();
        }
    }
}
