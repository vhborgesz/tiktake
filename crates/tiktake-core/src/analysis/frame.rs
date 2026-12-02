//! Per-frame metrics on a small RGB frame.

use serde::{Deserialize, Serialize};

pub const HIST_BINS: usize = 8; // per channel

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FrameMetrics {
    pub t: f64,
    /// mean luma 0..1
    pub brightness: f32,
    /// luma std / 128
    pub contrast: f32,
    /// 0..1 (log-scaled variance of Laplacian)
    pub sharpness: f32,
    /// raw variance of Laplacian (for absolute blur gates)
    pub lap_var: f32,
    /// 0..1
    pub colorfulness: f32,
    /// mean abs luma diff vs previous frame, 0..1 (scaled)
    pub motion: f32,
    /// fraction of pixels clipped to black/white
    pub clipped: f32,
    /// fraction of skin-tone pixels
    pub skin: f32,
    /// Centre (0..1 of width) of the best target-aspect crop window by saliency.
    pub crop_center: f32,
    /// Share of saliency energy inside that best crop window (0..1).
    pub crop_coverage: f32,
    /// Colour histogram distance to previous frame (0..2).
    pub hist_diff: f32,
    pub cut: bool,
    /// Compact colour signature (normalised histogram) for similarity checks.
    pub sig: Vec<f32>,
}

pub struct FrameAnalyzer {
    w: usize,
    h: usize,
    target_aspect: f64,
    prev_y: Vec<f32>,
    prev_hist: Vec<f32>,
    y: Vec<f32>,
    col: Vec<f32>,
}

impl FrameAnalyzer {
    pub fn new(w: usize, h: usize, target_aspect: f64) -> Self {
        Self { w, h, target_aspect, prev_y: vec![], prev_hist: vec![], y: vec![0.0; w * h], col: vec![0.0; w] }
    }

    pub fn process(&mut self, rgb: &[u8], t: f64) -> FrameMetrics {
        let (w, h) = (self.w, self.h);
        let n = (w * h) as f32;
        let mut hist = vec![0f32; HIST_BINS * 3];
        let (mut sum_y, mut sum_y2) = (0f64, 0f64);
        let (mut s_rg, mut s_rg2, mut s_yb, mut s_yb2) = (0f64, 0f64, 0f64, 0f64);
        let mut clipped = 0u32;
        let mut skin_mask = vec![false; w * h];
        let mut skin = 0u32;
        for i in 0..w * h {
            let r = rgb[i * 3] as f32;
            let g = rgb[i * 3 + 1] as f32;
            let b = rgb[i * 3 + 2] as f32;
            let y = 0.299 * r + 0.587 * g + 0.114 * b;
            self.y[i] = y;
            sum_y += y as f64;
            sum_y2 += (y * y) as f64;
            if !(5.0..=250.0).contains(&y) {
                clipped += 1;
            }
            let rg = (r - g) as f64;
            let yb = (0.5 * (r + g) - b) as f64;
            s_rg += rg;
            s_rg2 += rg * rg;
            s_yb += yb;
            s_yb2 += yb * yb;
            let bins = HIST_BINS as f32 / 256.0;
            hist[(r * bins) as usize] += 1.0;
            hist[HIST_BINS + (g * bins) as usize] += 1.0;
            hist[2 * HIST_BINS + (b * bins) as usize] += 1.0;
            let cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b;
            let cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b;
            if (77.0..=127.0).contains(&cb) && (137.0..=173.0).contains(&cr) && y > 45.0 && r > g && r > b {
                skin_mask[i] = true;
                skin += 1;
            }
        }
        for v in hist.iter_mut() {
            *v /= n;
        }
        let mean_y = sum_y / n as f64;
        let var_y = (sum_y2 / n as f64 - mean_y * mean_y).max(0.0);
        let nn = n as f64;
        let (m_rg, m_yb) = (s_rg / nn, s_yb / nn);
        let sd_rg = (s_rg2 / nn - m_rg * m_rg).max(0.0).sqrt();
        let sd_yb = (s_yb2 / nn - m_yb * m_yb).max(0.0).sqrt();
        let colorfulness = ((sd_rg * sd_rg + sd_yb * sd_yb).sqrt() + 0.3 * (m_rg * m_rg + m_yb * m_yb).sqrt()) / 110.0;

        // Laplacian variance, edges, motion & column saliency.
        let has_prev = self.prev_y.len() == self.y.len();
        let (mut lap_s, mut lap_s2, mut lap_n) = (0f64, 0f64, 0f64);
        let mut motion_sum = 0f64;
        for c in self.col.iter_mut() {
            *c = 0.0;
        }
        for yy in 1..h - 1 {
            for xx in 1..w - 1 {
                let i = yy * w + xx;
                let c = self.y[i];
                let l = 4.0 * c - self.y[i - 1] - self.y[i + 1] - self.y[i - w] - self.y[i + w];
                lap_s += l as f64;
                lap_s2 += (l * l) as f64;
                lap_n += 1.0;
                let edge = (self.y[i + 1] - self.y[i - 1]).abs() + (self.y[i + w] - self.y[i - w]).abs();
                let d = if has_prev { (c - self.prev_y[i]).abs() } else { 0.0 };
                motion_sum += d as f64;
                // Saliency: moving pixels, structure, and skin (faces / bodies) weigh most.
                let mut e = 0.6 * d + 0.15 * edge;
                if skin_mask[i] {
                    e += 30.0;
                }
                // Mild centre bias in the vertical direction (subjects rarely sit at the very top/bottom).
                let vy = 1.0 - ((yy as f32 / h as f32) - 0.45).abs();
                self.col[xx] += e * vy;
            }
        }
        let lap_mean = lap_s / lap_n.max(1.0);
        let lap_var = (lap_s2 / lap_n.max(1.0) - lap_mean * lap_mean).max(0.0);
        let sharpness = ((lap_var + 1.0).log10() / 3.3).clamp(0.0, 1.0);
        let motion = if has_prev { ((motion_sum / lap_n.max(1.0)) / 255.0 * 9.0).clamp(0.0, 1.0) } else { 0.0 };

        // Best crop window over the column profile.
        let frac = ((h as f64 * self.target_aspect) / w as f64).clamp(0.05, 1.0);
        let cw = ((w as f64 * frac).round() as usize).clamp(1, w);
        let total: f32 = self.col.iter().sum::<f32>().max(1e-3);
        let (mut best, mut best_x) = (f32::MIN, 0usize);
        let mut acc: f32 = self.col[..cw].iter().sum();
        for x0 in 0..=(w - cw) {
            if x0 > 0 {
                acc += self.col[x0 + cw - 1] - self.col[x0 - 1];
            }
            // tiny centre preference to break ties
            let center_pen = ((x0 as f32 + cw as f32 / 2.0) / w as f32 - 0.5).abs() * 0.02 * total;
            let v = acc - center_pen;
            if v > best {
                best = v;
                best_x = x0;
            }
        }
        let in_win: f32 = self.col[best_x..best_x + cw].iter().sum();
        // Centre the window on the saliency centroid inside it (keeps the subject
        // in the middle of the frame instead of at the window's edge).
        let centroid = if in_win > 1e-3 {
            self.col[best_x..best_x + cw].iter().enumerate().map(|(i, e)| (best_x + i) as f32 * e).sum::<f32>() / in_win
        } else {
            best_x as f32 + cw as f32 / 2.0
        };
        let half = cw as f32 / 2.0;
        let crop_center = centroid.clamp(half, w as f32 - half) / w as f32;
        let crop_coverage = if frac >= 0.999 { 1.0 } else { (in_win / total).clamp(0.0, 1.0) };

        let hist_diff = if self.prev_hist.len() == hist.len() { hist.iter().zip(&self.prev_hist).map(|(a, b)| (a - b).abs()).sum::<f32>() / 3.0 * 2.0 } else { 0.0 };
        std::mem::swap(&mut self.prev_y, &mut self.y);
        if self.y.len() != w * h {
            self.y = vec![0.0; w * h];
        }
        self.prev_hist = hist.clone();

        FrameMetrics {
            t,
            brightness: (mean_y / 255.0) as f32,
            contrast: ((var_y.sqrt()) / 128.0).min(1.0) as f32,
            sharpness: sharpness as f32,
            lap_var: lap_var as f32,
            colorfulness: colorfulness.clamp(0.0, 1.0) as f32,
            motion: motion as f32,
            clipped: clipped as f32 / n,
            skin: skin as f32 / n,
            crop_center,
            crop_coverage,
            hist_diff,
            cut: false,
            sig: hist,
        }
    }
}

