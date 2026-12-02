//! AI Visual Analysis Engine (local).
//!
//! Frames are decoded by FFmpeg at a low analysis resolution and streamed as
//! raw RGB through a pipe; every metric is computed here in Rust:
//! motion, sharpness (variance of Laplacian), exposure, contrast,
//! colourfulness (Hasler–Süsstrunk), skin-tone presence (person / close-up proxy),
//! a column saliency profile (motion + edges + skin) used for subject tracking,
//! colour-histogram scene-cut detection, and audio RMS energy.

pub mod audio;
pub mod frame;

use crate::ffmpeg::{self, s, Cancel, MediaInfo};
use anyhow::Result;
use frame::{FrameAnalyzer, FrameMetrics};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoAnalysis {
    pub path: String,
    pub info: MediaInfo,
    pub fps: f64,
    pub width: usize,
    pub height: usize,
    pub frames: Vec<FrameMetrics>,
    /// Scene-cut timestamps (seconds).
    pub cuts: Vec<f64>,
    /// Audio energy 0..1 per `audio_step` seconds (empty when no audio).
    pub audio: Vec<f32>,
    pub audio_step: f64,
    pub target_aspect: f64,
    /// Start of the analysed range in the source (0 for a whole-file analysis).
    /// Frame / cut / audio timestamps are always absolute source times.
    pub offset: f64,
}

impl VideoAnalysis {
    pub fn duration(&self) -> f64 {
        self.info.duration
    }
    pub fn frame_index(&self, t: f64) -> usize {
        (((t - self.offset).max(0.0) * self.fps).round() as usize).min(self.frames.len().saturating_sub(1))
    }
    pub fn frames_in(&self, a: f64, b: f64) -> &[FrameMetrics] {
        if self.frames.is_empty() {
            return &[];
        }
        let (a, b) = ((a - self.offset).max(0.0), (b - self.offset).max(0.0));
        let i = ((a * self.fps).ceil() as usize).min(self.frames.len() - 1);
        let j = ((b * self.fps).floor() as usize).min(self.frames.len() - 1).max(i);
        &self.frames[i..=j]
    }
    pub fn audio_at(&self, t: f64) -> f32 {
        if self.audio.is_empty() {
            return 0.0;
        }
        let i = (((t - self.offset).max(0.0) / self.audio_step) as usize).min(self.audio.len() - 1);
        self.audio[i]
    }
    pub fn audio_mean(&self, a: f64, b: f64) -> f32 {
        if self.audio.is_empty() {
            return 0.0;
        }
        let i = ((a - self.offset).max(0.0) / self.audio_step) as usize;
        let j = (((b - self.offset).max(0.0) / self.audio_step) as usize).min(self.audio.len());
        if j <= i {
            return self.audio_at(a);
        }
        self.audio[i..j].iter().sum::<f32>() / (j - i) as f32
    }
}

/// Pick an analysis frame rate that keeps long videos fast.
pub fn analysis_fps(duration: f64) -> f64 {
    if duration > 3600.0 {
        1.0
    } else if duration > 1200.0 {
        2.0
    } else {
        4.0
    }
}

/// Analyse a video. `progress` receives real progress (frames decoded / expected).
pub fn analyze(path: &Path, target_aspect: f64, cancel: &Cancel, progress: impl FnMut(f32)) -> Result<VideoAnalysis> {
    analyze_range(path, target_aspect, None, cancel, progress)
}

/// Analyse only `range` (start, end) of the file — used when editing a single take.
pub fn analyze_range(path: &Path, target_aspect: f64, range: Option<(f64, f64)>, cancel: &Cancel, mut progress: impl FnMut(f32)) -> Result<VideoAnalysis> {
    let info = ffmpeg::probe(path)?;
    if !info.has_video {
        anyhow::bail!("no video stream");
    }
    let (offset, span) = match range {
        Some((a, b)) => {
            let a = a.clamp(0.0, info.duration.max(0.0));
            let b = b.clamp(a, info.duration.max(a));
            (a, (b - a).max(0.1))
        }
        None => (0.0, info.duration),
    };
    let seek: Vec<String> = if range.is_some() { vec![s("-ss"), format!("{offset:.3}"), s("-t"), format!("{span:.3}")] } else { vec![] };
    let fps = analysis_fps(span);
    let dw = info.display_width.max(2) as f64;
    let dh = info.display_height.max(2) as f64;
    // Analysis grid: 256 px on the long side of a landscape frame.
    let (w, h) = if dw >= dh {
        (256usize, (((256.0 * dh / dw) / 2.0).round() as usize * 2).max(16))
    } else {
        ((((256.0 * dw / dh) / 2.0).round() as usize * 2).max(16), 256usize)
    };
    let expected = (span * fps).max(1.0);
    let mut args: Vec<String> = seek.clone();
    args.extend([
        s("-i"),
        path.to_string_lossy().into(),
        s("-an"),
        s("-sn"),
        s("-vf"),
        format!("fps={fps},scale={w}:{h}:flags=area,format=rgb24"),
        s("-f"),
        s("rawvideo"),
        s("pipe:1"),
    ]);
    let mut analyzer = FrameAnalyzer::new(w, h, target_aspect);
    let mut frames = Vec::with_capacity(expected as usize + 8);
    let frame_bytes = w * h * 3;
    // Video decode = 85% of the work, audio = 15%.
    ffmpeg::stream_raw(&args, frame_bytes, cancel, |buf| {
        let t = offset + frames.len() as f64 / fps;
        frames.push(analyzer.process(buf, t));
        if frames.len() % 8 == 0 {
            progress((0.85 * (frames.len() as f64 / expected).min(1.0)) as f32);
        }
        true
    })?;
    let cuts = frame::detect_cuts(&mut frames);
    progress(0.86);
    let (audio, audio_step) = if info.has_audio { audio::energy_curve_range(path, range.map(|_| (offset, span)), cancel).unwrap_or_default() } else { (vec![], 0.25) };
    progress(1.0);
    Ok(VideoAnalysis {
        path: path.to_string_lossy().into(),
        info,
        fps,
        width: w,
        height: h,
        frames,
        cuts,
        audio,
        audio_step: if audio_step > 0.0 { audio_step } else { 0.25 },
        target_aspect,
        offset,
    })
}
