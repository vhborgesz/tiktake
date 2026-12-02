import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ---------- types (mirror crates/tiktake-core/src/models.rs) ----------
export type Platform = "youtube" | "wikimediaCommons" | "internetArchive" | "directUrl" | "localFile";
/** Technical only: can the file be obtained and read? ("unverified" only appears in runs from older versions.) */
export type Processability = "processable" | "previewOnly" | "unverified" | "unavailable";
/** Informational only — never a processing gate. */
export type RightsStatus = "licensed" | "userProvided" | "unknown";
export type Orientation = "vertical" | "square" | "horizontal";
export type VisualStyle = "auto" | "energetic" | "cinematic" | "dark" | "closeups";
export type AudioMode = "original" | "mute" | "mixRecommended";
export type CropMode = "tracked" | "fitBlur" | "native";
export type StageStatus = "pending" | "running" | "done" | "skipped" | "failed";

export interface SuggestedTimestamp { start: number; end: number | null; label: string; basis: string }

export interface SourceCandidate {
  id: string; platform: Platform; title: string; url: string; channel: string | null; thumbnail: string | null;
  durationSec: number | null; publishedAt: string | null; description: string | null; category: string; query: string;
  artistMatch: number; official: boolean; license: string | null; licenseUrl: string | null;
  processability: Processability; processabilityReason: string; rights: RightsStatus; rightsNote: string | null; downloadUrl: string | null; embedUrl: string | null;
  width: number | null; height: number | null; fileSize: number | null; mime: string | null; relevance: number;
  suggestedTimestamps: SuggestedTimestamp[]; localPath: string | null; validation: string | null;
}

export interface DirectUrlInput { url: string; rightsConfirmed?: boolean }
export interface YoutubeSourceInput { url: string; file: string | null }

export interface GenerateOptions {
  artist: string; count: number; minDuration: number; maxDuration: number; maxOutputHeight: number;
  orientation: Orientation; categories: string[]; style: VisualStyle; audioMode: AudioMode;
  localFiles: string[]; directUrls: DirectUrlInput[]; youtubeSources: YoutubeSourceInput[]; onlyProvided: boolean; maxSources: number; useAi: boolean; outputDir: string | null;
}

export interface ScoreComponent { key: string; label: string; value: number; weight: number }
export interface MusicRecommendation {
  trackId: string; title: string; artist: string | null; path: string | null; bpm: number | null; category: string;
  matchScore: number; reason: string; suggestedOffset: number | null; metadataOnly: boolean;
}
export interface WindowMetrics {
  motion: number; sharpness: number; exposure: number; brightness: number; colorfulness: number; presence: number;
  audioEnergy: number; hook: number; cutRate: number; consistency: number; verticalFit: number; quality: number; score: number;
}
export interface Highlight {
  id: string; runId: string; index: number; artist: string; sourceId: string; sourceTitle: string; sourceUrl: string;
  sourcePlatform: Platform; sourcePath: string; start: number; end: number; duration: number; filePath: string;
  thumbPath: string | null; width: number; height: number; cropMode: CropMode; cropNote: string | null;
  viralScore: number; scoreBreakdown: ScoreComponent[]; justification: string; aiNote: string | null;
  music: MusicRecommendation[]; tags: string[]; metrics: WindowMetrics; createdAt: string;
}
export interface RunSummary {
  runId: string; artist: string; status: string; sourcesFound: number; sourcesProcessable: number; sourcesProcessed: number;
  highlights: number; requested: number; outputDir: string; notes: string[]; errors: string[]; startedAt: string; finishedAt: string | null;
}
export type PipelineEvent =
  | { type: "stage"; runId: string; index: number; name: string; status: StageStatus; progress: number | null; message: string }
  | { type: "log"; runId: string; level: string; message: string }
  | { type: "sources"; runId: string; sources: SourceCandidate[] }
  | { type: "highlight"; runId: string; highlight: Highlight }
  | { type: "finished"; runId: string; summary: RunSummary };

