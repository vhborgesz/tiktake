//! Music Matcher: local library analysis (BPM, energy, brightness, bass,
//! dynamics, onset density, impact points) + heuristic categories, and
//! matching against a highlight's visual profile.
//!
//! Categories are heuristics derived from measurable features — they are
//! labelled as estimates in the UI. Nothing here claims a song is "viral".

use crate::ffmpeg::{self, s, Cancel};
use crate::models::{MusicRecommendation, MusicTrack, VisualStyle, WindowMetrics};
use anyhow::{bail, Result};
use rustfft::{num_complex::Complex, FftPlanner};
use std::path::Path;

pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma", "aiff", "aif"];
pub const CATEGORIES: &[&str] = &["Dark Trap", "Rage", "Melodic Rap", "Aggressive", "Atmospheric", "Nostalgic", "Electronic", "Experimental"];

const SR: usize = 11025;
const WIN: usize = 1024;
const HOP: usize = 256;
const MAX_SECONDS: usize = 420;

pub fn is_audio_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str())).unwrap_or(false)
}

fn decode(path: &Path, cancel: &Cancel) -> Result<Vec<f32>> {
    let args = vec![s("-i"), path.to_string_lossy().into(), s("-vn"), s("-ac"), s("1"), s("-ar"), SR.to_string(), s("-t"), MAX_SECONDS.to_string(), s("-f"), s("f32le"), s("pipe:1")];
    let mut samples = Vec::with_capacity(SR * 200);
    ffmpeg::stream_raw(&args, 4096 * 4, cancel, |buf| {
        for c in buf.chunks_exact(4) {
            samples.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        }
        true
    })?;
    Ok(samples)
}

fn pct(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut x = v.to_vec();
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    x[((x.len() - 1) as f32 * p) as usize]
}

pub struct Features {
    pub bpm: Option<f32>,
    pub bpm_confidence: f32,
    pub energy: f32,
    pub brightness: f32,
    pub bass: f32,
    pub dynamics: f32,
    pub onset_density: f32,
    pub periodicity: f32,
    pub impact_points: Vec<f64>,
}

