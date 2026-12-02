//! Viral Score: an INTERNAL retention-potential estimate (0–100) with a
//! human-readable justification. It is not a prediction of views or reach.

use crate::models::{ScoreComponent, WindowMetrics};

pub fn disclaimer() -> &'static str {
    crate::i18n::t("Internal estimate of retention potential from visual/audio features. Not a prediction of views, reach or virality.", "Estimativa interna do potencial de retenção a partir de características visuais e de áudio. Não é uma previsão de views, alcance ou viralização.")
}

pub fn score(m: &WindowMetrics, artist_confidence: f32, music_match: Option<f32>) -> (u32, Vec<ScoreComponent>, String) {
    let rhythm = if m.cut_rate == 0.0 { 0.6 } else if m.cut_rate <= 1.0 { 0.8 + 0.2 * m.cut_rate } else { (1.0 - (m.cut_rate - 1.0) * 0.5).max(0.3) };
    let recognition = (0.6 * m.presence.min(1.0) * 1.4 + 0.4 * artist_confidence).clamp(0.0, 1.0);
    let movement = (m.motion * 2.4).clamp(0.0, 1.0);
    let mut comps = vec![
        c("hook", crate::i18n::t("Impact in the first 3 seconds", "Impacto nos 3 primeiros segundos"), m.hook, 0.20),
        c("quality", crate::i18n::t("Visual quality", "Qualidade visual"), m.quality, 0.15),
        c("artist", crate::i18n::t("Person on screen + source match", "Pessoa em cena + correspondência da fonte"), recognition, 0.15),
        c("motion", crate::i18n::t("Movement", "Movimento"), movement, 0.15),
        c("rhythm", crate::i18n::t("Visual rhythm", "Ritmo visual"), rhythm, 0.10),
        c("retention", crate::i18n::t("Retention (no dead moments)", "Retenção (sem momentos mortos)"), m.consistency, 0.10),
        c("vertical", crate::i18n::t("Format fit", "Encaixe no formato"), m.vertical_fit, 0.05),
    ];
    match music_match {
        Some(v) => comps.push(c("music", crate::i18n::t("Music compatibility", "Compatibilidade musical"), v, 0.10)),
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
            ("hook", true) => crate::i18n::t("strong visual opening", "abertura visual forte"),
            ("hook", false) => crate::i18n::t("slow opening", "abertura lenta"),
            ("quality", true) => crate::i18n::t("sharp, well-exposed image", "imagem nítida e bem exposta"),
            ("quality", false) => crate::i18n::t("limited image quality", "qualidade de imagem limitada"),
            ("artist", true) => crate::i18n::t("good artist presence", "boa presença do artista"),
            ("artist", false) => crate::i18n::t("artist not always prominent", "artista nem sempre em destaque"),
            ("motion", true) => crate::i18n::t("constant movement", "movimento constante"),
            ("motion", false) => crate::i18n::t("little movement", "pouco movimento"),
            ("rhythm", true) => crate::i18n::t("good visual rhythm", "bom ritmo visual"),
            ("rhythm", false) => crate::i18n::t("irregular rhythm", "ritmo irregular"),
            ("retention", true) => crate::i18n::t("no dead moments", "sem momentos mortos"),
            ("retention", false) => crate::i18n::t("some weaker stretches", "alguns trechos mais fracos"),
            ("vertical", true) => crate::i18n::t("frames well in the output format", "encaixa bem no formato"),
            ("vertical", false) => crate::i18n::t("the crop loses part of the action", "o enquadramento perde parte da ação"),
            ("music", true) => crate::i18n::t("strong music match", "boa combinação com música"),
            ("music", false) => crate::i18n::t("weak music match in your library", "pouca combinação com músicas da sua biblioteca"),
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
        text.push_str(&tr!("Watch out: {}.", "Atenção: {}.", join_human(&w)));
    }
    if text.is_empty() {
        text = crate::i18n::t("Balanced take with no standout strengths or weaknesses.", "Take equilibrado, sem pontos fortes ou fracos marcantes.").into();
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
        _ => tr!("{} and {}", "{} e {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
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
