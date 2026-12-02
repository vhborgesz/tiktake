//! Internet Archive (archive.org). Every item that offers a public video file is
//! processable (the Archive serves it for download). The declared license, if any,
//! is reported separately as rights information and never blocks processing.

use super::commons::get_json_with_retry;
use super::{artist_match, classify_title, strip_html};
use crate::ffmpeg::Cancel;
use crate::models::{Platform, Processability, RightsStatus, SourceCandidate};
use anyhow::Result;
use serde_json::Value;

const VIDEO_FORMATS: &[&str] = &["h.264", "mpeg4", "512kb mpeg4", "matroska", "webm", "ogg video", "quicktime", "h.264 ia"];

fn license_ok(url: &str) -> bool {
    let u = url.to_lowercase();
    u.contains("creativecommons.org") || u.contains("publicdomain")
}

fn str_or_first(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => a.first().and_then(|x| x.as_str()).map(String::from),
        _ => None,
    }
}

pub fn search(artist: &str, cancel: &Cancel) -> Result<Vec<SourceCandidate>> {
    let a = artist.trim().replace('"', "");
    let q = format!("(title:(\"{a}\") OR subject:(\"{a}\") OR creator:(\"{a}\") OR description:(\"{a}\")) AND mediatype:(movies)");
    let mut params: Vec<(&str, String)> = vec![("q", q.clone()), ("rows", "40".into()), ("output", "json".into()), ("sort[]", "downloads desc".into())];
    for f in ["identifier", "title", "description", "date", "licenseurl", "creator", "downloads"] {
        params.push(("fl[]", f.into()));
    }
    let v = get_json_with_retry("https://archive.org/advancedsearch.php", &params)?;
    let mut docs = v["response"]["docs"].as_array().cloned().unwrap_or_default();
    // Inspect the items most clearly about the artist first.
    docs.sort_by(|x, y| {
        let m = |d: &Value| artist_match(artist, &str_or_first(&d["title"]).unwrap_or_default(), str_or_first(&d["creator"]).as_deref(), None);
        m(y).partial_cmp(&m(x)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out = Vec::new();
    let mut detailed = 0;
    for d in docs {
        cancel.check()?;
        let id = d["identifier"].as_str().unwrap_or_default().to_string();
        let title = str_or_first(&d["title"]).unwrap_or_else(|| id.clone());
        let desc = str_or_first(&d["description"]).map(|s| strip_html(&s));
        let creator = str_or_first(&d["creator"]);
        let am = artist_match(artist, &title, creator.as_deref(), desc.as_deref());
        if am < 0.6 {
            continue;
        }
        let lic = d["licenseurl"].as_str().map(String::from);
        let licensed = lic.as_deref().map(license_ok).unwrap_or(false);
        let mirrored = id.starts_with("youtube-") || desc.as_deref().map(|s| s.contains("youtube.com")).unwrap_or(false);
        let mut c = SourceCandidate {
            id: format!("ia:{id}"),
            platform: Platform::InternetArchive,
            title: title.clone(),
            url: format!("https://archive.org/details/{id}"),
            channel: creator,
            thumbnail: Some(format!("https://archive.org/services/img/{id}")),
            duration_sec: None,
            published_at: d["date"].as_str().map(String::from),
            description: desc.map(|s| s.chars().take(600).collect()),
            category: classify_title(&title).unwrap_or("appearance").to_string(),
            query: q.clone(),
            artist_match: am,
            official: false,
            license: lic.clone(),
            license_url: lic.clone(),
            processability: Processability::Processable,
            processability_reason: String::new(),
            rights: if licensed { RightsStatus::Licensed } else { RightsStatus::Unknown },
            rights_note: None,
            download_url: None,
            embed_url: Some(format!("https://archive.org/embed/{id}")),
            width: None,
            height: None,
            file_size: None,
            mime: None,
            relevance: 0.0,
            suggested_timestamps: vec![],
            local_path: None,
            validation: None,
        };
        // Only fetch file listings for the most promising items (keeps the run fast).
        let mut inspected = false;
        if detailed < 20 {
            detailed += 1;
            if let Ok(meta) = get_json_with_retry(&format!("https://archive.org/metadata/{id}"), &[]) {
                pick_file(&id, &meta, &mut c);
                inspected = true;
            }
        }
        let third_party = looks_third_party(&title);
        if inspected && c.download_url.is_none() {
            c.processability = Processability::Unavailable;
            c.processability_reason = crate::i18n::t("No playable video file found in this item.", "Nenhum arquivo de vídeo reproduzível neste item.").into();
        } else {
            c.processability_reason = if inspected {
                crate::i18n::t("Public file offered for download by the Internet Archive.", "Arquivo público disponibilizado para download pelo Internet Archive.").into()
            } else {
                crate::i18n::t("File list is fetched when the item is validated.", "A lista de arquivos é consultada na validação do item.").into()
            };
        }
        c.rights_note = rights_note(licensed, lic.as_deref(), mirrored, third_party);
        out.push(c);
    }
    Ok(out)
}

/// Rights information for an item. Purely informational.
fn rights_note(licensed: bool, lic: Option<&str>, mirrored: bool, third_party: bool) -> Option<String> {
    let mut notes: Vec<String> = Vec::new();
    if licensed {
        notes.push(tr!("License declared by the uploader: {}. TikTake cannot verify the uploader owns the content.", "Licença declarada por quem enviou: {}. O TikTake não tem como verificar se quem enviou é dono do conteúdo.", lic.unwrap_or_default()));
    } else {
        notes.push(crate::i18n::t("No license declared on this item.", "Nenhuma licença declarada neste item.").into());
    }
    if third_party {
        notes.push(crate::i18n::t("The title suggests label material (official video, audio, leak, album) uploaded by someone else.", "O título sugere material de gravadora (clipe oficial, áudio, vazamento, álbum) enviado por outra pessoa.").into());
    }
    if mirrored {
        notes.push(crate::i18n::t("Looks like a copy of a YouTube video.", "Parece ser uma cópia de um vídeo do YouTube.").into());
    }
    Some(notes.join(" "))
}

/// Fetch the item's file list (when discovery skipped it) and pick the best video file.
pub fn inspect(c: &mut SourceCandidate) -> Result<()> {
    let id = c.id.trim_start_matches("ia:").to_string();
    let meta = get_json_with_retry(&format!("https://archive.org/metadata/{id}"), &[])?;
    pick_file(&id, &meta, c);
    Ok(())
}

/// Titles that almost always mean copyrighted label material re-uploaded by a third party.
pub fn looks_third_party(title: &str) -> bool {
    let t = super::normalize(title);
    let t = format!(" {t} ");
    [" official video ", " official music video ", " music video ", " official audio ", " unreleased ", " leak ", " leaked ", " full album ", " deluxe ", " lyrics ", " lyric video ", " visualizer ", " snippet ", " vevo "]
        .iter()
        .any(|k| t.contains(k))
}

pub(crate) fn pick_file(id: &str, meta: &Value, c: &mut SourceCandidate) {
    let files = meta["files"].as_array().cloned().unwrap_or_default();
    let mut best: Option<(f64, &Value)> = None;
    for f in &files {
        let fmt = f["format"].as_str().unwrap_or("").to_lowercase();
        if !VIDEO_FORMATS.iter().any(|v| fmt == *v || fmt.contains(v)) {
            continue;
        }
        let h: f64 = f["height"].as_str().and_then(|x| x.parse().ok()).unwrap_or(360.0);
        let size: f64 = f["size"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        // Prefer higher resolution, then mp4, then originals; cap at ~4 GB.
        if size > 4.0e9 {
            continue;
        }
        let score = h.min(1080.0) + if fmt.contains("mpeg4") || fmt.contains("h.264") { 50.0 } else { 0.0 } + if f["source"] == "original" { 10.0 } else { 0.0 };
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, f));
        }
    }
    if let Some((_, f)) = best {
        let name = f["name"].as_str().unwrap_or_default();
        let enc: String = name.split('/').map(|p| urlencoding::encode(p).into_owned()).collect::<Vec<_>>().join("/");
        c.download_url = Some(format!("https://archive.org/download/{id}/{enc}"));
        c.width = f["width"].as_str().and_then(|x| x.parse().ok());
        c.height = f["height"].as_str().and_then(|x| x.parse().ok());
        c.file_size = f["size"].as_str().and_then(|x| x.parse().ok());
        c.duration_sec = f["length"].as_str().and_then(|x| {
            x.parse::<f64>().ok().or_else(|| Some(x.split(':').fold(0.0, |a, p| a * 60.0 + p.parse::<f64>().unwrap_or(0.0))))
        });
        c.mime = f["format"].as_str().map(String::from);
    }
}