pub fn features(samples: &[f32]) -> Result<Features> {
    if samples.len() < SR * 3 {
        bail!(crate::i18n::t("audio too short to analyse", "áudio curto demais para analisar"));
    }
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(WIN);
    let hann: Vec<f32> = (0..WIN).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WIN as f32).cos()).collect();
    let nframes = (samples.len() - WIN) / HOP;
    let bin_hz = SR as f32 / WIN as f32;
    let bass_bin = (150.0 / bin_hz) as usize;
    let mut prev_mag = vec![0f32; WIN / 2];
    let mut flux = Vec::with_capacity(nframes);
    let mut rms_db = Vec::with_capacity(nframes);
    let (mut cent_sum, mut cent_w) = (0f64, 0f64);
    let (mut bass_e, mut tot_e) = (0f64, 0f64);
    let mut buf = vec![Complex::new(0f32, 0f32); WIN];
    for f in 0..nframes {
        let seg = &samples[f * HOP..f * HOP + WIN];
        let mut acc = 0f32;
        for i in 0..WIN {
            buf[i] = Complex::new(seg[i] * hann[i], 0.0);
            acc += seg[i] * seg[i];
        }
        let rms = (acc / WIN as f32).sqrt();
        rms_db.push(20.0 * (rms + 1e-9).log10());
        fft.process(&mut buf);
        let mut fl = 0f32;
        let (mut num, mut den) = (0f64, 0f64);
        for k in 1..WIN / 2 {
            let m = buf[k].norm();
            let lm = (1.0 + 100.0 * m).ln();
            let d = lm - prev_mag[k];
            if d > 0.0 {
                fl += d;
            }
            prev_mag[k] = lm;
            let p = (m * m) as f64;
            num += k as f64 * bin_hz as f64 * p;
            den += p;
            if k <= bass_bin {
                bass_e += p;
            }
            tot_e += p;
        }
        if den > 1e-9 && rms > 0.005 {
            cent_sum += num / den * rms as f64;
            cent_w += rms as f64;
        }
        flux.push(fl);
    }
    let fps = SR as f32 / HOP as f32; // onset frames per second (~21.5)
    // Normalise onset envelope
    let mean = flux.iter().sum::<f32>() / flux.len() as f32;
    // How much the spectral flux actually varies: ~0 for drones/steady tones, large for percussive music.
    let flux_cv = (flux.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / flux.len() as f32).sqrt() / mean.max(1e-6);
    let env: Vec<f32> = flux.iter().map(|v| (v - mean).max(0.0)).collect();
    // Onset density: local peaks above mean + 1 std
    let sd = (env.iter().map(|v| v * v).sum::<f32>() / env.len() as f32).sqrt();
    let mut peaks = 0;
    for i in 1..env.len().saturating_sub(1) {
        if env[i] > sd * 1.0 && env[i] >= env[i - 1] && env[i] > env[i + 1] {
            peaks += 1;
        }
    }
    let seconds = samples.len() as f32 / SR as f32;
    let onset_density = ((peaks as f32 / seconds) / 6.0).clamp(0.0, 1.0);

    // Tempo: autocorrelation of the (smoothed) onset envelope, evaluated at
    // fractional lags. A beat candidate L is rewarded when L/2 also correlates
    // (subdivisions) — this resolves the classic 2:3 / dotted-note confusion.
    let sm: Vec<f32> = (0..env.len())
        .map(|i| 0.5 * env[i] + 0.25 * env[i.saturating_sub(1)] + 0.25 * env[(i + 1).min(env.len() - 1)])
        .collect();
    let n = sm.len().min((fps * 120.0) as usize); // first 2 minutes is plenty
    let e = &sm[..n];
    let ac0: f32 = e.iter().map(|v| v * v).sum::<f32>().max(1e-9);
    let max_lag = ((fps * 60.0 / 30.0) as usize + 2).min(n.saturating_sub(2));
    let acs: Vec<f32> = (0..=max_lag + 1).map(|lag| if lag == 0 { 1.0 } else { e.iter().zip(&e[lag..]).map(|(a, b)| a * b).sum::<f32>() / ac0 }).collect();
    let acf = |l: f32| -> f32 {
        let i = l.floor() as usize;
        if i + 1 >= acs.len() {
            return 0.0;
        }
        let fr = l - i as f32;
        acs[i] * (1.0 - fr) + acs[i + 1] * fr
    };
    let (mut best_l, mut best) = (0f32, 0f32);
    let (lo, hi) = (fps * 60.0 / 200.0, fps * 60.0 / 60.0);
    let mut l = lo;
    while l <= hi.min(max_lag as f32) {
        let bpm = 60.0 * fps / l;
        let prior = (-0.5 * ((bpm / 120.0).log2() / 1.0).powi(2)).exp();
        // Metrical consistency: the beat period L should also correlate at 2L (bars) and, more
        // weakly, at L/2 (subdivisions; this rejects 2:3 dotted-rhythm confusions).
        let v = (acf(l) + 0.5 * acf(2.0 * l) + 0.25 * acf(l / 2.0)) * prior;
        if v > best {
            best = v;
            best_l = l;
        }
        l += 0.02;
    }
    // Weak periodicity (pads, drones, free-time intros) → no tempo rather than a guess.
    let (bpm, conf) = if best_l > 0.0 && acf(best_l) >= 0.25 && flux_cv >= 0.8 {
        // A pulse at T also correlates at 2T, so T/2 can win on the prior alone. If the
        // half period correlates almost as strongly, the faster pulse is the real one.
        while 60.0 * fps / (best_l / 2.0) <= 180.0 && acf(best_l / 2.0) >= 0.7 * acf(best_l) {
            best_l /= 2.0;
        }
        let bpm = 60.0 * fps / best_l;
        (Some((bpm * 10.0).round() / 10.0), acf(best_l).clamp(0.0, 1.0))
    } else {
        (None, 0.0)
    };

    let loud: Vec<f32> = rms_db.iter().copied().filter(|v| *v > -60.0).collect();
    let mean_db = if loud.is_empty() { -60.0 } else { loud.iter().sum::<f32>() / loud.len() as f32 };
    let energy = (((mean_db + 38.0) / 30.0).clamp(0.0, 1.0) * 0.7 + onset_density * 0.3).clamp(0.0, 1.0);
    let dynamics = ((pct(&loud, 0.95) - pct(&loud, 0.10)) / 30.0).clamp(0.0, 1.0);
    let brightness = if cent_w > 0.0 { ((cent_sum / cent_w) as f32 / 2600.0).clamp(0.0, 1.0) } else { 0.0 };
    let bass = if tot_e > 0.0 { ((bass_e / tot_e) as f32 * 2.0).clamp(0.0, 1.0) } else { 0.0 };

    // Impact points: biggest rises of 1-second smoothed loudness, ≥ 8 s apart.
    let win = fps as usize;
    let smooth: Vec<f32> = (0..rms_db.len()).map(|i| {
        let a = i.saturating_sub(win / 2);
        let b = (i + win / 2).min(rms_db.len());
        rms_db[a..b].iter().sum::<f32>() / (b - a).max(1) as f32
    }).collect();
    let mut rises: Vec<(usize, f32)> = (win..smooth.len()).map(|i| (i, smooth[i] - smooth[i - win])).filter(|(_, d)| *d > 3.0).collect();
    rises.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let mut impacts: Vec<f64> = Vec::new();
    for (i, _) in rises {
        let t = (i as f64 - win as f64 / 2.0).max(0.0) / fps as f64;
        if impacts.iter().all(|x| (x - t).abs() >= 8.0) {
            impacts.push((t * 10.0).round() / 10.0);
        }
        if impacts.len() >= 5 {
            break;
        }
    }
    impacts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Ok(Features { bpm, bpm_confidence: conf, energy, brightness, bass, dynamics, onset_density, periodicity: conf, impact_points: impacts })
}

