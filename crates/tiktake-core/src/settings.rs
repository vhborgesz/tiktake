//! Application settings (non-secret). API keys live in the OS credential store,
//! never here.

use crate::models::{AudioMode, GenerateOptions, Orientation, VisualStyle};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub output_dir: String,
    pub footage_dir: String,
    pub music_dir: String,
    pub ffmpeg_dir: String,
    // generation defaults
    pub count: usize,
    pub min_duration: f64,
    pub max_duration: f64,
    pub max_output_height: u32,
    pub orientation: Orientation,
    pub style: VisualStyle,
    pub audio_mode: AudioMode,
    pub max_sources: usize,
    // convert defaults
    pub convert_quality: String,
    pub mp3_bitrate: u32,
    // discovery
    pub use_youtube: bool,
    pub use_commons: bool,
    pub use_archive: bool,
    pub max_youtube_queries: usize,
    pub youtube_region: String,
    // AI (paid) — disabled unless the user turns it on
    pub ai_enabled: bool,
    pub ai_model: String,
    pub ai_max_requests: usize,
    /// "auto" (system), "en" or "pt-BR".
    pub language: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
        let videos = std::path::Path::new(&home).join("Videos").join("TikTake");
        Self {
            output_dir: videos.to_string_lossy().into(),
            footage_dir: String::new(),
            music_dir: String::new(),
            ffmpeg_dir: String::new(),
            count: 5,
            min_duration: 15.0,
            max_duration: 30.0,
            max_output_height: 1920,
            orientation: Orientation::Horizontal,
            style: VisualStyle::Auto,
            audio_mode: AudioMode::Original,
            max_sources: 6,
            convert_quality: "high".into(),
            mp3_bitrate: 320,
            use_youtube: true,
            use_commons: true,
            use_archive: true,
            max_youtube_queries: 6,
            youtube_region: "US".into(),
            ai_enabled: false,
            ai_model: crate::ai::DEFAULT_MODEL.into(),
            ai_max_requests: 10,
            language: "auto".into(),
        }
    }
}

impl AppSettings {
    pub fn default_options(&self, artist: &str) -> GenerateOptions {
        GenerateOptions {
            artist: artist.into(),
            count: self.count,
            min_duration: self.min_duration,
            max_duration: self.max_duration,
            max_output_height: self.max_output_height,
            orientation: self.orientation,
            style: self.style,
            audio_mode: self.audio_mode,
            max_sources: self.max_sources,
            ..Default::default()
        }
    }
}
