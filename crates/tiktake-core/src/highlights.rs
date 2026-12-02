//! Highlight Generator: scores candidate windows, snaps boundaries to scene
//! cuts and audio valleys, and selects a diverse set of the best moments.
//! Never pads the result with weak cuts: windows below the absolute quality
//! threshold are discarded even if fewer than `count` remain.

use crate::analysis::frame::{similarity, FrameMetrics};
use crate::analysis::VideoAnalysis;
use crate::models::{VisualStyle, WindowMetrics};

/// Minimum window score (0..1) for a take to be delivered.
pub const MIN_SCORE: f32 = 0.40;

#[derive(Debug, Clone)]
pub struct Candidate {
    pub source: usize,
    pub start: f64,
    pub end: f64,
    pub metrics: WindowMetrics,
    pub sig: Vec<f32>,
    pub tags: Vec<String>,
    pub rejected: Option<String>,
}

pub fn frame_usable(f: &FrameMetrics) -> bool {
    f.lap_var > 12.0 && f.brightness > 0.06 && f.brightness < 0.94 && f.contrast > 0.06 && f.clipped < 0.6
}

pub fn exposure(f: &FrameMetrics, style: VisualStyle) -> f32 {
    let center = if style == VisualStyle::Dark { 0.32 } else { 0.45 };
    (1.0 - (f.brightness - center).abs() * 2.2 - f.clipped * 1.5).clamp(0.0, 1.0)
}

/// Motion utility: some movement is good, shaky chaos is not.
fn motion_utility(m: f32) -> f32 {
    if m < 0.03 {
        m / 0.03 * 0.25
    } else if m < 0.45 {
        0.25 + 0.75 * ((m - 0.03) / 0.42)
    } else if m < 0.8 {
        1.0
    } else {
        (1.0 - (m - 0.8) * 1.5).max(0.6)
    }
}

pub fn presence(f: &FrameMetrics) -> f32 {
    (f.skin * 7.0).clamp(0.0, 1.0)
}

pub fn frame_score(f: &FrameMetrics, audio: f32, has_audio: bool, style: VisualStyle) -> f32 {
    if !frame_usable(f) {
        return 0.0;
    }
    let (mut wm, mut ws, mut we, mut wc, mut wp, mut wa) = (0.28, 0.20, 0.14, 0.10, 0.18, 0.10);
    match style {
        VisualStyle::Energetic => {
            wm = 0.38;
            wa = 0.16;
            ws = 0.16;
            wp = 0.12;
            we = 0.10;
            wc = 0.08;
        }
        VisualStyle::Cinematic => {
            wm = 0.18;
            ws = 0.26;
            we = 0.18;
            wc = 0.16;
            wp = 0.14;
            wa = 0.08;
        }
        VisualStyle::Closeups => {
            wp = 0.36;
            wm = 0.20;
            ws = 0.18;
            we = 0.12;
            wc = 0.08;
            wa = 0.06;
        }
        _ => {}
    }
    if !has_audio {
        // redistribute audio weight
        wm += wa / 2.0;
        ws += wa / 2.0;
        wa = 0.0;
    }
    let mut s = wm * motion_utility(f.motion) + ws * f.sharpness + we * exposure(f, style) + wc * f.colorfulness.min(1.0) + wp * presence(f) + wa * audio;
    if style == VisualStyle::Dark && f.brightness > 0.6 {
        s *= 0.8;
    }
    s.clamp(0.0, 1.0)
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f32 * p).round() as usize]
}

fn res_factor(h: u32) -> f32 {
    match h {
        h if h >= 1080 => 1.0,
        h if h >= 720 => 0.88,
        h if h >= 480 => 0.68,
        h if h >= 360 => 0.52,
        _ => 0.35,
    }
}

