//! AI Discovery Engine: generates targeted queries, searches several sources,
//! classifies, de-duplicates and ranks candidates.

pub mod archive;
pub mod commons;
pub mod local;
pub mod queries;
pub mod youtube;

use crate::ffmpeg::Cancel;
use crate::models::{DirectUrlInput, Platform, Processability, SourceCandidate, YoutubeSourceInput};
use anyhow::Result;
use std::collections::HashSet;
use std::time::Duration;

pub const USER_AGENT: &str = "TikTake/0.1 (desktop highlight tool; contact: see app README)";

pub fn http() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .expect("http client")
}

#[derive(Debug, Clone)]
pub struct DiscoveryConfig {
    pub youtube_api_key: Option<String>,
    /// Each YouTube search costs 100 quota units (10k/day free).
    pub max_youtube_queries: usize,
    pub use_youtube: bool,
    pub use_commons: bool,
    pub use_archive: bool,
    pub footage_dir: Option<String>,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            youtube_api_key: None,
            max_youtube_queries: 6,
            use_youtube: true,
            use_commons: true,
            use_archive: true,
            footage_dir: None,
        }
    }
}

pub struct DiscoveryReport {
    pub candidates: Vec<SourceCandidate>,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
}

/// Lower-case, strip accents-ish punctuation, collapse whitespace.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '$' => 's',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

/// 0..1 confidence that a piece of metadata is about the artist.
pub fn artist_match(artist: &str, title: &str, channel: Option<&str>, description: Option<&str>) -> f32 {
    let a = normalize(artist);
    if a.is_empty() {
        return 0.0;
    }
    let compact = a.replace(' ', "");
    let t = normalize(title);
    let ch = channel.map(normalize).unwrap_or_default();
    let d = description.map(normalize).unwrap_or_default();
    let contains_phrase = |hay: &str| format!(" {hay} ").contains(&format!(" {a} ")) || (compact.len() > 5 && hay.replace(' ', "").contains(&compact));
    let mut score: f32 = 0.0;
    if contains_phrase(&t) {
        score = score.max(1.0);
    }
    if contains_phrase(&ch) {
        score = score.max(0.9);
    }
    if contains_phrase(&d) {
        score = score.max(0.65);
    }
    if score == 0.0 {
        let toks: Vec<&str> = a.split(' ').filter(|x| x.len() > 1).collect();
        if !toks.is_empty() {
            let hits = toks.iter().filter(|tok| format!(" {t} ").contains(&format!(" {tok} "))).count();
            if hits == toks.len() {
                score = 0.6;
            } else if hits > 0 && toks.len() > 1 {
                score = 0.25 * hits as f32 / toks.len() as f32;
            }
        }
    }
    score
}

pub fn is_official_channel(artist: &str, channel: &str) -> bool {
    let a = normalize(artist).replace(' ', "");
    let c = normalize(channel).replace(' ', "");
    !a.is_empty() && (c == a || c == format!("{a}vevo") || c == format!("{a}official") || c == format!("official{a}") || c == format!("{a}music"))
}

/// Guess what kind of footage a title describes.
pub fn classify_title(title: &str) -> Option<&'static str> {
    let t = normalize(title);
    let has = |w: &[&str]| w.iter().any(|x| format!(" {t} ").contains(&format!(" {x} ")));
    if has(&["interview", "podcast", "talks", "entrevista"]) {
        Some("interview")
    } else if has(&["official video", "music video", "official music video", "visualizer"]) {
        Some("music video")
    } else if has(&["backstage", "behind the scenes", "bts"]) {
        Some("backstage")
    } else if has(&["festival", "rolling loud", "coachella", "lollapalooza", "wireless"]) {
        Some("festival")
    } else if has(&["live", "concert", "performance", "performs", "tour", "show"]) {
        Some("live")
    } else if has(&["studio", "session"]) {
        Some("studio")
    } else if has(&["documentary", "doc"]) {
        Some("documentary")
    } else if has(&["photoshoot", "photo shoot"]) {
        Some("photoshoot")
    } else {
        None
    }
}

