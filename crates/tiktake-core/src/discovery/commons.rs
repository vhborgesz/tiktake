//! Wikimedia Commons: freely-licensed media. Files with a free license are
//! processable (attribution is recorded and must be credited when publishing).

use super::{artist_match, classify_title, http, strip_html};
use crate::models::{Platform, Processability, SourceCandidate, RightsStatus};
use anyhow::{bail, Result};
use serde_json::Value;

const API: &str = "https://commons.wikimedia.org/w/api.php";

pub(crate) fn get_json_with_retry(url: &str, query: &[(&str, String)]) -> Result<Value> {
    let client = http();
    for attempt in 0..3 {
        let resp = client.get(url).query(query).send()?;
        let status = resp.status();
        if status.as_u16() == 429 || status.is_server_error() {
            let wait = resp
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(5)
                .min(30);
            if attempt < 2 {
                std::thread::sleep(std::time::Duration::from_secs(wait));
                continue;
            }
            bail!("{}", tr!("HTTP {status} (rate limited — try again in a minute)", "HTTP {status} (limite de requisições — tente de novo em um minuto)"));
        }
        if !status.is_success() {
            bail!("HTTP {status}");
        }
        return Ok(resp.json()?);
    }
    bail!("request failed")
}

pub(crate) fn is_free_license(short: &str, url: &str) -> bool {
    let s = short.to_lowercase();
    s.starts_with("cc") || s.contains("public domain") || s.starts_with("pd") || s.contains("gfdl") || url.contains("creativecommons.org")
}

pub fn search(artist: &str) -> Result<Vec<SourceCandidate>> {
    let q = format!("{} filetype:video", artist.trim());
    let v = get_json_with_retry(
        API,
        &[
            ("action", "query".into()),
            ("format", "json".into()),
            ("generator", "search".into()),
            ("gsrsearch", q.clone()),
            ("gsrnamespace", "6".into()),
            ("gsrlimit", "40".into()),
            ("prop", "imageinfo".into()),
            ("iiprop", "url|size|mime|extmetadata|mediatype".into()),
            ("iiurlwidth", "480".into()),
        ],
    )?;
    let mut out = Vec::new();
    let pages = v["query"]["pages"].as_object().cloned().unwrap_or_default();
    for (_, p) in pages {
        let Some(ii) = p["imageinfo"].get(0) else { continue };
        let mime = ii["mime"].as_str().unwrap_or("");
        if !mime.starts_with("video/") && !mime.contains("ogg") {
            continue;
        }
        let title = p["title"].as_str().unwrap_or("").trim_start_matches("File:").to_string();
        let em = &ii["extmetadata"];
        let field = |k: &str| em[k]["value"].as_str().map(strip_html).filter(|s| !s.is_empty());
        let desc = field("ImageDescription");
        let author = field("Artist");
        let lic = field("LicenseShortName").unwrap_or_default();
        let lic_url = field("LicenseUrl").unwrap_or_default();
        let am = artist_match(artist, &title, None, desc.as_deref());
        let free = is_free_license(&lic, &lic_url);
        // Commons serves every file publicly: always technically processable.
        let proc_ = Processability::Processable;
        let reason: String = crate::i18n::t("Public file hosted by Wikimedia Commons.", "Arquivo público hospedado no Wikimedia Commons.").into();
        let credit = author.clone().unwrap_or_else(|| crate::i18n::t("see file page", "veja a página do arquivo").into());
        let (rights, rights_note) = if free {
            (RightsStatus::Licensed, tr!("Free license ({lic}). Credit: {credit}.", "Licença livre ({lic}). Crédito: {credit}."))
        } else if lic.is_empty() {
            (RightsStatus::Unknown, crate::i18n::t("No license information on the file page.", "Sem informação de licença na página do arquivo.").into())
        } else {
            (RightsStatus::Unknown, tr!("License \"{lic}\" is not a recognised free license — check the file page.", "A licença \"{lic}\" não é uma licença livre reconhecida — confira a página do arquivo."))
        };
        let page = ii["descriptionurl"].as_str().unwrap_or("").to_string();
        out.push(SourceCandidate {
            id: format!("commons:{}", p["pageid"].as_i64().unwrap_or(0)),
            platform: Platform::WikimediaCommons,
            title: title.clone(),
            url: page,
            channel: author,
            thumbnail: ii["thumburl"].as_str().map(String::from),
            duration_sec: ii["duration"].as_f64(),
            published_at: field("DateTimeOriginal").or(field("DateTime")),
            description: desc.map(|d| d.chars().take(600).collect()),
            category: classify_title(&title).unwrap_or("appearance").to_string(),
            query: q.clone(),
            artist_match: am,
            official: false,
            license: Some(lic),
            license_url: Some(lic_url).filter(|s| !s.is_empty()),
            processability: proc_,
            processability_reason: reason,
            rights,
            rights_note: Some(rights_note),
            download_url: ii["url"].as_str().map(String::from),
            embed_url: None,
            width: ii["width"].as_u64().map(|x| x as u32),
            height: ii["height"].as_u64().map(|x| x as u32),
            file_size: ii["size"].as_u64(),
            mime: Some(mime.to_string()),
            relevance: 0.0,
            suggested_timestamps: vec![],
            local_path: None,
            validation: None,
        });
    }
    Ok(out)
}
