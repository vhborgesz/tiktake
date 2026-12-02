//! Resolve a media URL for the converter: find the actual file a source offers
//! for download, or explain precisely why there is none.
//!
//! * Direct file links (`https://…/file.mp4`, `.mp3`, …) are fetched as-is.
//! * Internet Archive item pages and Wikimedia Commons file pages are resolved to
//!   the public file they offer.
//! * YouTube and other streaming platforms do not hand their files to other apps;
//!   TikTake does not bypass that, so the user gets a specific message and the
//!   local-file alternative instead.

use crate::discovery::{archive, commons::get_json_with_retry, local, youtube};
use crate::ffmpeg::{self, Cancel};
use crate::models::{Platform, Processability, RightsStatus, SourceCandidate};
use crate::sources;
use anyhow::{bail, Result};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// The audio matters (→ MP3, or audio → MP4): audio files preferred, video accepted.
    Audio,
    /// A video file is required.
    Video,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaUrl {
    /// "direct" | "internetArchive" | "wikimediaCommons"
    pub source: String,
    pub title: String,
    pub download_url: String,
    pub page_url: String,
    pub size: Option<u64>,
    pub mime: Option<String>,
    /// License declared by the source, if any (informational).
    pub license: Option<String>,
    pub note: String,
}

const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aif", "aiff"];

fn ext_of(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let last = path.rsplit('/').next()?;
    let (_, e) = last.rsplit_once('.')?;
    let e = e.to_lowercase();
    (e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())).then_some(e)
}

fn is_media_ext(e: &str) -> bool {
    AUDIO_EXTS.contains(&e) || local::VIDEO_EXTS.contains(&e)
}

/// Validate the link's form and classify it. Errors are user-facing explanations.
pub fn resolve(url: &str, want: Want) -> Result<MediaUrl> {
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).map_err(|_| anyhow::anyhow!(crate::i18n::t("Invalid link. Paste a full address starting with https://", "Link inválido. Cole o endereço completo, começando com https://")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        bail!(crate::i18n::t("Invalid link. Paste a full address starting with https://", "Link inválido. Cole o endereço completo, começando com https://"));
    }
    let host = parsed.host_str().unwrap_or_default().to_lowercase();
    if youtube::is_youtube_url(url) {
        if youtube::video_id(url).is_none() {
            bail!(crate::i18n::t("This YouTube link does not point to a video.", "Este link do YouTube não aponta para um vídeo."));
        }
        bail!(crate::i18n::t(
            "YouTube does not offer the audio or video file to other apps through its official API, and TikTake does not bypass that. If the video is yours, download it in YouTube Studio (Content → ⋮ → Download) and convert the file with \"From your computer\".",
            "O YouTube não oferece o arquivo de áudio ou vídeo para outros apps pela API oficial, e o TikTake não contorna isso. Se o vídeo é seu, baixe-o no YouTube Studio (Conteúdo → ⋮ → Baixar) e converta o arquivo em \"Do computador\"."
        ));
    }
    if local::is_blocked_platform(url) {
        bail!("{}", local::platform_reason(&host));
    }
    if host == "archive.org" || host.ends_with(".archive.org") {
        let segs: Vec<&str> = parsed.path_segments().map(|s| s.collect()).unwrap_or_default();
        if segs.first() == Some(&"details") && segs.len() >= 2 {
            return archive_item(segs[1], want);
        }
    }
    if host == "commons.wikimedia.org" {
        if let Some(name) = parsed.path().strip_prefix("/wiki/") {
            let name = urlencoding::decode(name).map(|s| s.into_owned()).unwrap_or_else(|_| name.to_string());
            if name.starts_with("File:") || name.starts_with("Arquivo:") || name.starts_with("Ficheiro:") {
                return commons_file(&name, want);
            }
        }
    }
    direct(url, want)
}

