//! YouTube Data API v3 — metadata discovery only. Media is never downloaded:
//! results are PREVIEW-ONLY (official embedded player) with suggested timestamps
//! taken from chapter markers in the description, when the uploader provides them.

use super::queries::PlannedQuery;
use super::{artist_match, classify_title, http, is_official_channel};
use crate::ffmpeg::Cancel;
use crate::models::{Platform, Processability, SourceCandidate, SuggestedTimestamp};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

const API: &str = "https://www.googleapis.com/youtube/v3";

fn api_error(v: &Value) -> Option<String> {
    v.get("error").map(|e| {
        let reason = e["errors"][0]["reason"].as_str().unwrap_or("");
        format!("{} {}", e["message"].as_str().unwrap_or("API error"), if reason.is_empty() { String::new() } else { format!("({reason})") })
    })
}

/// Verify a key with the cheapest call available (videoCategories.list = 1 quota unit).
/// Returns a user-facing explanation on failure.
pub fn check_key(key: &str) -> Result<()> {
    let resp = http().get(format!("{API}/videoCategories")).query(&[("part", "snippet"), ("regionCode", "US"), ("key", key)]).send()?;
    let v: Value = resp.json()?;
    match v.get("error") {
        None => Ok(()),
        Some(e) => {
            let reason = e["errors"][0]["reason"].as_str().unwrap_or("").to_string();
            let msg = e["message"].as_str().unwrap_or("").to_string();
            let hint = match reason.as_str() {
                "keyInvalid" | "badRequest" if msg.contains("API key") => crate::i18n::t("The key is invalid. Copy it again from Google Cloud → Credentials.", "A chave é inválida. Copie de novo em Google Cloud → Credenciais."),
                "accessNotConfigured" | "SERVICE_DISABLED" => crate::i18n::t("YouTube Data API v3 is not enabled for this key's project. Enable it in Google Cloud → APIs & Services → Library.", "A YouTube Data API v3 não está ativada no projeto desta chave. Ative em Google Cloud → APIs e serviços → Biblioteca."),
                "quotaExceeded" | "dailyLimitExceeded" => crate::i18n::t("The key works, but today's quota is used up. It resets at midnight Pacific Time.", "A chave funciona, mas a cota de hoje acabou. Ela é renovada à meia-noite no horário do Pacífico."),
                "forbidden" | "ipRefererBlocked" => crate::i18n::t("The key is restricted (IP, referrer or API restriction). Allow the YouTube Data API v3 for it.", "A chave tem restrições (IP, referenciador ou API). Libere a YouTube Data API v3 para ela."),
                _ => "",
            };
            if hint.is_empty() { bail!("{msg} ({reason})") } else { bail!("{hint} [{reason}]") }
        }
    }
}

pub fn search_all(key: &str, artist: &str, queries: &[PlannedQuery], cancel: &Cancel) -> Result<(Vec<SourceCandidate>, Vec<String>)> {
    let client = http();
    let mut ids: Vec<(String, PlannedQuery)> = Vec::new();
    let mut errors = Vec::new();
    for q in queries {
        cancel.check()?;
        let resp = client
            .get(format!("{API}/search"))
            .query(&[
                ("part", "snippet"),
                ("type", "video"),
                ("maxResults", "12"),
                ("videoEmbeddable", "true"),
                ("order", "relevance"),
                ("q", q.query.as_str()),
                ("key", key),
            ])
            .send()?;
        let v: Value = resp.json()?;
        if let Some(e) = api_error(&v) {
            // Quota / key errors affect every query: stop early.
            if e.contains("quota") || e.contains("API key") || e.contains("keyInvalid") || e.contains("forbidden") {
                if ids.is_empty() {
                    bail!(e);
                }
                errors.push(tr!("YouTube stopped early: {e}", "Busca no YouTube interrompida: {e}"));
                break;
            }
            errors.push(tr!("YouTube query \"{}\": {e}", "Busca no YouTube \"{}\": {e}", q.query));
            continue;
        }
        for item in v["items"].as_array().cloned().unwrap_or_default() {
            if let Some(id) = item["id"]["videoId"].as_str() {
                if !ids.iter().any(|(i, _)| i == id) {
                    ids.push((id.to_string(), q.clone()));
                }
            }
        }
    }
    let mut out = Vec::new();
    for chunk in ids.chunks(50) {
        cancel.check()?;
        let id_list = chunk.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>().join(",");
        let v: Value = client
            .get(format!("{API}/videos"))
            .query(&[("part", "snippet,contentDetails,statistics,status"), ("id", id_list.as_str()), ("key", key)])
            .send()?
            .json()?;
        if let Some(e) = api_error(&v) {
            return Err(anyhow!(e));
        }
        for item in v["items"].as_array().cloned().unwrap_or_default() {
            let id = item["id"].as_str().unwrap_or_default().to_string();
            let q = chunk.iter().find(|(i, _)| *i == id).map(|(_, q)| q.clone()).unwrap();
            out.push(to_candidate(artist, &item, &q));
        }
    }
    Ok((out, errors))
}

