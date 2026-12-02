//! Clip rendering (cut + crop + H.264/AAC MP4) and thumbnails.

use crate::crop::{filter_graph, CropPlan};
use crate::ffmpeg::{self, s, Cancel};
use crate::models::AudioMode;
use anyhow::Result;
use std::path::Path;

pub struct RenderJob<'a> {
    pub source: &'a Path,
    pub start: f64,
    pub duration: f64,
    pub plan: &'a CropPlan,
    pub audio_mode: AudioMode,
    pub source_has_audio: bool,
    pub source_fps: f64,
    /// (music file, offset seconds) when mixing a recommended track.
    pub music: Option<(&'a Path, f64)>,
    pub output: &'a Path,
}

pub fn render(job: &RenderJob, cancel: &Cancel, progress: impl FnMut(f32)) -> Result<()> {
    let mut args: Vec<String> = vec![s("-ss"), format!("{:.3}", job.start), s("-t"), format!("{:.3}", job.duration), s("-i"), job.source.to_string_lossy().into()];
    let use_music = job.audio_mode == AudioMode::MixRecommended && job.music.is_some();
    if let Some((m, off)) = job.music.filter(|_| use_music) {
        args.extend([s("-ss"), format!("{:.3}", off.max(0.0)), s("-i"), m.to_string_lossy().into()]);
    }
    let mut graph = filter_graph(job.plan);
    let fade_start = (job.duration - 1.0).max(0.0);
    if use_music {
        graph.push_str(&format!(";[1:a]atrim=0:{d:.3},asetpts=PTS-STARTPTS,afade=t=in:d=0.15,afade=t=out:st={fade_start:.3}:d=1,aresample=48000[a]", d = job.duration));
    }
    args.extend([s("-filter_complex"), graph, s("-map"), s("[v]")]);
    if use_music {
        args.extend([s("-map"), s("[a]")]);
    } else if job.audio_mode != AudioMode::Mute && job.source_has_audio {
        args.extend([s("-map"), s("0:a:0?")]);
    }
    // Cap frame rate at 60 and keep the source rate otherwise.
    if job.source_fps > 60.5 {
        args.extend([s("-r"), s("60")]);
    }
    args.extend([
        s("-c:v"), s("libx264"), s("-preset"), s("medium"), s("-crf"), s("18"), s("-profile:v"), s("high"), s("-pix_fmt"), s("yuv420p"),
    ]);
    if use_music || (job.audio_mode != AudioMode::Mute && job.source_has_audio) {
        args.extend([s("-c:a"), s("aac"), s("-b:a"), s("192k"), s("-ar"), s("48000")]);
    } else {
        args.push(s("-an"));
    }
    args.extend([s("-t"), format!("{:.3}", job.duration), s("-movflags"), s("+faststart"), job.output.to_string_lossy().into()]);
    ffmpeg::run_with_progress(&args, job.duration, cancel, progress)
}

pub fn thumbnail(video: &Path, at: f64, out: &Path) -> Result<()> {
    ffmpeg::run_simple(&[
        s("-ss"), format!("{at:.2}"), s("-i"), video.to_string_lossy().into(), s("-frames:v"), s("1"), s("-vf"), s("scale=360:-2"), s("-q:v"), s("4"), out.to_string_lossy().into(),
    ])
}

/// Extract a few downscaled JPEG frames (for the optional multimodal AI step).
pub fn sample_frames(video: &Path, times: &[f64], dir: &Path, prefix: &str) -> Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut out = Vec::new();
    for (i, t) in times.iter().enumerate() {
        let p = dir.join(format!("{prefix}_{i}.jpg"));
        ffmpeg::run_simple(&[s("-ss"), format!("{t:.2}"), s("-i"), video.to_string_lossy().into(), s("-frames:v"), s("1"), s("-vf"), s("scale=512:-2"), s("-q:v"), s("5"), p.to_string_lossy().into()])?;
        out.push(p);
    }
    Ok(out)
}