fn direct(url: &str, want: Want) -> Result<MediaUrl> {
    let (status, ctype, len) = sources::head(url).map_err(|e| anyhow::anyhow!(tr!("Could not reach the link: {e}", "Não foi possível acessar o link: {e}")))?;
    match status {
        200..=399 => {}
        401 | 403 => bail!(crate::i18n::t("The server refused access (login or permission required). TikTake does not bypass access controls — download the file yourself and use \"From your computer\".", "O servidor recusou o acesso (exige login ou permissão). O TikTake não contorna controles de acesso — baixe o arquivo você mesmo e use \"Do computador\".")),
        404 | 410 => bail!(crate::i18n::t("The link points to a file that no longer exists (HTTP 404).", "O link aponta para um arquivo que não existe mais (HTTP 404).")),
        s => bail!("{}", tr!("The server answered HTTP {s}.", "O servidor respondeu HTTP {s}.")),
    }
    let ct = ctype.unwrap_or_default();
    let ext = ext_of(url);
    let media_ct = ct.starts_with("video/") || ct.starts_with("audio/") || ct.contains("ogg") || ct.contains("matroska") || ct.contains("mp4");
    let neutral_ct = ct.is_empty() || ct.contains("octet-stream") || ct.contains("binary");
    if ct.starts_with("text/html") {
        bail!(crate::i18n::t("This link opens a web page, not a media file. Use a direct link to the file (ending in .mp4, .mp3, …).", "Este link abre uma página da web, não um arquivo de mídia. Use um link direto para o arquivo (terminando em .mp4, .mp3, …)."));
    }
    if !media_ct && !(neutral_ct && ext.as_deref().map(is_media_ext).unwrap_or(false)) {
        bail!("{}", tr!("The link is not an audio or video file (type: {}).", "O link não é um arquivo de áudio ou vídeo (tipo: {}).", if ct.is_empty() { "?".to_string() } else { ct.clone() }));
    }
    if want == Want::Video && (ct.starts_with("audio/") || ext.as_deref().map(|e| AUDIO_EXTS.contains(&e)).unwrap_or(false)) {
        bail!(crate::i18n::t("This link is an audio file; a video file is needed here.", "Este link é um arquivo de áudio; aqui é preciso um arquivo de vídeo."));
    }
    if let Some(l) = len {
        if l > sources::MAX_DOWNLOAD_BYTES {
            bail!("{}", tr!("The file is too large ({:.1} GB).", "O arquivo é grande demais ({:.1} GB).", l as f64 / 1e9));
        }
    }
    let name = url.split(['?', '#']).next().unwrap_or(url).rsplit('/').next().unwrap_or("media").to_string();
    Ok(MediaUrl {
        source: "direct".into(),
        title: urlencoding::decode(&name).map(|s| s.into_owned()).unwrap_or(name),
        download_url: url.into(),
        page_url: url.into(),
        size: len,
        mime: (!ct.is_empty()).then_some(ct),
        license: None,
        note: crate::i18n::t("Direct file link. You are responsible for having the right to use it.", "Link direto de arquivo. Você é responsável por ter o direito de usá-lo.").into(),
    })
}