fn to_candidate(artist: &str, item: &Value, q: &PlannedQuery) -> SourceCandidate {
    let sn = &item["snippet"];
    let id = item["id"].as_str().unwrap_or_default();
    let title = sn["title"].as_str().unwrap_or("").to_string();
    let channel = sn["channelTitle"].as_str().map(String::from);
    let desc = sn["description"].as_str().map(String::from);
    let duration = item["contentDetails"]["duration"].as_str().and_then(parse_iso_duration);
    let hd = item["contentDetails"]["definition"].as_str() == Some("hd");
    let license = item["status"]["license"].as_str().map(|l| if l == "creativeCommon" { "Creative Commons (YouTube)".to_string() } else { "Standard YouTube License".to_string() });
    let thumb = sn["thumbnails"]["high"]["url"].as_str().or(sn["thumbnails"]["medium"]["url"].as_str()).map(String::from);
    let am = artist_match(artist, &title, channel.as_deref(), desc.as_deref());
    let official = channel.as_deref().map(|c| is_official_channel(artist, c)).unwrap_or(false);
    let category = classify_title(&title).map(String::from).unwrap_or_else(|| q.category.clone());
    let chapters = desc.as_deref().map(|d| parse_chapters(d, duration)).unwrap_or_default();
    SourceCandidate {
        id: format!("yt:{id}"),
        platform: Platform::Youtube,
        title,
        url: format!("https://www.youtube.com/watch?v={id}"),
        channel,
        thumbnail: thumb,
        duration_sec: duration,
        published_at: sn["publishedAt"].as_str().map(String::from),
        description: desc.map(|d| d.chars().take(600).collect()),
        category,
        query: q.query.clone(),
        artist_match: am,
        official,
        license,
        license_url: None,
        processability: Processability::PreviewOnly,
        processability_reason: crate::i18n::t("YouTube does not permit downloading or external processing through its API. Preview with the official player and open on YouTube.", "O YouTube não permite download nem processamento externo pela API. Assista no player oficial e abra no YouTube.").into(),
        download_url: None,
        embed_url: Some(format!("https://www.youtube-nocookie.com/embed/{id}")),
        width: None,
        height: Some(if hd { 720 } else { 480 }),
        file_size: None,
        mime: None,
        relevance: 0.0,
        suggested_timestamps: chapters,
        local_path: None,
        validation: None,
    }
}

/// ISO-8601 duration (PT1H2M3S) → seconds.
pub fn parse_iso_duration(s: &str) -> Option<f64> {
    let re = regex::Regex::new(r"^P(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?$").ok()?;
    let c = re.captures(s)?;
    let g = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0);
    Some(g(1) * 86400.0 + g(2) * 3600.0 + g(3) * 60.0 + g(4))
}

/// Parse "0:42 Intro" / "1:02:10 - Encore" chapter lines from a description.
pub fn parse_chapters(desc: &str, duration: Option<f64>) -> Vec<SuggestedTimestamp> {
    let re = regex::Regex::new(r"(?m)^\s*[\(\[]?((?:\d{1,2}:)?\d{1,2}:\d{2})[\)\]]?\s*[-–—:|]?\s*(.{1,80})$").unwrap();
    let mut out: Vec<SuggestedTimestamp> = Vec::new();
    for c in re.captures_iter(desc) {
        let ts = c[1].split(':').fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0));
        let label = c[2].trim().to_string();
        if out.last().map(|l| ts <= l.start).unwrap_or(false) {
            continue;
        }
        out.push(SuggestedTimestamp { start: ts, end: None, label, basis: crate::i18n::t("Chapter markers in the video description", "Capítulos na descrição do vídeo").into() });
    }
    if out.len() < 2 {
        return vec![]; // single timestamps are usually not chapters
    }
    for i in 0..out.len() {
        let next = out.get(i + 1).map(|n| n.start).or(duration);
        out[i].end = next;
    }
    out
}

/// Trending music videos (YouTube category 10) for a region — a verifiable,
/// legitimate trend signal. It reflects YouTube only, not TikTok.
pub fn trending_music(key: &str, region: &str) -> Result<Vec<(String, String, String)>> {
    let v: Value = http()
        .get(format!("{API}/videos"))
        .query(&[("part", "snippet"), ("chart", "mostPopular"), ("videoCategoryId", "10"), ("regionCode", region), ("maxResults", "25"), ("key", key)])
        .send()?
        .json()?;
    if let Some(e) = api_error(&v) {
        bail!(e);
    }
    Ok(v["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|i| {
            (
                i["snippet"]["title"].as_str().unwrap_or("").to_string(),
                i["snippet"]["channelTitle"].as_str().unwrap_or("").to_string(),
                format!("https://www.youtube.com/watch?v={}", i["id"].as_str().unwrap_or("")),
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iso() {
        assert_eq!(parse_iso_duration("PT1H2M3S"), Some(3723.0));
        assert_eq!(parse_iso_duration("PT45S"), Some(45.0));
        assert_eq!(parse_iso_duration("PT4M"), Some(240.0));
    }
    #[test]
    fn chapters() {
        let d = "Setlist:\n0:00 Intro\n1:12 - Song A\n12:40 Encore\nfollow me";
        let c = parse_chapters(d, Some(900.0));
        assert_eq!(c.len(), 3);
        assert_eq!(c[1].start, 72.0);
        assert_eq!(c[1].end, Some(760.0));
        assert_eq!(c[2].end, Some(900.0));
        assert!(parse_chapters("released 2:30 today", None).is_empty());
    }
}