/// Evaluate one window. Returns metrics + rejection reason.
pub fn evaluate(a: &VideoAnalysis, start: f64, end: f64, style: VisualStyle) -> (WindowMetrics, Option<String>, Vec<f32>) {
    let fr = a.frames_in(start, end);
    let mut m = WindowMetrics::default();
    if fr.len() < 4 {
        return (m, Some(crate::i18n::t("too few frames", "poucos frames").into()), vec![]);
    }
    let has_audio = !a.audio.is_empty();
    let n = fr.len() as f32;
    let scores: Vec<f32> = fr.iter().map(|f| frame_score(f, a.audio_at(f.t), has_audio, style)).collect();
    let usable = fr.iter().filter(|f| frame_usable(f)).count() as f32 / n;
    let static_frac = fr.iter().filter(|f| f.motion < 0.015 && !f.cut).count() as f32 / n;
    let mean = scores.iter().sum::<f32>() / n;
    let p20 = percentile(&mut scores.clone(), 0.2);
    let hook_n = ((3.0 * a.fps) as usize).clamp(1, fr.len());
    let hook_frames = &fr[..hook_n];
    let hook_score = scores[..hook_n].iter().sum::<f32>() / hook_n as f32;
    let hook_motion = hook_frames.iter().map(|f| motion_utility(f.motion)).sum::<f32>() / hook_n as f32;
    let first_n = (a.fps as usize).clamp(1, fr.len());
    let first = scores[..first_n].iter().sum::<f32>() / first_n as f32;
    let cuts = fr.iter().skip(1).filter(|f| f.cut).count() as f32;
    let dur = (end - start) as f32;
    let cut_rate = cuts / dur;
    let rhythm = if cut_rate == 0.0 {
        0.62
    } else if cut_rate <= 1.0 {
        0.8 + 0.2 * (cut_rate / 1.0).min(1.0)
    } else {
        (1.0 - (cut_rate - 1.0) * 0.5).max(0.3)
    };
    let needs_crop = (a.info.display_width as f64 / a.info.display_height.max(1) as f64) > a.target_aspect + 0.05;
    let vfit = if needs_crop { fr.iter().map(|f| f.crop_coverage).sum::<f32>() / n } else { 1.0 };
    let sharp = fr.iter().map(|f| f.sharpness).sum::<f32>() / n;
    let expo = fr.iter().map(|f| exposure(f, style)).sum::<f32>() / n;
    let quality = (0.45 * sharp + 0.30 * expo + 0.25 * res_factor(a.info.display_height.min(a.info.display_width))).clamp(0.0, 1.0);
    // Window consistency: penalise dead stretches (lowest 20%).
    let consistency = if mean > 0.0 { (p20 / mean).clamp(0.0, 1.0) } else { 0.0 };
    let hook = (0.65 * hook_score + 0.35 * hook_motion).clamp(0.0, 1.0);
    let mut score = 0.44 * mean + 0.14 * p20 + 0.20 * hook + 0.10 * rhythm + 0.12 * vfit;
    score *= 0.72 + 0.28 * quality;
    if first < 0.6 * mean {
        score *= 0.9; // weak opening frame
    }
    m.motion = fr.iter().map(|f| f.motion).sum::<f32>() / n;
    m.sharpness = sharp;
    m.exposure = expo;
    m.brightness = fr.iter().map(|f| f.brightness).sum::<f32>() / n;
    m.colorfulness = fr.iter().map(|f| f.colorfulness).sum::<f32>() / n;
    m.presence = fr.iter().map(presence).sum::<f32>() / n;
    m.audio_energy = a.audio_mean(start, end);
    m.hook = hook;
    m.cut_rate = cut_rate;
    m.consistency = consistency;
    m.vertical_fit = vfit;
    m.quality = quality;
    m.score = score.clamp(0.0, 1.0);
    // Colour signature of the window (for diversity)
    let mut sig = vec![0f32; fr[0].sig.len()];
    for f in fr {
        for (s, v) in sig.iter_mut().zip(&f.sig) {
            *s += v / n;
        }
    }
    let reject = if usable < 0.8 {
        Some(tr!("blurry/dark/washed-out frames ({:.0}% usable)", "frames borrados/escuros/estourados ({:.0}% aproveitáveis)", usable * 100.0))
    } else if static_frac > 0.65 {
        Some(crate::i18n::t("too static", "estático demais").into())
    } else if m.score < MIN_SCORE {
        Some(tr!("score {:.2} below threshold", "score {:.2} abaixo do limite", m.score))
    } else {
        None
    };
    (m, reject, sig)
}

pub fn tags_for(m: &WindowMetrics) -> Vec<String> {
    let mut t = Vec::new();
    if m.presence > 0.45 {
        t.push("close-up".into());
    } else if m.presence > 0.2 {
        t.push("artist visible".into());
    }
    if m.motion > 0.35 {
        t.push("high energy".into());
    } else if m.motion < 0.08 {
        t.push("calm".into());
    }
    if m.brightness < 0.28 {
        t.push("dark".into());
    }
    if m.colorfulness > 0.45 {
        t.push("colorful".into());
    }
    if m.cut_rate == 0.0 {
        t.push("one take".into());
    } else if m.cut_rate > 0.7 {
        t.push("fast cuts".into());
    }
    if m.audio_energy > 0.75 {
        t.push("loud moment".into());
    }
    t
}

fn nearest_cut(cuts: &[f64], t: f64, radius: f64) -> Option<f64> {
    cuts.iter().copied().filter(|c| (c - t).abs() <= radius).min_by(|a, b| (a - t).abs().partial_cmp(&(b - t).abs()).unwrap())
}