fn archive_item(id: &str, want: Want) -> Result<MediaUrl> {
    let meta = get_json_with_retry(&format!("https://archive.org/metadata/{id}"), &[])?;
    if meta.get("metadata").is_none() {
        bail!(crate::i18n::t("This Internet Archive item does not exist or is not public.", "Este item do Internet Archive não existe ou não é público."));
    }
    if meta["is_dark"].as_bool() == Some(true) || meta["metadata"]["access-restricted-item"].as_str() == Some("true") {
        bail!(crate::i18n::t("This Internet Archive item is access-restricted (lending / controlled access) and offers no download.", "Este item do Internet Archive tem acesso restrito (empréstimo / acesso controlado) e não oferece download."));
    }
    let title = meta["metadata"]["title"].as_str().unwrap_or(id).to_string();
    let license = meta["metadata"]["licenseurl"].as_str().map(String::from);
    let files = meta["files"].as_array().cloned().unwrap_or_default();
    let public = |f: &&Value| f["private"].as_str() != Some("true");
    // Audio file first when the audio is what matters.
    let audio = files.iter().filter(public).filter(|f| {
        let fmt = f["format"].as_str().unwrap_or("").to_lowercase();
        fmt.contains("mp3") || fmt.contains("vorbis") || fmt.contains("flac") || fmt.contains("wave") || fmt.contains("aac") || fmt.contains("m4a")
    }).max_by_key(|f| {
        let fmt = f["format"].as_str().unwrap_or("").to_lowercase();
        (fmt.contains("vbr mp3") as u8 * 3 + fmt.contains("mp3") as u8 * 2 + fmt.contains("flac") as u8, f["size"].as_str().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) / 1_000_000)
    });
    let mut c = blank_candidate();
    archive::pick_file(id, &meta, &mut c);
    let (url, size, mime) = match (want, audio, c.download_url.clone()) {
        (Want::Audio, Some(f), _) => {
            let name = f["name"].as_str().unwrap_or_default();
            let enc: String = name.split('/').map(|p| urlencoding::encode(p).into_owned()).collect::<Vec<_>>().join("/");
            (format!("https://archive.org/download/{id}/{enc}"), f["size"].as_str().and_then(|s| s.parse().ok()), f["format"].as_str().map(String::from))
        }
        (_, _, Some(v)) => (v, c.file_size, c.mime.clone()),
        _ => bail!(if want == Want::Video { crate::i18n::t("This Internet Archive item has no public video file.", "Este item do Internet Archive não tem arquivo de vídeo público.") } else { crate::i18n::t("This Internet Archive item has no public audio or video file.", "Este item do Internet Archive não tem arquivo de áudio ou vídeo público.") }),
    };
    Ok(MediaUrl {
        source: "internetArchive".into(),
        title,
        download_url: url,
        page_url: format!("https://archive.org/details/{id}"),
        size,
        mime,
        license: license.clone(),
        note: match license {
            Some(l) => tr!("Public file from the Internet Archive. License declared by the uploader: {l}.", "Arquivo público do Internet Archive. Licença declarada por quem enviou: {l}."),
            None => crate::i18n::t("Public file from the Internet Archive. No license declared — you are responsible for how you use it.", "Arquivo público do Internet Archive. Sem licença declarada — você é responsável pelo uso.").into(),
        },
    })
}

fn commons_file(title: &str, want: Want) -> Result<MediaUrl> {
    let title = title.replacen("Arquivo:", "File:", 1).replacen("Ficheiro:", "File:", 1);
    let v = get_json_with_retry(
        "https://commons.wikimedia.org/w/api.php",
        &[("action", "query".into()), ("format", "json".into()), ("titles", title.clone()), ("prop", "imageinfo".into()), ("iiprop", "url|mime|size|extmetadata".into())],
    )?;
    let page = v["query"]["pages"].as_object().and_then(|m| m.values().next().cloned()).unwrap_or(Value::Null);
    let Some(ii) = page["imageinfo"].get(0) else {
        bail!(crate::i18n::t("This Wikimedia Commons file does not exist.", "Este arquivo do Wikimedia Commons não existe."));
    };
    let mime = ii["mime"].as_str().unwrap_or("").to_string();
    let is_media = mime.starts_with("video/") || mime.starts_with("audio/") || mime.contains("ogg");
    if !is_media {
        bail!("{}", tr!("This Commons file is not audio or video ({mime}).", "Este arquivo do Commons não é áudio nem vídeo ({mime})."));
    }
    if want == Want::Video && mime.starts_with("audio/") {
        bail!(crate::i18n::t("This Commons file is audio only; a video file is needed here.", "Este arquivo do Commons é só áudio; aqui é preciso um arquivo de vídeo."));
    }
    let lic = ii["extmetadata"]["LicenseShortName"]["value"].as_str().map(String::from);
    Ok(MediaUrl {
        source: "wikimediaCommons".into(),
        title: title.trim_start_matches("File:").to_string(),
        download_url: ii["url"].as_str().unwrap_or_default().to_string(),
        page_url: ii["descriptionurl"].as_str().unwrap_or_default().to_string(),
        size: ii["size"].as_u64(),
        mime: Some(mime),
        license: lic.clone(),
        note: tr!("Public file from Wikimedia Commons. License: {}.", "Arquivo público do Wikimedia Commons. Licença: {}.", lic.unwrap_or_else(|| "?".into())),
    })
}

