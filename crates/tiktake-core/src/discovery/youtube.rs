//! YouTube — metadata via the official Data API v3 (or oEmbed without a key).
//! YouTube offers no official way for third-party apps to obtain the video file, so
//! a YouTube source is PREVIEW-ONLY (official embedded player, suggested timestamps
//! from chapter markers) until you attach your own copy of the file — for example
//! the download YouTube Studio offers for your own uploads. With a file attached the
//! source is processed like any local file, keeping the YouTube link as its origin.

use super::queries::PlannedQuery;
use super::{artist_match, classify_title, http, is_official_channel};
use crate::ffmpeg::Cancel;
use crate::models::{Platform, Processability, RightsStatus, SourceCandidate, SuggestedTimestamp};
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
        processability_reason: preview_reason().into(),
        rights: if item["status"]["license"].as_str() == Some("creativeCommon") { RightsStatus::Licensed } else { RightsStatus::Unknown },
        rights_note: None,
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

pub fn preview_reason() -> &'static str {
    crate::i18n::t(
        "YouTube does not offer the video file to other apps through its official API. Preview it here, use the suggested timestamps, or attach your own copy of the file (e.g. downloaded from YouTube Studio for your own videos) to process it.",
        "O YouTube não disponibiliza o arquivo do vídeo para outros apps pela API oficial. Assista aqui, use os timestamps sugeridos ou anexe sua própria cópia do arquivo (por exemplo, baixada no YouTube Studio, para vídeos seus) para processá-lo.",
    )
}

/// Extract the 11-character video id from any common YouTube URL form.
pub fn video_id(url: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?i)^(?:https?://)?(?:www\.|m\.|music\.)?(?:youtube\.com/(?:watch\?(?:.*&)?v=|shorts/|embed/|live/|v/)|youtube-nocookie\.com/embed/|youtu\.be/)([A-Za-z0-9_-]{11})(?:[?&#/].*)?$").unwrap();
    re.captures(url.trim()).map(|c| c[1].to_string())
}

pub fn is_youtube_url(url: &str) -> bool {
    super::local::host_of(url).map(|h| h == "youtu.be" || h == "youtube.com" || h.ends_with(".youtube.com") || h.ends_with("youtube-nocookie.com")).unwrap_or(false)
}

/// Build a source from a YouTube link. Uses the Data API when a key is available
/// (title, channel, duration, chapters, declared license), oEmbed otherwise
/// (title, channel, thumbnail). Network failures still yield a usable source.
pub fn from_link(url: &str, key: Option<&str>) -> Result<SourceCandidate> {
    let id = video_id(url).ok_or_else(|| anyhow!(crate::i18n::t("This is not a valid YouTube video link (expected youtube.com/watch?v=…, youtu.be/…, or /shorts/…).", "Este não é um link de vídeo do YouTube válido (esperado youtube.com/watch?v=…, youtu.be/… ou /shorts/…).")))?;
    let q = PlannedQuery { category: "user footage".into(), query: String::new() };
    if let Some(key) = key.filter(|k| !k.is_empty()) {
        let v: Value = http()
            .get(format!("{API}/videos"))
            .query(&[("part", "snippet,contentDetails,status"), ("id", id.as_str()), ("key", key)])
            .send()?
            .json()?;
        if api_error(&v).is_none() {
            match v["items"].get(0) {
                Some(item) => {
                    let mut c = to_candidate("", item, &q);
                    c.artist_match = 1.0;
                    return Ok(c);
                }
                None => bail!(crate::i18n::t("YouTube says this video does not exist or is private.", "O YouTube informa que este vídeo não existe ou é privado.")),
            }
        }
    }
    let watch = format!("https://www.youtube.com/watch?v={id}");
    let resp = http().get("https://www.youtube.com/oembed").query(&[("url", watch.as_str()), ("format", "json")]).send();
    let (title, channel, thumb, note) = match resp {
        Ok(r) if r.status().is_success() => {
            let v: Value = r.json().unwrap_or(Value::Null);
            (v["title"].as_str().map(String::from), v["author_name"].as_str().map(String::from), v["thumbnail_url"].as_str().map(String::from), None)
        }
        Ok(r) if r.status().as_u16() == 404 || r.status().as_u16() == 400 => bail!(crate::i18n::t("YouTube says this video does not exist or is private.", "O YouTube informa que este vídeo não existe ou é privado.")),
        Ok(r) if r.status().as_u16() == 401 || r.status().as_u16() == 403 => (None, None, None, Some(crate::i18n::t("The owner disabled embedding for this video: preview only on YouTube.", "O dono desativou a incorporação deste vídeo: assista só no YouTube."))),
        _ => (None, None, None, Some(crate::i18n::t("Could not reach YouTube to read the title.", "Não foi possível consultar o YouTube para ler o título."))),
    };
    let mut c = to_candidate("", &serde_json::json!({"id": id, "snippet": {"title": title.unwrap_or_else(|| format!("YouTube {id}")), "channelTitle": channel, "thumbnails": {"high": {"url": thumb.unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))}}}}), &q);
    c.artist_match = 1.0;
    c.height = None;
    if let Some(n) = note {
        c.validation = Some(n.into());
    }
    Ok(c)
}

/// Attach your own copy of the video file to a YouTube source so it can be processed.
pub fn attach_file(c: &mut SourceCandidate, file: &str) {
    c.local_path = Some(file.to_string());
    c.processability = Processability::Processable;
    c.rights = RightsStatus::UserProvided;
    c.processability_reason = crate::i18n::t("Your own copy of this YouTube video — processed locally; the YouTube link is kept as the origin.", "Sua cópia deste vídeo do YouTube — processada localmente; o link do YouTube fica registrado como origem.").into();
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
    #[test]
    fn ids() {
        for u in ["https://www.youtube.com/watch?v=dQw4w9WgXcQ", "https://youtu.be/dQw4w9WgXcQ?t=10", "youtube.com/shorts/dQw4w9WgXcQ", "https://m.youtube.com/watch?feature=x&v=dQw4w9WgXcQ", "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=x", "https://www.youtube.com/live/dQw4w9WgXcQ"] {
            assert_eq!(video_id(u).as_deref(), Some("dQw4w9WgXcQ"), "{u}");
        }
        assert!(video_id("https://www.youtube.com/@channel").is_none());
        assert!(video_id("https://example.com/watch?v=dQw4w9WgXcQ").is_none());
        assert!(is_youtube_url("https://youtu.be/x"));
        assert!(!is_youtube_url("https://notyoutube.com/x"));
    }
}