pub fn categorize(f: &Features) -> (String, Vec<String>) {
    let bpm = f.bpm.unwrap_or(0.0);
    let cat = if f.periodicity < 0.12 && f.dynamics > 0.45 {
        "Experimental"
    } else if f.energy > 0.72 && f.brightness > 0.5 && (bpm >= 135.0 || f.onset_density > 0.55) {
        "Rage"
    } else if f.energy > 0.7 && f.bass > 0.45 {
        "Aggressive"
    } else if f.periodicity > 0.45 && f.brightness > 0.5 && (115.0..=135.0).contains(&bpm) && f.bass < 0.5 {
        "Electronic"
    } else if f.energy > 0.5 && f.brightness < 0.42 && f.bass > 0.35 {
        "Dark Trap"
    } else if (f.energy < 0.38 && f.onset_density < 0.3) || (f.onset_density < 0.3 && f.dynamics < 0.2) {
        "Atmospheric"
    } else if f.energy < 0.55 && f.brightness < 0.4 && bpm < 100.0 {
        "Nostalgic"
    } else {
        "Melodic Rap"
    };
    let mut moods = Vec::new();
    moods.push(if f.brightness < 0.38 { "dark" } else if f.brightness > 0.6 { "bright" } else { "warm" }.to_string());
    if f.energy > 0.7 {
        moods.push("hard".into());
    } else if f.energy < 0.4 {
        moods.push("chill".into());
    }
    if f.bass > 0.5 {
        moods.push("heavy bass".into());
    }
    if f.onset_density > 0.55 {
        moods.push("busy".into());
    }
    if f.dynamics > 0.55 {
        moods.push("big drops".into());
    }
    (cat.to_string(), moods)
}

