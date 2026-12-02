//! Viral Score: an INTERNAL retention-potential estimate (0–100) with a
//! human-readable justification. It is not a prediction of views or reach.

use crate::models::{ScoreComponent, WindowMetrics};

pub const DISCLAIMER: &str = "Internal estimate of retention potential from visual/audio features. Not a prediction of views, reach or virality.";

pub fn score(m: &WindowMetrics, artist_confidence: f32, music_match: Option<f32>) -> (u32, Vec<ScoreComponent>, String) {
    let rhythm = if m.cut_rate == 0.0 { 0.6 } else if m.cut_rate <= 1.0 { 0.8 + 0.2 * m.cut_rate } else { (1.0 - (m.cut_rate - 1.0) * 0.5).max(0.3) };
    let recognition = (0.6 * m.presence.min(1.0) * 1.4 + 0.4 * artist_confidence).clamp(0.0, 1.0);
    let movement = (m.motion * 2.4).clamp(0.0, 1.0);
    let mut comps = vec![
        c("hook", "Impact in the first 3 seconds", m.hook, 0.20),
        c("quality", "Visual quality", m.quality, 0.15),
        c("artist", "Person on screen + source match", recognition, 0.15),
        c("motion", "Movement", movement, 0.15),
        c("rhythm", "Visual rhythm", rhythm, 0.10),
        c("retention", "Retention (no dead moments)", m.consistency, 0.10),
        c("vertical", "Vertical format fit", m.vertical_fit, 0.05),
    ];
    match music_match {
        Some(v) => comps.push(c("music", "Music compatibility", v, 0.10)),
        None => {
            // No library track to compare: redistribute that weight proportionally.
            let total: f32 = comps.iter().map(|x| x.weight).sum();
            for x in comps.iter_mut() {
                x.weight /= total;
            }
        }
    }
    let total: f32 = comps.iter().map(|x| x.value * x.weight).sum::<f32>() / comps.iter().map(|x| x.weight).sum::<f32>();
    let score = (total * 100.0).round().clamp(0.0, 100.0) as u32;

    let mut strengths: Vec<&ScoreComponent> = comps.iter().filter(|x| x.value >= 0.7).collect();
    strengths.sort_by(|a, b| (b.value * b.weight).partial_cmp(&(a.value * a.weight)).unwrap());
    let mut weak: Vec<&ScoreComponent> = comps.iter().filter(|x| x.value < 0.45).collect();
    weak.sort_by(|a, b| a.value.partial_cmp(&b.value).unwrap());
    let phrase = |k: &str, good: bool| -> &'static str {
        match (k, good) {
            ("hook", true) => "strong visual opening",
            ("hook", false) => "slow opening",
            ("quality", true) => "sharp, well-exposed image",
            ("quality", false) => "limited image quality",
            ("artist", true) => "good artist presence",
            ("artist", false) => "artist not always prominent",
            ("motion", true) => "constant movement",
            ("motion", false) => "little movement",
            ("rhythm", true) => "good visual rhythm",
            ("rhythm", false) => "irregular rhythm",
            ("retention", true) => "no dead moments",
            ("retention", false) => "some weaker stretches",
            ("vertical", true) => "frames well in vertical",
            ("vertical", false) => "vertical crop loses part of the action",
            ("music", true) => "strong music match",
            ("music", false) => "weak music match in your library",
            _ => "",
        }
    };
    let mut text = String::new();
    if !strengths.is_empty() {
        let s: Vec<&str> = strengths.iter().take(3).map(|x| phrase(&x.key, true)).collect();
        text.push_str(&capitalize(&join_human(&s)));
        text.push('.');
    }
    if !weak.is_empty() {
        let w: Vec<&str> = weak.iter().take(2).map(|x| phrase(&x.key, false)).collect();
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("Watch out: {}.", join_human(&w)));
    }
    if text.is_empty() {
        text = "Balanced take with no standout strengths or weaknesses.".into();
    }
    for x in comps.iter_mut() {
        x.value = (x.value * 100.0).round() / 100.0;
        x.weight = (x.weight * 1000.0).round() / 1000.0;
    }
    (score, comps, text)
}

fn c(key: &str, label: &str, value: f32, weight: f32) -> ScoreComponent {
    ScoreComponent { key: key.into(), label: label.into(), value: value.clamp(0.0, 1.0), weight }
}

fn join_human(v: &[&str]) -> String {
    match v.len() {
        0 => String::new(),
        1 => v[0].to_string(),
        _ => format!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strong_take_scores_high() {
        let m = WindowMetrics { motion: 0.45, quality: 0.9, presence: 0.6, hook: 0.85, cut_rate: 0.4, consistency: 0.85, vertical_fit: 0.9, ..Default::default() };
        let (s, comps, why) = score(&m, 1.0, Some(0.8));
        assert!(s >= 80, "{s}");
        assert_eq!(comps.len(), 8);
        assert!(why.contains("strong visual opening") || why.contains("constant movement"));
        let weak = WindowMetrics { motion: 0.02, quality: 0.4, presence: 0.0, hook: 0.2, consistency: 0.3, vertical_fit: 0.4, ..Default::default() };
        let (s2, _, why2) = score(&weak, 0.6, None);
        assert!(s2 < 50, "{s2}");
        assert!(why2.contains("Watch out"));
    }
}