/// Run every enabled discovery source; failures of one source never stop the others.
pub fn discover(
    artist: &str,
    categories: &[String],
    direct_urls: &[DirectUrlInput],
    local_files: &[String],
    youtube_sources: &[YoutubeSourceInput],
    only_provided: bool,
    cfg: &DiscoveryConfig,
    cancel: &Cancel,
    mut progress: impl FnMut(f32, String),
) -> Result<DiscoveryReport> {
    let plan = queries::build(artist, categories, chrono::Utc::now().format("%Y").to_string().parse().unwrap_or(2026));
    let mut all = Vec::new();
    let mut notes = Vec::new();
    let mut errors = Vec::new();
    let steps = 5.0;

    // 1. user-provided local files & footage folder
    progress(0.0, crate::i18n::t("Scanning local footage", "Procurando footage local").into());
    all.extend(local::from_files(artist, local_files));
    if let Some(dir) = cfg.footage_dir.as_deref().filter(|d| !d.is_empty() && !artist.trim().is_empty() && !only_provided) {
        match local::scan_folder(artist, dir) {
            Ok(v) => {
                if !v.is_empty() {
                    notes.push(tr!("{} matching file(s) in footage folder", "{} arquivo(s) correspondente(s) na pasta de footage", v.len()));
                }
                all.extend(v)
            }
            Err(e) => errors.push(tr!("Footage folder: {e}", "Pasta de footage: {e}")),
        }
    }
    // YouTube links pasted in the direct-URL field are treated as YouTube sources.
    let (yt_urls, other_urls): (Vec<DirectUrlInput>, Vec<DirectUrlInput>) = direct_urls.iter().cloned().partition(|u| youtube::is_youtube_url(&u.url));
    all.extend(local::from_direct_urls(&other_urls));
    let mut links: Vec<YoutubeSourceInput> = youtube_sources.to_vec();
    links.extend(yt_urls.into_iter().map(|u| YoutubeSourceInput { url: u.url, file: None }));
    let key = cfg.youtube_api_key.as_deref().filter(|k| !k.trim().is_empty());
    for l in links.iter().filter(|l| !l.url.trim().is_empty()) {
        cancel.check()?;
        match youtube::from_link(&l.url, key) {
            Ok(mut c) => {
                if let Some(f) = l.file.as_deref().filter(|f| !f.is_empty()) {
                    youtube::attach_file(&mut c, f);
                }
                all.push(c);
            }
            Err(e) => errors.push(tr!("YouTube link {}: {e}", "Link do YouTube {}: {e}", l.url)),
        }
    }
    cancel.check()?;
    if artist.trim().is_empty() || only_provided {
        progress(1.0, tr!("{} source(s) provided by you", "{} fonte(s) fornecida(s) por você", all.len()));
        let ranked = rank(artist, all);
        return Ok(DiscoveryReport { candidates: ranked, notes, errors });
    }

    // 2. YouTube (preview-only)
    progress(1.0 / steps, crate::i18n::t("Searching YouTube", "Buscando no YouTube").into());
    if cfg.use_youtube {
        match cfg.youtube_api_key.as_deref().filter(|k| !k.trim().is_empty()) {
            Some(key) => {
                let qs: Vec<_> = plan.iter().take(cfg.max_youtube_queries.max(1)).cloned().collect();
                match youtube::search_all(key, artist, &qs, cancel) {
                    Ok((v, errs)) => {
                        notes.push(tr!("YouTube: {} result(s) from {} queries (preview only)", "YouTube: {} resultado(s) de {} buscas (só preview)", v.len(), qs.len()));
                        errors.extend(errs);
                        all.extend(v)
                    }
                    Err(e) if crate::ffmpeg::is_cancel_error(&e) => return Err(e),
                    Err(e) => errors.push(format!("YouTube: {e}")),
                }
            }
            None => notes.push(crate::i18n::t("YouTube skipped: no YouTube Data API key configured (Settings → API keys).", "YouTube ignorado: nenhuma chave da YouTube Data API configurada (Configurações → Chaves de API).").into()),
        }
    }
    cancel.check()?;

    // 3. Wikimedia Commons
    progress(2.0 / steps, crate::i18n::t("Searching Wikimedia Commons", "Buscando no Wikimedia Commons").into());
    if cfg.use_commons {
        match commons::search(artist) {
            Ok(v) => {
                notes.push(tr!("Wikimedia Commons: {} video file(s) returned before relevance filtering", "Wikimedia Commons: {} arquivo(s) de vídeo retornado(s) antes do filtro de relevância", v.len()));
                all.extend(v)
            }
            Err(e) => errors.push(tr!("Wikimedia Commons: {e}", "Wikimedia Commons: {e}")),
        }
    }
    cancel.check()?;

    // 4. Internet Archive
    progress(3.0 / steps, crate::i18n::t("Searching Internet Archive", "Buscando no Internet Archive").into());
    if cfg.use_archive {
        match archive::search(artist, cancel) {
            Ok(v) => {
                notes.push(tr!("Internet Archive: {} item(s) about the artist", "Internet Archive: {} item(ns) sobre o artista", v.len()));
                all.extend(v)
            }
            Err(e) if crate::ffmpeg::is_cancel_error(&e) => return Err(e),
            Err(e) => errors.push(tr!("Internet Archive: {e}", "Internet Archive: {e}")),
        }
    }
    progress(4.0 / steps, crate::i18n::t("Ranking results", "Ordenando resultados").into());
    let ranked = rank(artist, all);
    progress(1.0, tr!("{} candidate source(s)", "{} fonte(s) candidata(s)", ranked.len()));
    Ok(DiscoveryReport { candidates: ranked, notes, errors })
}

