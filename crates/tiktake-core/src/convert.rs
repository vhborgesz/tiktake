//! CONVERT: video → MP4 (H.264/AAC), video → MP3, audio → MP4 (still image or
//! generated background, optional waveform), batch queue, ZIP export.
//! Inputs are local files, or media URLs resolved by [`crate::media_url`].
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
    /// Audio (MP3, WAV, M4A…) → MP4 with a still image (or the default background).
    AudioToMp4,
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
    /// AudioToMp4: output width (height comes from `height`). None = 1920.
    pub width: Option<u32>,
    /// AudioToMp4: cover / background image. None = TikTake's default background.
    pub image: Option<String>,
    /// AudioToMp4: draw an animated waveform over the background.
    pub waveform: bool,
    /// Media URL to fetch first (direct file, Internet Archive or Wikimedia Commons).
    /// When set, `input` is filled with the downloaded file.
    pub input_url: Option<String>,
}

impl Default for ConvertJob {
    fn default() -> Self {
        Self { id: String::new(), input: String::new(), kind: ConvertKind::Mp4, output_dir: String::new(), file_name: None, height: None, fps: None, quality: Quality::High, bitrate: 320, width: None, image: None, waveform: false, input_url: None }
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
        ConvertKind::Mp4 | ConvertKind::AudioToMp4 => "mp4",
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
    let info = ffmpeg::probe(input).map_err(|_| anyhow::anyhow!(crate::i18n::t("This file is not a readable audio or video file (damaged, incomplete or unsupported format).", "Este arquivo não é um áudio ou vídeo legível (danificado, incompleto ou formato não suportado).")))?;
    if info.duration <= 0.05 {
        bail!(crate::i18n::t("The file has no playable duration (empty or incomplete).", "O arquivo não tem duração reproduzível (vazio ou incompleto)."));
    }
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
        ConvertKind::AudioToMp4 => {
            if !info.has_audio {
                bail!(crate::i18n::t("This file has no audio track to put in the video.", "Este arquivo não tem faixa de áudio para colocar no vídeo."));
            }
            let w = job.width.unwrap_or(1920).clamp(320, 3840) / 2 * 2;
            let h = job.height.unwrap_or(1080).clamp(320, 3840) / 2 * 2;
            let still = tmp.with_extension("still.png");
            match job.image.as_deref().filter(|p| !p.trim().is_empty()) {
                Some(img) => compose_cover(Path::new(img), w, h, &still)?,
                None => default_background(w, h, &still)?,
            }
            let fps = if job.waveform { 24 } else { 6 };
            args = vec![s("-loop"), s("1"), s("-framerate"), fps.to_string(), s("-i"), still.to_string_lossy().into(), s("-i"), job.input.clone()];
            if job.waveform {
                let wh = (h as f32 * 0.24) as u32 / 2 * 2;
                args.extend([
                    s("-filter_complex"),
                    format!("[1:a:0]aformat=channel_layouts=mono,showwaves=s={w}x{wh}:mode=cline:scale=sqrt:draw=full:colors=0xff2d3d:rate={fps},format=yuva420p,colorchannelmixer=aa=0.85[wv];[0:v][wv]overlay=0:(main_h-overlay_h)/2:format=auto,format=yuv420p[v]"),
                    s("-map"), s("[v]"),
                ]);
            } else {
                args.extend([s("-map"), s("0:v"), s("-vf"), s("format=yuv420p"), s("-tune"), s("stillimage")]);
            }
            let crf = match job.quality {
                Quality::High => "20",
                Quality::Balanced => "24",
                Quality::Small => "28",
            };
            args.extend([
                s("-map"), s("1:a:0"), s("-c:v"), s("libx264"), s("-preset"), s("veryfast"), s("-crf"), s(crf), s("-r"), fps.to_string(),
                s("-c:a"), s("aac"), s("-b:a"), s("192k"), s("-t"), format!("{:.3}", info.duration), s("-shortest"), s("-movflags"), s("+faststart"), s("-f"), s("mp4"),
            ]);
            note = Some(tr!("{w}×{h} · {}", "{w}×{h} · {}", if job.image.as_deref().map(|s| !s.is_empty()).unwrap_or(false) { crate::i18n::t("your image", "sua imagem") } else { crate::i18n::t("default background", "fundo padrão") }) + if job.waveform { crate::i18n::t(" · animated waveform", " · ondas sonoras animadas") } else { "" });
        }
        ConvertKind::Mp3 => {
            if !info.has_audio {
                bail!(crate::i18n::t("This video has no audio track, so there is nothing to convert to MP3.", "Este vídeo não tem faixa de áudio, então não há o que converter para MP3."));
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
    let _ = std::fs::remove_file(tmp.with_extension("still.png"));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // Never report an empty or unreadable file as a success.
    let ok = ffmpeg::probe(&tmp).map(|i| i.duration > 0.05 && (i.has_audio || i.has_video)).unwrap_or(false);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        bail!(crate::i18n::t("FFmpeg finished but the output is not a valid media file.", "O FFmpeg terminou, mas a saída não é um arquivo de mídia válido."));
    }
    std::fs::rename(&tmp, &out)?;
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    Ok(JobResult { output: out.to_string_lossy().into(), size, note })
}

/// TikTake's default background: a soft red glow on near-black, rendered once.
pub fn default_background(w: u32, h: u32, out: &Path) -> Result<()> {
    let glow = "pow(max(0\\,1-hypot(X-W*0.5\\,(Y-H*0.58)*1.25)/(W*0.62))\\,2.2)";
    let vf = format!("geq=r='11+95*{glow}':g='11+16*{glow}':b='15+24*{glow}',noise=alls=3:allf=u");
    ffmpeg::run_simple(&[s("-f"), s("lavfi"), s("-i"), format!("color=c=black:s={w}x{h}:d=1,format=rgb24"), s("-vf"), vf, s("-frames:v"), s("1"), out.to_string_lossy().into()])
}

/// Fit the user's image inside the frame over a blurred, darkened copy of itself.
pub fn compose_cover(img: &Path, w: u32, h: u32, out: &Path) -> Result<()> {
    if !img.is_file() {
        bail!(crate::i18n::t("The selected image was not found.", "A imagem selecionada não foi encontrada."));
    }
    let info = ffmpeg::probe(img).ok().filter(|i| i.has_video && i.width > 0);
    if info.is_none() {
        bail!(crate::i18n::t("The selected image could not be read (use JPG, PNG or WEBP).", "Não foi possível ler a imagem selecionada (use JPG, PNG ou WEBP)."));
    }
    let fc = format!(
        "[0:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=40,eq=brightness=-0.18:saturation=1.1[bg];\
         [0:v]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,format=rgb24"
    );
    ffmpeg::run_simple(&[s("-i"), img.to_string_lossy().into(), s("-filter_complex"), fc, s("-frames:v"), s("1"), out.to_string_lossy().into()])
        .context(crate::i18n::t("could not prepare the image", "não foi possível preparar a imagem"))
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

/// Run a job whose input may be a URL: resolve it (see [`crate::media_url`]),
/// download to `cache_dir`, convert, then delete the temporary download.
/// `progress(fraction, stage)` — stage is "download" or "convert".
pub fn run_job_any(job: &ConvertJob, cache_dir: &Path, cancel: &Cancel, mut progress: impl FnMut(f32, &str)) -> Result<JobResult> {
    let Some(url) = job.input_url.as_deref().filter(|u| !u.trim().is_empty()) else {
        return run_job(job, cancel, |p| progress(p, "convert"));
    };
    progress(0.0, "download");
    let want = if job.kind == ConvertKind::Mp4 { crate::media_url::Want::Video } else { crate::media_url::Want::Audio };
    let m = crate::media_url::resolve(url, want)?;
    let file = crate::media_url::download(&m, &cache_dir.join("url-downloads"), cancel, &mut |p| progress(p * 0.5, "download"))?;
    let mut j = job.clone();
    j.input = file.to_string_lossy().into_owned();
    if j.file_name.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
        let t = m.title.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(m.title.clone());
        j.file_name = Some(t);
    }
    let r = run_job(&j, cancel, |p| progress(0.5 + p * 0.5, "convert"));
    let _ = std::fs::remove_file(&file);
    let mut r = r?;
    let src = tr!("Source: {} ({})", "Origem: {} ({})", m.page_url, m.note);
    r.note = Some(match r.note { Some(n) => format!("{n} · {src}"), None => src });
    Ok(r)
}