pub fn analyze_track(path: &Path, cancel: &Cancel) -> Result<MusicTrack> {
    let info = ffmpeg::probe(path)?;
    if !info.has_audio {
        bail!(crate::i18n::t("no audio stream", "sem stream de áudio"));
    }
    let samples = decode(path, cancel)?;
    let f = features(&samples)?;
    let (category, moods) = categorize(&f);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("track").to_string();
    let (artist, title) = match stem.split_once(" - ") {
        Some((a, t)) => (Some(a.trim().to_string()), t.trim().to_string()),
        None => (None, stem.clone()),
    };
    Ok(MusicTrack {
        id: format!("track:{}", crate::sources::stable_hash(&path.to_string_lossy())),
        title,
        artist,
        path: Some(path.to_string_lossy().into()),
        duration: Some(info.duration),
        bpm: f.bpm,
        bpm_confidence: f.bpm_confidence,
        energy: f.energy,
        brightness: f.brightness,
        bass: f.bass,
        dynamics: f.dynamics,
        onset_density: f.onset_density,
        impact_points: f.impact_points,
        category,
        moods,
        manual: false,
        reference: None,
        added_at: chrono::Utc::now().to_rfc3339(),
    })
}

/// Manual entry (title / reference only, no audio). Features are category defaults.
pub fn manual_track(title: &str, artist: Option<String>, category: &str, bpm: Option<f32>, reference: Option<String>, moods: Vec<String>) -> MusicTrack {
    let (energy, brightness, bass, density) = match category {
        "Rage" => (0.85, 0.65, 0.5, 0.7),
        "Aggressive" => (0.8, 0.45, 0.6, 0.6),
        "Dark Trap" => (0.65, 0.32, 0.55, 0.45),
        "Melodic Rap" => (0.55, 0.5, 0.4, 0.4),
        "Atmospheric" => (0.3, 0.4, 0.3, 0.2),
        "Nostalgic" => (0.4, 0.35, 0.35, 0.3),
        "Electronic" => (0.7, 0.65, 0.4, 0.6),
        _ => (0.55, 0.5, 0.4, 0.45),
    };
    MusicTrack {
        id: format!("manual:{}", uuid::Uuid::new_v4()),
        title: title.to_string(),
        artist,
        path: None,
        duration: None,
        bpm,
        bpm_confidence: 0.0,
        energy,
        brightness,
        bass,
        dynamics: 0.4,
        onset_density: density,
        impact_points: vec![],
        category: category.to_string(),
        moods,
        manual: true,
        reference,
        added_at: chrono::Utc::now().to_rfc3339(),
    }
}