export interface MusicTrack {
  id: string; title: string; artist: string | null; path: string | null; duration: number | null; bpm: number | null;
  bpmConfidence: number; energy: number; brightness: number; bass: number; dynamics: number; onsetDensity: number;
  impactPoints: number[]; category: string; moods: string[]; manual: boolean; reference: string | null; addedAt: string;
}

export interface AppSettings {
  outputDir: string; footageDir: string; musicDir: string; ffmpegDir: string;
  count: number; minDuration: number; maxDuration: number; maxOutputHeight: number; orientation: Orientation;
  style: VisualStyle; audioMode: AudioMode; maxSources: number; convertQuality: string; mp3Bitrate: number;
  useYoutube: boolean; useCommons: boolean; useArchive: boolean; maxYoutubeQueries: number; youtubeRegion: string;
  aiEnabled: boolean; aiModel: string; aiMaxRequests: number; language: string;
}

export interface AppInfo {
  version: string; dataDir: string; ffmpeg: { ok: boolean; version: string; path: string; error: string };
  viralDisclaimer: string; musicCategories: string[]; discoveryCategories: { key: string; label: string }[];
}

export interface MediaInfo {
  path: string; duration: number; size: number; format: string; hasVideo: boolean; hasAudio: boolean; width: number; height: number;
  displayWidth: number; displayHeight: number; fps: number; videoCodec: string | null; audioCodec: string | null; audioBitrate: number | null;
}

export type ConvertKind = "mp4" | "mp3" | "audioToMp4";
export interface ConvertJob {
  id: string; input: string; kind: ConvertKind; outputDir: string; fileName: string | null; height: number | null;
  fps: number | null; quality: "high" | "balanced" | "small"; bitrate: number;
  /** audioToMp4 */ width?: number | null; image?: string | null; waveform?: boolean;
  /** Fetch this URL first (direct file, Internet Archive, Wikimedia Commons). */ inputUrl?: string | null;
}
export interface MediaUrl {
  source: "direct" | "internetArchive" | "wikimediaCommons"; title: string; downloadUrl: string; pageUrl: string;
  size: number | null; mime: string | null; license: string | null; note: string;
}
export interface ConvertEvent {
  batchId: string; jobId: string; status: "running" | "done" | "failed" | "cancelled" | "batchDone"; progress: number; overall: number;
  result: { output: string; size: number; note: string | null } | null; error: string | null; stage?: "download" | "convert" | null;
}
export interface JobEvent { jobId: string; kind: string; status: "running" | "done" | "failed" | "cancelled"; progress: number | null; message: string; result: any }

export type KeyStatus = { youtube: string | null; anthropic: string | null };

