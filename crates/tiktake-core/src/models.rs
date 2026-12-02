//! Shared data model. Everything is serialized in camelCase for the React UI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Youtube,
    WikimediaCommons,
    InternetArchive,
    DirectUrl,
    LocalFile,
}

impl Platform {
    pub fn label(&self) -> &'static str {
        match self {
            Platform::Youtube => "YouTube",
            Platform::WikimediaCommons => "Wikimedia Commons",
            Platform::InternetArchive => "Internet Archive",
            Platform::DirectUrl => "Direct URL",
            Platform::LocalFile => "Local file",
        }
    }
}

/// Whether TikTake can technically obtain and read the media file.
/// This is purely technical: copyright / license information lives in [`RightsStatus`]
/// and never blocks processing on its own.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Processability {
    /// The file is available (local file, or offered for download by the source) and can be processed.
    Processable,
    /// The platform offers no official way to obtain the file (e.g. YouTube): preview, timestamps
    /// and opening at the source only, unless you attach your own copy of the file.
    PreviewOnly,
    /// Legacy value stored by runs made before v0.2 (license-gated). Not produced any more.
    Unverified,
    /// Source is gone, inaccessible, too short or in an unsupported format.
    Unavailable,
}

/// What is known about the usage rights of a source. Informational only:
/// it is shown to the user and written to the manifest, but it is not a processing gate.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RightsStatus {
    /// The source declares an open license (Creative Commons, public domain...). Declared, not legally verified.
    Licensed,
    /// You supplied the file or link; you are responsible for having the right to use it.
    UserProvided,
    /// No license information at the source. This is missing information, not a restriction.
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedTimestamp {
    pub start: f64,
    pub end: Option<f64>,
    pub label: String,
    /// Where the suggestion comes from (e.g. "chapters in video description").
    pub basis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceCandidate {
    pub id: String,
    pub platform: Platform,
    pub title: String,
    /// Canonical page of the media (watch page, file page, item page, local path).
    pub url: String,
    pub channel: Option<String>,
    pub thumbnail: Option<String>,
    pub duration_sec: Option<f64>,
    pub published_at: Option<String>,
    pub description: Option<String>,
    /// Discovery category that produced this result (live, interview, ...).
    pub category: String,
    pub query: String,
    /// 0..1 — how confidently the item is about the requested artist.
    pub artist_match: f32,
    pub official: bool,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub processability: Processability,
    pub processability_reason: String,
    #[serde(default)]
    pub rights: RightsStatus,
    /// Known concerns about the rights (e.g. looks like a re-upload). Informational.
    #[serde(default)]
    pub rights_note: Option<String>,
    pub download_url: Option<String>,
    pub embed_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub file_size: Option<u64>,
    pub mime: Option<String>,
    /// Final ranking score 0..1.
    pub relevance: f32,
    pub suggested_timestamps: Vec<SuggestedTimestamp>,
    /// Filled after the file is collected.
    pub local_path: Option<String>,
    pub validation: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    Vertical,
    Square,
    Horizontal,
}

impl Orientation {
    /// width / height
    pub fn aspect(&self) -> f64 {
        match self {
            Orientation::Vertical => 9.0 / 16.0,
            Orientation::Square => 1.0,
            Orientation::Horizontal => 16.0 / 9.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VisualStyle {
    Auto,
    Energetic,
    Cinematic,
    Dark,
    Closeups,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AudioMode {
    /// Keep the source audio (AAC).
    Original,
    /// No audio track — add the music in the editor.
    Mute,
    /// Mix the best matching track from the user's local music library.
    MixRecommended,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CropMode {
    /// Subject-tracked dynamic crop.
    Tracked,
    /// Whole frame fitted over a blurred, zoomed copy of itself.
    FitBlur,
    /// Source already matches target aspect: scale only.
    Native,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectUrlInput {
    pub url: String,
    /// Kept for compatibility with older clients; no longer required to process a URL.
    #[serde(default)]
    pub rights_confirmed: bool,
}

/// A YouTube link used as a project source, optionally with your own copy of the video file
/// (for example downloaded from YouTube Studio) so it can be processed.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct YoutubeSourceInput {
    pub url: String,
    pub file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenerateOptions {
    pub artist: String,
    pub count: usize,
    pub min_duration: f64,
    pub max_duration: f64,
    pub max_output_height: u32,
    pub orientation: Orientation,
    /// Discovery categories to search (empty = all).
    pub categories: Vec<String>,
    pub style: VisualStyle,
    pub audio_mode: AudioMode,
    pub local_files: Vec<String>,
    pub direct_urls: Vec<DirectUrlInput>,
    /// YouTube links used as sources (metadata + preview; processed when a file is attached).
    pub youtube_sources: Vec<YoutubeSourceInput>,
    /// Skip online discovery: use only the files and links given above.
    pub only_provided: bool,
    /// Max authorized sources downloaded + analysed in one run.
    pub max_sources: usize,
    pub use_ai: bool,
    pub output_dir: Option<String>,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            artist: String::new(),
            count: 5,
            min_duration: 15.0,
            max_duration: 30.0,
            max_output_height: 1920,
            orientation: Orientation::Horizontal,
            categories: vec![],
            style: VisualStyle::Auto,
            audio_mode: AudioMode::Original,
            local_files: vec![],
            direct_urls: vec![],
            youtube_sources: vec![],
            only_provided: false,
            max_sources: 6,
            use_ai: false,
            output_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScoreComponent {
    pub key: String,
    pub label: String,
    pub value: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicRecommendation {
    pub track_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub path: Option<String>,
    pub bpm: Option<f32>,
    pub category: String,
    pub match_score: f32,
    pub reason: String,
    /// Suggested start offset inside the track (strongest impact point).
    pub suggested_offset: Option<f64>,
    pub metadata_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Highlight {
    pub id: String,
    pub run_id: String,
    pub index: usize,
    pub artist: String,
    pub source_id: String,
    pub source_title: String,
    pub source_url: String,
    pub source_platform: Platform,
    pub source_path: String,
    pub start: f64,
    pub end: f64,
    pub duration: f64,
    pub file_path: String,
    pub thumb_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub crop_mode: CropMode,
    pub crop_note: Option<String>,
    pub viral_score: u32,
    pub score_breakdown: Vec<ScoreComponent>,
    pub justification: String,
    pub ai_note: Option<String>,
    pub music: Vec<MusicRecommendation>,
    pub tags: Vec<String>,
    pub metrics: WindowMetrics,
    pub created_at: String,
}

/// Aggregated analysis metrics for a time window (all 0..1 unless noted).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WindowMetrics {
    pub motion: f32,
    pub sharpness: f32,
    pub exposure: f32,
    pub brightness: f32,
    pub colorfulness: f32,
    pub presence: f32,
    pub audio_energy: f32,
    pub hook: f32,
    /// cuts per second
    pub cut_rate: f32,
    pub consistency: f32,
    pub vertical_fit: f32,
    pub quality: f32,
    pub score: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StageStatus {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
}

pub const STAGES: [&str; 12] = [
    "Searching for artist",
    "Discovering videos",
    "Validating sources",
    "Collecting footage",
    "Analyzing footage",
    "Detecting highlights",
    "Selecting best moments",
    "Creating clips",
    "Matching music",
    "Calculating Viral Score",
    "Exporting results",
    "Completed",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "type")]
pub enum PipelineEvent {
    Stage {
        run_id: String,
        index: usize,
        name: String,
        status: StageStatus,
        /// Real progress 0..1 within the stage, None when indeterminate.
        progress: Option<f32>,
        message: String,
    },
    Log {
        run_id: String,
        level: String,
        message: String,
    },
    Sources {
        run_id: String,
        sources: Vec<SourceCandidate>,
    },
    Highlight {
        run_id: String,
        highlight: Highlight,
    },
    Finished {
        run_id: String,
        summary: RunSummary,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub run_id: String,
    pub artist: String,
    pub status: String,
    pub sources_found: usize,
    pub sources_processable: usize,
    pub sources_processed: usize,
    pub highlights: usize,
    pub requested: usize,
    pub output_dir: String,
    pub notes: Vec<String>,
    pub errors: Vec<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MusicTrack {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub path: Option<String>,
    pub duration: Option<f64>,
    pub bpm: Option<f32>,
    pub bpm_confidence: f32,
    pub energy: f32,
    pub brightness: f32,
    pub bass: f32,
    pub dynamics: f32,
    pub onset_density: f32,
    pub impact_points: Vec<f64>,
    pub category: String,
    pub moods: Vec<String>,
    pub manual: bool,
    pub reference: Option<String>,
    pub added_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pipeline_event_fields_are_camel_case() {
        let e = PipelineEvent::Log { run_id: "r".into(), level: "info".into(), message: "m".into() };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["type"], "log");
        assert_eq!(v["runId"], "r");
    }
}