/// Rank tracks for a highlight. Returns up to `n` recommendations.
pub fn recommend(m: &WindowMetrics, duration: f64, style: VisualStyle, tracks: &[MusicTrack], n: usize) -> Vec<MusicRecommendation> {
    // Visual profile → desired music profile.
    let target_energy = (0.3 + 0.9 * m.motion + 0.25 * m.cut_rate.min(1.5) + 0.15 * m.audio_energy).clamp(0.15, 1.0);
    let target_bright = (0.2 + 0.8 * m.brightness + 0.2 * m.colorfulness).clamp(0.0, 1.0);
    let target_density = (0.2 + 0.5 * m.cut_rate.min(1.2) + 0.4 * m.motion).clamp(0.0, 1.0);
    let preferred: &[&str] = match style {
        VisualStyle::Energetic => &["Rage", "Aggressive", "Electronic"],
        VisualStyle::Dark => &["Dark Trap", "Atmospheric", "Aggressive"],
        VisualStyle::Cinematic => &["Atmospheric", "Melodic Rap", "Nostalgic"],
        VisualStyle::Closeups => &["Melodic Rap", "Dark Trap", "Nostalgic"],
        VisualStyle::Auto => {
            if target_energy > 0.7 {
                &["Rage", "Aggressive"]
            } else if m.brightness < 0.3 {
                &["Dark Trap", "Atmospheric"]
            } else if target_energy < 0.45 {
                &["Atmospheric", "Melodic Rap", "Nostalgic"]
            } else {
                &["Melodic Rap", "Dark Trap"]
            }
        }
    };
    let mut scored: Vec<(f32, &MusicTrack, String)> = tracks
        .iter()
        .map(|t| {
            let de = (t.energy - target_energy).abs();
            let db = (t.brightness - target_bright).abs();
            let dd = (t.onset_density - target_density).abs();
            let mut s = 1.0 - (0.5 * de + 0.25 * db + 0.25 * dd);
            let cat_bonus = preferred.contains(&t.category.as_str());
            if cat_bonus {
                s += 0.12;
            }
            if let Some(d) = t.duration {
                if d < duration {
                    s -= 0.25;
                }
            }
            if t.manual {
                s -= 0.05; // less certain: no audio analysed
            }
            let mut why = Vec::new();
            why.push(if de < 0.15 { crate::i18n::t("energy matches the movement on screen", "a energia combina com o movimento na tela").to_string() } else if t.energy > target_energy { crate::i18n::t("higher energy than the clip — can push the edit", "mais energia que o clipe — pode dar pegada à edit").to_string() } else { crate::i18n::t("calmer than the clip", "mais calma que o clipe").to_string() });
            if db < 0.2 {
                why.push(if t.brightness < 0.4 { crate::i18n::t("dark sound fits the low-key image", "som sombrio combina com a imagem escura").into() } else { crate::i18n::t("bright sound fits the colourful image", "som brilhante combina com a imagem colorida").into() });
            }
            if cat_bonus {
                why.push(tr!("{} suits this style", "{} combina com este estilo", t.category));
            }
            if let Some(b) = t.bpm {
                if m.cut_rate > 0.0 {
                    why.push(format!("{b:.0} BPM"));
                }
            }
            (s.clamp(0.0, 1.0), t, why.join("; "))
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    scored
        .into_iter()
        .take(n)
        .map(|(s, t, why)| MusicRecommendation {
            track_id: t.id.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            path: t.path.clone(),
            bpm: t.bpm,
            category: t.category.clone(),
            match_score: (s * 100.0).round() / 100.0,
            reason: if t.manual { tr!("{why} (metadata only — not audio-analysed)", "{why} (só metadados — áudio não analisado)") } else { why },
            suggested_offset: t.impact_points.iter().copied().find(|p| t.duration.map(|d| p + duration <= d).unwrap_or(true)).map(|p| (p - 0.5).max(0.0)),
            metadata_only: t.manual,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(bpm: f32, secs: usize, with_bass: bool) -> Vec<f32> {
        let mut s = vec![0f32; SR * secs];
        let period = SR as f32 * 60.0 / bpm;
        let mut beat = 0usize;
        loop {
            let i = (beat as f32 * period) as usize;
            if i >= s.len() {
                break;
            }
            for k in 0..400.min(s.len() - i) {
                s[i + k] += ((k as f32 * 0.9).sin()) * (1.0 - k as f32 / 400.0) * 0.8;
            }
            beat += 1;
        }
        if with_bass {
            for (n, v) in s.iter_mut().enumerate() {
                *v += 0.3 * (2.0 * std::f32::consts::PI * 55.0 * n as f32 / SR as f32).sin();
            }
        }
        s
    }

    #[test]
    fn detects_tempo_of_click_tracks() {
        for &(bpm, bass) in &[(75.0, false), (92.0, true), (128.0, false), (140.0, true), (150.0, true), (170.0, false)] {
            let got = features(&clicks(bpm, 30, bass)).unwrap().bpm.expect("tempo expected");
            assert!((got - bpm).abs() / bpm < 0.03, "expected {bpm}, got {got}");
        }
    }

    #[test]
    fn no_tempo_for_a_beatless_drone() {
        let s: Vec<f32> = (0..SR * 30)
            .map(|n| {
                let t = n as f32 / SR as f32;
                0.4 * (2.0 * std::f32::consts::PI * 220.0 * t).sin() * (0.8 + 0.2 * (2.0 * std::f32::consts::PI * t * 0.07).sin()) + 0.2 * (2.0 * std::f32::consts::PI * 331.0 * t).sin()
            })
            .collect();
        let f = features(&s).unwrap();
        assert!(f.bpm.is_none(), "pad got bpm {:?} conf {}", f.bpm, f.bpm_confidence);
    }
}