// ---------- commands ----------
export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  keyStatus: () => invoke<KeyStatus>("key_status"),
  setApiKey: (provider: "youtube" | "anthropic", value: string) => invoke<KeyStatus>("set_api_key", { provider, value }),
  deleteApiKey: (provider: "youtube" | "anthropic") => invoke<KeyStatus>("delete_api_key", { provider }),
  startGenerate: (options: GenerateOptions) => invoke<string>("start_generate", { options }),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  listRuns: () => invoke<RunSummary[]>("list_runs"),
  getRun: (runId: string) => invoke<{ summary: RunSummary | null; sources: SourceCandidate[]; highlights: Highlight[]; logs: { ts: string; level: string; message: string }[] }>("get_run", { runId }),
  listHighlights: (runId?: string) => invoke<Highlight[]>("list_highlights", { runId: runId ?? null }),
  deleteHighlight: (id: string, deleteFile: boolean) => invoke<void>("delete_highlight", { id, deleteFile }),
  rerenderHighlight: (id: string, mode: CropMode) => invoke<string>("rerender_highlight", { id, mode }),
  editHighlight: (id: string, start: number, end: number, asNew: boolean) => invoke<string>("edit_highlight", { id, start, end, asNew }),
  createTake: (runId: string, sourceId: string, start: number, end: number, orientation: Orientation) => invoke<string>("create_take", { runId, sourceId, start, end, orientation }),
  copyFile: (src: string, dest: string) => invoke<number>("copy_file", { src, dest }),
  exportHighlights: (ids: string[], destDir: string) => invoke<string>("export_highlights", { ids, destDir }),
  exportZip: (ids: string[], dest: string, includeManifest: boolean) => invoke<string>("export_zip", { ids, dest, includeManifest }),
  downloadSource: (runId: string, sourceId: string, destDir: string) => invoke<string>("download_source", { runId, sourceId, destDir }),
  probeMedia: (path: string) => invoke<MediaInfo>("probe_media", { path }),
  startConvert: (jobs: ConvertJob[]) => invoke<string>("start_convert", { jobs }),
  checkMediaUrl: (url: string, video: boolean) => invoke<MediaUrl>("check_media_url", { url, video }),
  listTracks: () => invoke<MusicTrack[]>("list_tracks"),
  scanMusic: (dir: string, files?: string[]) => invoke<string>("scan_music", { dir, files: files ?? null }),
  addManualTrack: (t: { title: string; artist: string | null; category: string; bpm: number | null; reference: string | null; moods: string[] }) => invoke<MusicTrack>("add_manual_track", t),
  deleteTrack: (id: string) => invoke<void>("delete_track", { id }),
  testYoutubeKey: () => invoke<string>("test_youtube_key"),
  youtubeTrending: (region: string) => invoke<{ title: string; channel: string; url: string }[]>("youtube_trending", { region }),
};

export const onPipeline = (cb: (e: PipelineEvent) => void): Promise<UnlistenFn> => listen<PipelineEvent>("pipeline://event", (e) => cb(e.payload));
export const onConvert = (cb: (e: ConvertEvent) => void): Promise<UnlistenFn> => listen<ConvertEvent>("convert://event", (e) => cb(e.payload));
export const onJob = (cb: (e: JobEvent) => void): Promise<UnlistenFn> => listen<JobEvent>("job://event", (e) => cb(e.payload));

/** Default generation options from the saved settings. */
export const optionsFromSettings = (s: AppSettings, aiKey: boolean): GenerateOptions => ({
  artist: "", count: s.count, minDuration: s.minDuration, maxDuration: s.maxDuration, maxOutputHeight: s.maxOutputHeight,
  orientation: s.orientation, categories: [], style: s.style, audioMode: s.audioMode, maxSources: s.maxSources,
  useAi: s.aiEnabled && aiKey, outputDir: null, localFiles: [], directUrls: [], youtubeSources: [], onlyProvided: false,
});

const YT_RE = /^(?:https?:\/\/)?(?:www\.|m\.|music\.)?(?:youtube\.com\/(?:watch\?(?:.*&)?v=|shorts\/|embed\/|live\/|v\/)|youtube-nocookie\.com\/embed\/|youtu\.be\/)([A-Za-z0-9_-]{11})(?:[?&#/].*)?$/i;
/** YouTube video id, or null when the text is not a YouTube video link. */
export const youtubeId = (url: string) => YT_RE.exec(url.trim())?.[1] ?? null;
export const isHttpUrl = (u: string) => /^https?:\/\/[^\s/$.?#].[^\s]*$/i.test(u.trim());

export const fileSrc = (p: string | null | undefined) => (p ? convertFileSrc(p) : undefined);

/** Wait for a job started with spawn_job to finish. */
export function waitJob(id: string, onProgress?: (e: JobEvent) => void): Promise<JobEvent> {
  return new Promise((resolve, reject) => {
    let un: UnlistenFn | undefined;
    onJob((e) => {
      if (e.jobId !== id) return;
      onProgress?.(e);
      if (e.status === "done") { un?.(); resolve(e); }
      else if (e.status === "failed" || e.status === "cancelled") { un?.(); reject(new Error(e.message)); }
    }).then((u) => (un = u));
  });
}