/// Remove unrelated & duplicate results, compute relevance and sort.
pub fn rank(_artist: &str, items: Vec<SourceCandidate>) -> Vec<SourceCandidate> {
    let now_year: i32 = chrono::Utc::now().format("%Y").to_string().parse().unwrap_or(2026);
    let mut seen_urls = HashSet::new();
    let mut seen_titles: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for mut c in items {
        let user_given = matches!(c.platform, Platform::LocalFile | Platform::DirectUrl) || c.category == "user footage";
        if !user_given && c.artist_match < 0.6 {
            continue; // not clearly about this artist
        }
        if !seen_urls.insert(c.url.clone()) {
            continue;
        }
        let nt = normalize(&c.title);
        if !user_given && seen_titles.iter().any(|t| title_similarity(t, &nt) > 0.85) {
            continue;
        }
        seen_titles.push(nt);
        let quality = match c.height {
            Some(h) if h >= 1080 => 1.0,
            Some(h) if h >= 720 => 0.8,
            Some(h) if h >= 480 => 0.5,
            Some(_) => 0.25,
            None => 0.5,
        };
        let recency = c
            .published_at
            .as_deref()
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<i32>().ok())
            .map(|y| (1.0 - ((now_year - y).max(0) as f32 / 10.0)).clamp(0.0, 1.0))
            .unwrap_or(0.4);
        let access = match c.processability {
            Processability::Processable => 1.0,
            Processability::Unverified => 0.5,
            Processability::PreviewOnly => 0.4,
            Processability::Unavailable => 0.0,
        };
        let base = if user_given { 1.0 } else { c.artist_match };
        c.relevance = (0.40 * base
            + 0.15 * quality
            + 0.10 * recency
            + 0.10 * if c.official { 1.0 } else { 0.0 }
            + 0.25 * access) as f32;
        c.relevance = (c.relevance * 1000.0).round() / 1000.0;
        out.push(c);
    }
    out.sort_by(|a, b| b.relevance.partial_cmp(&a.relevance).unwrap_or(std::cmp::Ordering::Equal));
    // Diversity: interleave categories among the top results so the list isn't 20 copies of one kind.
    diversify(out)
}

fn diversify(items: Vec<SourceCandidate>) -> Vec<SourceCandidate> {
    let mut buckets: Vec<(String, Vec<SourceCandidate>)> = Vec::new();
    for it in items {
        let key = format!("{:?}-{}", it.processability, it.category);
        match buckets.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(it),
            None => buckets.push((key, vec![it])),
        }
    }
    // Processable buckets first, then round-robin.
    buckets.sort_by_key(|(k, _)| if k.starts_with("Processable") { 0 } else { 1 });
    let mut out = Vec::new();
    let mut idx = 0;
    loop {
        let mut any = false;
        for (_, v) in buckets.iter_mut() {
            if idx < v.len() {
                out.push(v[idx].clone());
                any = true;
            }
        }
        if !any {
            break;
        }
        idx += 1;
    }
    // Keep processable ones on top, stable within groups.
    out.sort_by_key(|c| match c.processability {
        Processability::Processable => 0,
        Processability::Unverified => 1,
        Processability::PreviewOnly => 2,
        Processability::Unavailable => 3,
    });
    out
}

fn title_similarity(a: &str, b: &str) -> f32 {
    let sa: HashSet<&str> = a.split(' ').collect();
    let sb: HashSet<&str> = b.split(' ').collect();
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    sa.intersection(&sb).count() as f32 / sa.union(&sb).count() as f32
}

pub fn strip_html(s: &str) -> String {
    let re = regex::Regex::new(r"<[^>]*>").unwrap();
    let t = re.replace_all(s, " ");
    t.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        assert_eq!(artist_match("Playboi Carti", "Playboi Carti - Live at Rolling Loud", None, None), 1.0);
        assert!(artist_match("Playboi Carti", "Random vlog", Some("PlayboiCartiVEVO"), None) >= 0.9);
        assert_eq!(artist_match("Yeat", "Great yeast recipe", None, None), 0.0);
        assert!(artist_match("Ken Carson", "Carson Ken highlights", None, None) >= 0.6);
        assert!(is_official_channel("Playboi Carti", "PlayboiCartiVEVO"));
        assert_eq!(classify_title("Yeat LIVE at Rolling Loud 2024"), Some("festival"));
        assert_eq!(classify_title("Ken Carson interview"), Some("interview"));
    }
}