/// Mark scene cuts with an adaptive threshold on histogram distance.
/// Motion on cut frames is reset (a cut is not "movement").
pub fn detect_cuts(frames: &mut [FrameMetrics]) -> Vec<f64> {
    let n = frames.len();
    let mut cuts = Vec::new();
    for i in 1..n {
        let d = frames[i].hist_diff;
        let lo = i.saturating_sub(4);
        let hi = (i + 5).min(n);
        let mut neigh: Vec<f32> = (lo..hi).filter(|&j| j != i).map(|j| frames[j].hist_diff).collect();
        neigh.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = neigh.get(neigh.len() / 2).copied().unwrap_or(0.0);
        let last_cut = cuts.last().copied().unwrap_or(-10.0);
        if d > 0.30 && d > 3.0 * med + 0.05 && frames[i].t - last_cut > 0.5 {
            frames[i].cut = true;
            frames[i].motion = frames.get(i + 1).map(|f| f.motion).unwrap_or(0.0);
            cuts.push(frames[i].t);
        }
    }
    cuts
}

pub fn similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    // Histogram intersection averaged over channels (0..1)
    a.iter().zip(b).map(|(x, y)| x.min(*y)).sum::<f32>() / 3.0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&f(x, y));
            }
        }
        v
    }
    #[test]
    fn flat_vs_detailed() {
        let (w, h) = (64, 36);
        let mut a = FrameAnalyzer::new(w, h, 9.0 / 16.0);
        let flat = a.process(&frame(w, h, |_, _| [120, 120, 120]), 0.0);
        let detail = a.process(&frame(w, h, |x, y| if (x / 2 + y / 2) % 2 == 0 { [250, 250, 250] } else { [10, 10, 10] }), 0.25);
        assert!(detail.sharpness > flat.sharpness + 0.3);
        assert!(detail.motion > 0.3);
        assert!(detail.hist_diff > 0.5);
    }
    #[test]
    fn tracks_skin_on_right() {
        let (w, h) = (128, 72);
        let mut a = FrameAnalyzer::new(w, h, 9.0 / 16.0);
        let img = frame(w, h, |x, _| if x > 96 && x < 120 { [200, 140, 110] } else { [20, 30, 60] });
        let m = a.process(&img, 0.0);
        assert!(m.skin > 0.1);
        assert!(m.crop_center > 0.78, "center {}", m.crop_center);
        assert!(m.crop_coverage > 0.8);
    }
}