/// Move a boundary off fragments: never start just before a cut or end just after one.
fn snap_boundaries(a: &VideoAnalysis, mut s: f64, mut e: f64, min_d: f64, max_d: f64) -> (f64, f64) {
    let dur = a.duration();
    // Start: if a cut is within the next 0.7 s, start on the cut instead (avoid flash frames).
    if let Some(c) = a.cuts.iter().copied().find(|c| *c > s && *c - s < 0.7) {
        s = c + 0.02;
    }
    // End: if a cut happened within the last 0.7 s, end before it.
    if let Some(c) = a.cuts.iter().copied().rev().find(|c| *c < e && e - *c < 0.7) {
        if c - s >= min_d {
            e = c - 0.04;
        }
    }
    // End on an audio valley (avoid cutting words / notes mid-way), ±0.75 s.
    if !a.audio.is_empty() && nearest_cut(&a.cuts, e, 0.3).is_none() {
        let mut best = (e, f32::MAX);
        let mut t = e - 0.75;
        while t <= e + 0.75 {
            if t - s >= min_d && t - s <= max_d && t < dur {
                let v = a.audio_at(t);
                if v < best.1 - 0.02 {
                    best = (t, v);
                }
            }
            t += a.audio_step;
        }
        e = best.0;
    }
    (s.max(0.0), e.min(dur))
}

/// Generate and score candidate windows for one analysed video.
pub fn candidates(a: &VideoAnalysis, source: usize, min_d: f64, max_d: f64, style: VisualStyle) -> Vec<Candidate> {
    let dur = a.duration();
    let mut out = Vec::new();
    if dur < min_d {
        return out;
    }
    // Starts: every scene cut + a 1 s grid.
    let mut starts: Vec<f64> = a.cuts.iter().map(|c| c + 0.02).collect();
    let mut t = 0.0;
    while t + min_d <= dur {
        starts.push(t);
        t += 1.0;
    }
    starts.sort_by(|x, y| x.partial_cmp(y).unwrap());
    starts.dedup_by(|x, y| (*x - *y).abs() < 0.3);
    let span = max_d - min_d;
    let steps = if span <= 0.0 { 1 } else { ((span / 3.0).ceil() as usize).max(1) };
    for &s0 in &starts {
        let mut ends: Vec<f64> = (0..=steps).map(|k| s0 + min_d + span * k as f64 / steps as f64).collect();
        // Natural ends: just before a cut inside the allowed range.
        ends.extend(a.cuts.iter().filter(|c| **c - s0 >= min_d && **c - s0 <= max_d).map(|c| c - 0.04));
        for e0 in ends {
            if e0 > dur {
                continue;
            }
            let (s, e) = snap_boundaries(a, s0, e0, min_d, max_d);
            let d = e - s;
            if d < min_d - 0.05 || d > max_d + 0.05 {
                continue;
            }
            let (m, rej, sig) = evaluate(a, s, e, style);
            let tags = tags_for(&m);
            out.push(Candidate { source, start: s, end: e, metrics: m, sig, tags, rejected: rej });
        }
    }
    out
}

/// Greedy diverse selection across all sources.
pub fn select(mut cands: Vec<Candidate>, count: usize) -> Vec<Candidate> {
    cands.retain(|c| c.rejected.is_none());
    cands.sort_by(|a, b| b.metrics.score.partial_cmp(&a.metrics.score).unwrap());
    // Keep the search bounded.
    cands.truncate(4000);
    let mut chosen: Vec<Candidate> = Vec::new();
    while chosen.len() < count {
        let mut best: Option<(usize, f32)> = None;
        for (i, c) in cands.iter().enumerate() {
            let same_src = chosen.iter().filter(|x| x.source == c.source).count();
            let overlaps = chosen.iter().any(|x| x.source == c.source && c.start < x.end + 2.0 && x.start < c.end + 2.0);
            if overlaps {
                continue;
            }
            let max_sim = chosen.iter().map(|x| similarity(&x.sig, &c.sig)).fold(0.0f32, f32::max);
            if max_sim > 0.93 {
                continue; // visually the same scene
            }
            let eff = c.metrics.score * 0.93f32.powi(same_src as i32) * (1.0 - 0.5 * (max_sim - 0.75).max(0.0));
            if eff < MIN_SCORE {
                continue;
            }
            if best.map(|(_, b)| eff > b).unwrap_or(true) {
                best = Some((i, eff));
            }
        }
        match best {
            Some((i, _)) => chosen.push(cands.swap_remove(i)),
            None => break,
        }
    }
    chosen
}
