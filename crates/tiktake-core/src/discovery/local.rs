//! User-provided media: explicit files, a footage folder, and direct URLs.

use super::normalize;
use crate::models::{DirectUrlInput, Platform, Processability, RightsStatus, SourceCandidate};
use anyhow::Result;
use std::path::Path;

pub const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "wmv", "m4v", "mpg", "mpeg", "ts", "ogv", "flv"];

/// Streaming platforms that do not hand the media file to other apps (no official
/// download for third parties). TikTake never scrapes or bypasses them; their links are
/// preview / reference only, and you can attach your own copy of the file instead.
const BLOCKED_HOSTS: &[&str] = &["youtube.com", "youtu.be", "tiktok.com", "instagram.com", "twitter.com", "x.com", "facebook.com", "twitch.tv", "vimeo.com", "spotify.com", "soundcloud.com", "netflix.com"];

pub fn is_video_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| VIDEO_EXTS.contains(&e.to_lowercase().as_str())).unwrap_or(false)
}

fn local_candidate(path: &Path, reason: &str) -> SourceCandidate {
    let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video").to_string();
    let p = path.to_string_lossy().to_string();
    SourceCandidate {
        id: format!("local:{}", p),
        platform: Platform::LocalFile,
        title,
        url: p.clone(),
        channel: None,
        thumbnail: None,
        duration_sec: None,
        published_at: None,
        description: None,
        category: "user footage".into(),
        query: String::new(),
        artist_match: 1.0,
        official: false,
        license: Some("User-provided".into()),
        license_url: None,
        processability: Processability::Processable,
        processability_reason: reason.into(),
        rights: RightsStatus::UserProvided,
        rights_note: None,
        download_url: None,
        embed_url: None,
        width: None,
        height: None,
        file_size: std::fs::metadata(path).ok().map(|m| m.len()),
        mime: None,
        relevance: 0.0,
        suggested_timestamps: vec![],
        local_path: Some(p),
        validation: None,
    }
}

pub fn from_files(_artist: &str, files: &[String]) -> Vec<SourceCandidate> {
    files.iter().map(|f| local_candidate(Path::new(f), crate::i18n::t("File provided by you — processed locally.", "Arquivo enviado por você — processado localmente."))).collect()
}

/// Files in the footage folder whose path mentions the artist.
pub fn scan_folder(artist: &str, dir: &str) -> Result<Vec<SourceCandidate>> {
    let a = normalize(artist);
    let compact = a.replace(' ', "");
    let mut out = Vec::new();
    for e in walkdir::WalkDir::new(dir).max_depth(4).into_iter().filter_map(|e| e.ok()) {
        let p = e.path();
        if !e.file_type().is_file() || !is_video_path(p) {
            continue;
        }
        let rel = p.strip_prefix(dir).unwrap_or(p).to_string_lossy().to_string();
        let n = normalize(&rel);
        if n.contains(&a) || n.replace(' ', "").contains(&compact) {
            out.push(local_candidate(p, crate::i18n::t("Found in your footage folder — processed locally.", "Encontrado na sua pasta de footage — processado localmente.")));
        }
    }
    Ok(out)
}

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest.split(['/', '?', '#']).next()?.split('@').last()?.split(':').next()?;
    Some(host.to_lowercase())
}

pub fn is_blocked_platform(url: &str) -> bool {
    host_of(url).map(|h| BLOCKED_HOSTS.iter().any(|b| h == *b || h.ends_with(&format!(".{b}")))).unwrap_or(false)
}

pub fn from_direct_urls(urls: &[DirectUrlInput]) -> Vec<SourceCandidate> {
    urls.iter()
        .filter(|u| !u.url.trim().is_empty())
        .map(|u| {
            let url = u.url.trim().to_string();
            let name = url.rsplit('/').next().unwrap_or("download").split('?').next().unwrap_or("download").to_string();
            let host = host_of(&url).unwrap_or_default();
            let (proc_, reason) = if !url.starts_with("https://") && !url.starts_with("http://") {
                (Processability::Unavailable, crate::i18n::t("Not an http(s) URL.", "Não é uma URL http(s).").to_string())
            } else if is_blocked_platform(&url) {
                (Processability::PreviewOnly, platform_reason(&host))
            } else {
                (Processability::Processable, crate::i18n::t("Direct file link — downloaded and processed locally.", "Link direto de arquivo — baixado e processado localmente.").to_string())
            };
            SourceCandidate {
                id: format!("url:{url}"),
                platform: Platform::DirectUrl,
                title: urlencoding::decode(&name).map(|s| s.into_owned()).unwrap_or(name),
                url: url.clone(),
                channel: host_of(&url),
                thumbnail: None,
                duration_sec: None,
                published_at: None,
                description: None,
                category: "user footage".into(),
                query: String::new(),
                artist_match: 1.0,
                official: false,
                license: None,
                license_url: None,
                processability: proc_,
                processability_reason: reason,
                rights: RightsStatus::UserProvided,
                rights_note: None,
                download_url: if proc_ == Processability::Processable { Some(url) } else { None },
                embed_url: None,
                width: None,
                height: None,
                file_size: None,
                mime: None,
                relevance: 0.0,
                suggested_timestamps: vec![],
                local_path: None,
                validation: None,
            }
        })
        .collect()
}

/// Specific explanation for links to platforms that do not provide the file.
pub fn platform_reason(host: &str) -> String {
    tr!(
        "{host} does not provide the media file to other apps, and TikTake does not bypass platform protections. Use the original page, or add your own copy of the file (Your files) to process it.",
        "{host} não disponibiliza o arquivo de mídia para outros apps, e o TikTake não contorna proteções de plataformas. Use a página original ou adicione sua própria cópia do arquivo (Seus arquivos) para processá-la."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_platforms() {
        assert!(is_blocked_platform("https://www.youtube.com/watch?v=x"));
        assert!(is_blocked_platform("https://youtu.be/x"));
        assert!(is_blocked_platform("https://m.tiktok.com/@a/video/1"));
        assert!(!is_blocked_platform("https://cdn.example.com/a.mp4"));
        let c = from_direct_urls(&[DirectUrlInput { url: "https://youtu.be/abc".into(), rights_confirmed: true }]);
        assert_eq!(c[0].processability, Processability::PreviewOnly);
        assert!(c[0].download_url.is_none());
        // A direct file link no longer needs a rights confirmation to be processed.
        let c = from_direct_urls(&[DirectUrlInput { url: "https://cdn.example.com/a.mp4".into(), rights_confirmed: false }]);
        assert_eq!(c[0].processability, Processability::Processable);
        assert_eq!(c[0].rights, RightsStatus::UserProvided);
        assert_eq!(c[0].download_url.as_deref(), Some("https://cdn.example.com/a.mp4"));
    }
}
