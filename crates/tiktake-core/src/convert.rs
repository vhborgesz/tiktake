//! CONVERT & DOWNLOAD: video → MP4 (H.264/AAC), video → MP3, batch queue, ZIP export.
//! Independent from the highlight generator.

use crate::ffmpeg::{self, s, Cancel};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConvertKind {
    Mp4,
    Mp3,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    High,
    Balanced,
    Small,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConvertJob {
    pub id: String,
    pub input: String,
    pub kind: ConvertKind,
    pub output_dir: String,
    /// Without extension; defaults to the input file stem.
    pub file_name: Option<String>,
    /// Output height (keeps aspect). None = original.
    pub height: Option<u32>,
    /// None = original.
    pub fps: Option<f64>,
    pub quality: Quality,
    /// MP3 bitrate in kbps (128/192/256/320).
    pub bitrate: u32,
}

impl Default for ConvertJob {
    fn default() -> Self {
        Self { id: String::new(), input: String::new(), kind: ConvertKind::Mp4, output_dir: String::new(), file_name: None, height: None, fps: None, quality: Quality::High, bitrate: 320 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    pub output: String,
    pub size: u64,
    pub note: Option<String>,
}

pub fn output_path(job: &ConvertJob) -> PathBuf {
    let stem = job
        .file_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Path::new(&job.input).file_stem().and_then(|s| s.to_str()).unwrap_or("output").to_string());
    let stem = sanitize(&stem);
    let ext = match job.kind {
        ConvertKind::Mp4 => "mp4",
        ConvertKind::Mp3 => "mp3",
    };
    let dir = PathBuf::from(&job.output_dir);
    let mut p = dir.join(format!("{stem}.{ext}"));
    // Never overwrite the input or an existing file.
    let mut k = 1;
    while p.exists() || p == Path::new(&job.input) {
        p = dir.join(format!("{stem} ({k}).{ext}"));
        k += 1;
    }
    p
}

pub fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "output".into() } else { s.chars().take(150).collect() }
}

pub fn run_job(job: &ConvertJob, cancel: &Cancel, progress: impl FnMut(f32)) -> Result<JobResult> {
    let input = Path::new(&job.input);
    if !input.is_file() {
        bail!(crate::i18n::t("input file not found", "arquivo de entrada não encontrado"));
    }
    let info = ffmpeg::probe(input).context(crate::i18n::t("cannot read input", "não foi possível ler a entrada"))?;
    std::fs::create_dir_all(&job.output_dir).context(crate::i18n::t("cannot create destination folder", "não foi possível criar a pasta de destino"))?;
    let out = output_path(job);
    let tmp = out.with_extension(format!("part.{}", out.extension().unwrap().to_string_lossy()));
    let mut note = None;
    let mut args: Vec<String> = vec![s("-i"), job.input.clone()];
    match job.kind {
        ConvertKind::Mp4 => {
            if !info.has_video {
                bail!(crate::i18n::t("input has no video stream", "a entrada não tem stream de vídeo"));
            }
            let mut vf = Vec::new();
            if info.display_width != info.width && info.rotation % 180 == 0 {
                vf.push(format!("scale={}:{},setsar=1", info.display_width, info.display_height));
            }
            if let Some(h) = job.height {
                if h > info.display_height {
                    note = Some(tr!("Upscaled from {}p — quality cannot exceed the source.", "Ampliado de {}p — a qualidade não pode superar a da fonte.", info.display_height));
                }
                vf.push(format!("scale=-2:{}:flags=lanczos", h - h % 2));
            } else {
                vf.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
            }
            if let Some(f) = job.fps {
                vf.push(format!("fps={f}"));
            }
            vf.push("format=yuv420p".into());
            let crf = match job.quality {
                Quality::High => "18",
                Quality::Balanced => "22",
                Quality::Small => "27",
            };
            args.extend([s("-map"), s("0:v:0"), s("-map"), s("0:a:0?"), s("-vf"), vf.join(","), s("-c:v"), s("libx264"), s("-preset"), s("medium"), s("-crf"), s(crf), s("-c:a"), s("aac"), s("-b:a"), s("192k"), s("-movflags"), s("+faststart"), s("-f"), s("mp4")]);
        }
        ConvertKind::Mp3 => {
            if !info.has_audio {
                bail!(crate::i18n::t("input has no audio stream", "a entrada não tem stream de áudio"));
            }
            let br = match job.bitrate {
                128 | 192 | 256 | 320 => job.bitrate,
                _ => 192,
            };
            if let Some(src) = info.audio_bitrate {
                if (src / 1000) < br as u64 {
                    note = Some(tr!("Source audio is ~{} kbps; encoding at {br} kbps does not improve quality.", "O áudio da fonte tem ~{} kbps; codificar em {br} kbps não melhora a qualidade.", src / 1000));
                }
            }
            args.extend([s("-map"), s("0:a:0"), s("-vn"), s("-c:a"), s("libmp3lame"), s("-b:a"), format!("{br}k"), s("-f"), s("mp3")]);
        }
    }
    args.push(tmp.to_string_lossy().into());
    let r = ffmpeg::run_with_progress(&args, info.duration, cancel, progress);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &out)?;
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    Ok(JobResult { output: out.to_string_lossy().into(), size, note })
}

/// Zip files (stored names are de-duplicated). Video is already compressed: store, don't deflate.
pub fn zip_files(files: &[PathBuf], dest: &Path, cancel: &Cancel, mut progress: impl FnMut(f32)) -> Result<u64> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = dest.with_extension("zip.part");
    let f = std::fs::File::create(&tmp)?;
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    let total: u64 = files.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut names = std::collections::HashSet::new();
    for p in files {
        let base = p.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
        let mut name = base.clone();
        let mut k = 1;
        while !names.insert(name.clone()) {
            name = format!("{k}_{base}");
            k += 1;
        }
        z.start_file(name, opts)?;
        let mut r = std::fs::File::open(p)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if cancel.is_cancelled() {
                drop(z);
                let _ = std::fs::remove_file(&tmp);
                bail!("cancelled");
            }
            let n = std::io::Read::read(&mut r, &mut buf)?;
            if n == 0 {
                break;
            }
            z.write_all(&buf[..n])?;
            done += n as u64;
            progress(done as f32 / total as f32);
        }
    }
    z.finish()?;
    std::fs::rename(&tmp, dest)?;
    Ok(std::fs::metadata(dest)?.len())
}
