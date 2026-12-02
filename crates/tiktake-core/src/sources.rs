//! Video Source Engine: validation, authorized collection (download) and priority queue.

use crate::discovery::http;
use crate::ffmpeg::{self, Cancel, MediaInfo};
use crate::models::{Platform, Processability, SourceCandidate};
use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const MAX_DOWNLOAD_BYTES: u64 = 4_000_000_000;

pub fn stable_hash(s: &str) -> String {
    // FNV-1a 64
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Check that a candidate is reachable / readable without downloading it fully.
/// Updates `validation`, dimensions and processability in place.
pub fn validate(c: &mut SourceCandidate, min_duration: f64) {
    match c.platform {
        Platform::LocalFile => {
            let p = PathBuf::from(c.local_path.clone().unwrap_or_else(|| c.url.clone()));
            if !p.is_file() {
                c.processability = Processability::Unavailable;
                c.validation = Some(crate::i18n::t("File not found", "Arquivo não encontrado").into());
                return;
            }
            match ffmpeg::probe(&p) {
                Ok(info) => apply_probe(c, &info, min_duration),
                Err(e) => {
                    c.processability = Processability::Unavailable;
                    c.validation = Some(tr!("Unreadable or unsupported format: {e}", "Formato ilegível ou não suportado: {e}"));
                }
            }
        }
        Platform::Youtube => {
            // With your own copy attached, validate the file like any local file.
            if let Some(p) = c.local_path.clone().map(PathBuf::from) {
                if !p.is_file() {
                    c.processability = Processability::Unavailable;
                    c.validation = Some(crate::i18n::t("Attached file not found", "Arquivo anexado não encontrado").into());
                    return;
                }
                match ffmpeg::probe(&p) {
                    Ok(info) => apply_probe(c, &info, min_duration),
                    Err(e) => {
                        c.processability = Processability::Unavailable;
                        c.validation = Some(tr!("Attached file is unreadable or unsupported: {e}", "Arquivo anexado ilegível ou não suportado: {e}"));
                    }
                }
            } else if c.validation.is_none() {
                c.validation = Some(crate::i18n::t("Video exists on YouTube. Preview only until you attach your own copy of the file.", "O vídeo existe no YouTube. Só preview até você anexar sua cópia do arquivo.").into());
            }
        }
        _ => {
            if c.processability != Processability::Processable {
                return; // preview-only platform link or already unavailable: nothing to check
            }
            if c.platform == Platform::InternetArchive && c.download_url.is_none() {
                if let Err(e) = crate::discovery::archive::inspect(c) {
                    c.processability = Processability::Unavailable;
                    c.validation = Some(tr!("Could not read the item's file list: {e}", "Não foi possível ler a lista de arquivos do item: {e}"));
                    return;
                }
            }
            let Some(url) = c.download_url.clone() else {
                c.processability = Processability::Unavailable;
                c.validation = Some(crate::i18n::t("No downloadable file", "Nenhum arquivo para baixar").into());
                return;
            };
            match head(&url) {
                Ok((status, ctype, len)) => {
                    if !(200..400).contains(&status) {
                        c.processability = Processability::Unavailable;
                        c.validation = Some(tr!("Source answered HTTP {status}", "A fonte respondeu HTTP {status}"));
                        return;
                    }
                    let ct = ctype.clone().unwrap_or_default();
                    let looks_video = ct.starts_with("video/") || ct.contains("ogg") || ct.contains("octet-stream") || ct.contains("matroska") || ct.is_empty();
                    if !looks_video {
                        c.processability = Processability::Unavailable;
                        c.validation = Some(tr!("Not a video file (content-type {ct})", "Não é um arquivo de vídeo (content-type {ct})"));
                        return;
                    }
                    if let Some(l) = len {
                        c.file_size = Some(l);
                        if l > MAX_DOWNLOAD_BYTES {
                            c.processability = Processability::Unavailable;
                            c.validation = Some(tr!("File too large ({:.1} GB)", "Arquivo grande demais ({:.1} GB)", l as f64 / 1e9));
                            return;
                        }
                    }
                    if let Some(d) = c.duration_sec {
                        if d < min_duration {
                            c.processability = Processability::Unavailable;
                            c.validation = Some(tr!("Too short ({d:.0}s) for a {min_duration:.0}s highlight", "Curto demais ({d:.0}s) para um highlight de {min_duration:.0}s"));
                            return;
                        }
                    }
                    if let Some(h) = c.height {
                        if h < 240 {
                            c.processability = Processability::Unavailable;
                            c.validation = Some(tr!("Resolution too low ({h}p)", "Resolução baixa demais ({h}p)"));
                            return;
                        }
                    }
                    c.validation = Some(format!("{}{}", crate::i18n::t("Reachable", "Acessível"), len.map(|l| format!(", {:.1} MB", l as f64 / 1e6)).unwrap_or_default()));
                }
                Err(e) => {
                    c.processability = Processability::Unavailable;
                    c.validation = Some(tr!("Unreachable: {e}", "Inacessível: {e}"));
                }
            }
        }
    }
}

fn apply_probe(c: &mut SourceCandidate, info: &MediaInfo, min_duration: f64) {
    c.duration_sec = Some(info.duration);
    c.width = Some(info.display_width);
    c.height = Some(info.display_height);
    c.file_size = Some(info.size);
    if !info.has_video {
        c.processability = Processability::Unavailable;
        c.validation = Some(crate::i18n::t("No video stream", "Sem stream de vídeo").into());
    } else if info.duration < min_duration {
        c.processability = Processability::Unavailable;
        c.validation = Some(tr!("Too short ({:.0}s) for a {:.0}s highlight", "Curto demais ({:.0}s) para um highlight de {:.0}s", info.duration, min_duration));
    } else if info.display_height.min(info.display_width) < 240 {
        c.processability = Processability::Unavailable;
        c.validation = Some(tr!("Resolution too low ({}x{})", "Resolução baixa demais ({}x{})", info.display_width, info.display_height));
    } else {
        c.validation = Some(format!(
            "OK · {}x{} · {:.0} fps · {} · {}",
            info.display_width,
            info.display_height,
            info.fps,
            ffmpeg::fmt_ts(info.duration),
            info.video_codec.clone().unwrap_or_default()
        ));
    }
}

pub(crate) fn head(url: &str) -> Result<(u16, Option<String>, Option<u64>)> {
    let client = http();
    let r = client.head(url).send();
    let resp = match r {
        Ok(r) if r.status().as_u16() != 405 && r.status().as_u16() != 403 => r,
        _ => client.get(url).header("Range", "bytes=0-0").send()?,
    };
    let status = resp.status().as_u16();
    let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).map(|s| s.to_lowercase());
    let len = resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit('/').next())
        .and_then(|s| s.parse().ok())
        .or_else(|| resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|s| s.parse().ok()));
    Ok((status, ct, len))
}