/// Download a resolved URL into `dir` and check it is readable media.
pub fn download(m: &MediaUrl, dir: &Path, cancel: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let ext = ext_of(&m.download_url).filter(|e| is_media_ext(e)).unwrap_or_else(|| match m.mime.as_deref() {
        Some(x) if x.contains("mpeg") && x.starts_with("audio") => "mp3".into(),
        Some(x) if x.starts_with("audio") => "m4a".into(),
        Some(x) if x.contains("webm") => "webm".into(),
        _ => "mp4".into(),
    });
    let dest = dir.join(format!("{}.{ext}", sources::stable_hash(&m.download_url)));
    if let Err(e) = sources::download(&m.download_url, &dest, cancel, progress) {
        let _ = std::fs::remove_file(&dest);
        if ffmpeg::is_cancel_error(&e) {
            return Err(e);
        }
        bail!("{}", tr!("Could not download the file ({e:#}). Check your connection, or download it in the browser and use \"From your computer\".", "Não foi possível baixar o arquivo ({e:#}). Verifique a conexão, ou baixe-o pelo navegador e use \"Do computador\"."));
    }
    match ffmpeg::probe(&dest) {
        Ok(i) if i.has_audio || i.has_video => Ok(dest),
        _ => {
            let _ = std::fs::remove_file(&dest);
            bail!(crate::i18n::t("The downloaded file is not readable audio or video.", "O arquivo baixado não é um áudio ou vídeo legível."))
        }
    }
}

fn blank_candidate() -> SourceCandidate {
    SourceCandidate {
        id: String::new(), platform: Platform::InternetArchive, title: String::new(), url: String::new(), channel: None, thumbnail: None,
        duration_sec: None, published_at: None, description: None, category: String::new(), query: String::new(), artist_match: 0.0,
        official: false, license: None, license_url: None, processability: Processability::Processable, processability_reason: String::new(),
        rights: RightsStatus::Unknown, rights_note: None, download_url: None, embed_url: None, width: None, height: None, file_size: None,
        mime: None, relevance: 0.0, suggested_timestamps: vec![], local_path: None, validation: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_without_network() {
        crate::i18n::set_lang("en");
        let e = resolve("not a url", Want::Audio).unwrap_err().to_string();
        assert!(e.contains("Invalid link"), "{e}");
        let e = resolve("ftp://x.org/a.mp3", Want::Audio).unwrap_err().to_string();
        assert!(e.contains("Invalid link"), "{e}");
        let e = resolve("https://www.youtube.com/watch?v=dQw4w9WgXcQ", Want::Audio).unwrap_err().to_string();
        assert!(e.contains("YouTube Studio"), "{e}");
        let e = resolve("https://www.youtube.com/@somechannel", Want::Audio).unwrap_err().to_string();
        assert!(e.contains("does not point to a video"), "{e}");
        let e = resolve("https://www.tiktok.com/@a/video/1", Want::Video).unwrap_err().to_string();
        assert!(e.contains("tiktok.com"), "{e}");
        assert_eq!(ext_of("https://a.b/c/My%20Song.MP3?x=1").as_deref(), Some("mp3"));
        assert_eq!(ext_of("https://a.b/c/page"), None);
    }
}