/// Make the candidate's media available locally. This is a technical check only:
/// the source must offer a file (local path or download URL).
pub fn collect(c: &mut SourceCandidate, cache_dir: &Path, cancel: &Cancel, mut progress: impl FnMut(f32)) -> Result<PathBuf> {
    if c.processability == Processability::PreviewOnly {
        bail!("{}", c.processability_reason.clone());
    }
    if let Some(p) = c.local_path.clone() {
        if Path::new(&p).is_file() {
            progress(1.0);
            return Ok(PathBuf::from(p));
        }
    }
    let url = c.download_url.clone().context(crate::i18n::t("the source does not offer a file to download", "a fonte não oferece um arquivo para baixar"))?;
    let ext = url.split('?').next().and_then(|u| u.rsplit('.').next()).filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("mp4").to_lowercase();
    std::fs::create_dir_all(cache_dir)?;
    let dest = cache_dir.join(format!("{}.{}", stable_hash(&url), ext));
    if dest.is_file() && ffmpeg::probe(&dest).map(|i| i.has_video).unwrap_or(false) {
        progress(1.0);
        c.local_path = Some(dest.to_string_lossy().into());
        return Ok(dest);
    }
    download(&url, &dest, cancel, &mut progress)?;
    let info = ffmpeg::probe(&dest).context(crate::i18n::t("downloaded file is not readable media", "o arquivo baixado não é uma mídia legível"))?;
    apply_probe(c, &info, 0.0);
    c.local_path = Some(dest.to_string_lossy().into());
    Ok(dest)
}

pub fn download(url: &str, dest: &Path, cancel: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<()> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(crate::discovery::USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(None)
        .build()?;
    let mut resp = client.get(url).send()?;
    if !resp.status().is_success() {
        bail!("{}", tr!("download failed: HTTP {}", "falha no download: HTTP {}", resp.status()));
    }
    let total = resp.content_length();
    if total.map(|t| t > MAX_DOWNLOAD_BYTES).unwrap_or(false) {
        bail!(crate::i18n::t("file too large", "arquivo grande demais"));
    }
    let part = dest.with_extension("part");
    let mut f = std::fs::File::create(&part)?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    loop {
        if cancel.is_cancelled() {
            drop(f);
            let _ = std::fs::remove_file(&part);
            bail!("cancelled");
        }
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])?;
        done += n as u64;
        if done > MAX_DOWNLOAD_BYTES {
            drop(f);
            let _ = std::fs::remove_file(&part);
            bail!(crate::i18n::t("file too large", "arquivo grande demais"));
        }
        if let Some(t) = total {
            progress((done as f64 / t as f64) as f32);
        }
    }
    f.flush()?;
    drop(f);
    std::fs::rename(&part, dest)?;
    progress(1.0);
    Ok(())
}

/// Order processable candidates: quality, artist confidence, category diversity.
pub fn priority_queue(cands: &[SourceCandidate], max: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..cands.len()).filter(|&i| cands[i].processability == Processability::Processable).collect();
    let q = |c: &SourceCandidate| {
        let res = c.height.map(|h| (h.min(1080) as f32) / 1080.0).unwrap_or(0.5);
        let user = (matches!(c.platform, Platform::LocalFile | Platform::DirectUrl) || c.local_path.is_some()) as u8 as f32;
        0.4 * res + 0.3 * c.artist_match + 0.2 * user + 0.1 * c.relevance
    };
    // Sources clearly about the artist (or provided by you) come before loosely related ones.
    let strong = |c: &SourceCandidate| c.artist_match >= 0.8 || c.local_path.is_some() || matches!(c.platform, Platform::LocalFile | Platform::DirectUrl);
    idx.sort_by(|&a, &b| {
        strong(&cands[b]).cmp(&strong(&cands[a])).then(q(&cands[b]).partial_cmp(&q(&cands[a])).unwrap_or(std::cmp::Ordering::Equal))
    });
    // Diversity: penalise repeating a category before every category got one slot.
    let mut out = Vec::new();
    let mut used_cats: Vec<String> = Vec::new();
    let mut rest = Vec::new();
    let mut weak = Vec::new();
    for i in idx {
        if !strong(&cands[i]) {
            weak.push(i);
        } else if !used_cats.contains(&cands[i].category) || matches!(cands[i].platform, Platform::LocalFile | Platform::DirectUrl) {
            used_cats.push(cands[i].category.clone());
            out.push(i);
        } else {
            rest.push(i);
        }
    }
    out.extend(rest);
    out.extend(weak);
    out.truncate(max);
    out
}
