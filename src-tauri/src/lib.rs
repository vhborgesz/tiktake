//! TikTake desktop shell: Tauri commands over `tiktake-core`.
//! Long-running work runs on worker threads and reports through events:
//! `pipeline://event`, `convert://event`, `job://event`.

mod secrets;

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use tiktake_core::{
    ai::AiConfig,
    convert::{self, ConvertJob},
    db::Db,
    discovery::youtube,
    ffmpeg::{self, Cancel, MediaInfo},
    models::*,
    music, pipeline,
    settings::AppSettings,
    sources,
};

struct AppState {
    db: Arc<Db>,
    data_dir: PathBuf,
    jobs: Mutex<HashMap<String, Cancel>>,
}

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

fn settings(db: &Db) -> AppSettings {
    db.get_setting::<AppSettings>("app").ok().flatten().unwrap_or_default()
}

fn apply_tools_dir(s: &AppSettings) {
    ffmpeg::set_tools_dir(Some(s.ffmpeg_dir.trim()).filter(|d| !d.is_empty()).map(PathBuf::from));
}

fn register(state: &AppState, id: &str) -> Cancel {
    let c = Cancel::new();
    state.jobs.lock().unwrap().insert(id.to_string(), c.clone());
    c
}

fn unregister(app: &AppHandle, id: &str) {
    if let Some(st) = app.try_state::<AppState>() {
        st.jobs.lock().unwrap().remove(id);
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct JobEvent {
    job_id: String,
    kind: String,
    status: String,
    progress: Option<f32>,
    message: String,
    result: Value,
}

fn job_emit(app: &AppHandle, id: &str, kind: &str, status: &str, progress: Option<f32>, message: impl Into<String>, result: Value) {
    let _ = app.emit("job://event", JobEvent { job_id: id.into(), kind: kind.into(), status: status.into(), progress, message: message.into(), result });
}

/// Run a closure on a worker thread as a cancellable job with standard events.
fn spawn_job<F>(app: &AppHandle, state: &AppState, kind: &str, f: F) -> String
where
    F: FnOnce(&AppHandle, &Cancel, &dyn Fn(f32, String)) -> anyhow::Result<Value> + Send + 'static,
{
    let id = uuid::Uuid::new_v4().to_string();
    let cancel = register(state, &id);
    let app2 = app.clone();
    let kind = kind.to_string();
    let id2 = id.clone();
    std::thread::spawn(move || {
        job_emit(&app2, &id2, &kind, "running", Some(0.0), "Starting", Value::Null);
        let last = Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let progress = |p: f32, m: String| {
            let mut l = last.lock().unwrap();
            if l.elapsed().as_millis() >= 120 || p >= 1.0 {
                *l = std::time::Instant::now();
                job_emit(&app2, &id2, &kind, "running", Some(p), m, Value::Null);
            }
        };
        match f(&app2, &cancel, &progress) {
            Ok(v) => job_emit(&app2, &id2, &kind, "done", Some(1.0), "Done", v),
            Err(e) if ffmpeg::is_cancel_error(&e) => job_emit(&app2, &id2, &kind, "cancelled", None, "Cancelled", Value::Null),
            Err(e) => job_emit(&app2, &id2, &kind, "failed", None, err(e), Value::Null),
        }
        unregister(&app2, &id2);
    });
    id
}

// ---------------------------------------------------------------- app / settings

#[tauri::command]
fn app_info(state: State<AppState>) -> Value {
    let (ok, version, path, error) = match ffmpeg::tools() {
        Ok(t) => (true, ffmpeg::version().unwrap_or_default(), t.ffmpeg.to_string_lossy().to_string(), String::new()),
        Err(e) => (false, String::new(), String::new(), e.to_string()),
    };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "dataDir": state.data_dir,
        "ffmpeg": {"ok": ok, "version": version, "path": path, "error": error},
        "viralDisclaimer": tiktake_core::viral::disclaimer(),
        "musicCategories": music::CATEGORIES,
        "discoveryCategories": tiktake_core::discovery::queries::CATEGORIES.iter().map(|(k, l, _)| json!({"key": k, "label": l})).collect::<Vec<_>>(),
    })
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> AppSettings {
    settings(&state.db)
}

#[tauri::command]
fn save_settings(state: State<AppState>, settings: AppSettings) -> Res<AppSettings> {
    state.db.set_setting("app", &settings).map_err(err)?;
    apply_tools_dir(&settings);
    tiktake_core::i18n::set_lang(&settings.language);
    Ok(settings)
}

#[tauri::command]
fn key_status() -> Value {
    json!({ "youtube": secrets::masked("youtube"), "anthropic": secrets::masked("anthropic") })
}

#[tauri::command]
fn set_api_key(provider: String, value: String) -> Res<Value> {
    secrets::set(&provider, &value).map_err(err)?;
    Ok(key_status())
}

#[tauri::command]
fn delete_api_key(provider: String) -> Res<Value> {
    secrets::delete(&provider).map_err(err)?;
    Ok(key_status())
}

// ---------------------------------------------------------------- generation

#[tauri::command]
fn start_generate(app: AppHandle, state: State<AppState>, options: GenerateOptions) -> Res<String> {
    let s = settings(&state.db);
    apply_tools_dir(&s);
    ffmpeg::tools().map_err(err)?;
    let run_id = uuid::Uuid::new_v4().to_string();
    let cancel = register(&state, &run_id);
    let db = state.db.clone();
    let cache = state.data_dir.join("cache");
    let app2 = app.clone();
    let rid = run_id.clone();
    std::thread::spawn(move || {
        let ai = if s.ai_enabled && options.use_ai {
            secrets::get("anthropic").map(|k| AiConfig { api_key: k, model: s.ai_model.clone(), max_requests: s.ai_max_requests })
        } else {
            None
        };
        let ctx = pipeline::Context { db: &db, settings: &s, youtube_key: secrets::get("youtube"), ai, cache_dir: cache };
        // Throttle running-progress events (~10/s per stage) but never drop state changes.
        let last: Mutex<(usize, std::time::Instant)> = Mutex::new((usize::MAX, std::time::Instant::now()));
        pipeline::run(&ctx, &rid, options, &cancel, &|e| {
            if let PipelineEvent::Stage { index, status: StageStatus::Running, .. } = &e {
                let mut l = last.lock().unwrap();
                if l.0 == *index && l.1.elapsed().as_millis() < 100 {
                    return;
                }
                *l = (*index, std::time::Instant::now());
            }
            let _ = app2.emit("pipeline://event", e);
        });
        unregister(&app2, &rid);
    });
    Ok(run_id)
}

#[tauri::command]
fn cancel_job(state: State<AppState>, id: String) -> bool {
    match state.jobs.lock().unwrap().get(&id) {
        Some(c) => {
            c.cancel();
            true
        }
        None => false,
    }
}

#[tauri::command]
fn list_runs(state: State<AppState>) -> Res<Vec<RunSummary>> {
    state.db.runs().map_err(err)
}

#[tauri::command]
fn get_run(state: State<AppState>, run_id: String) -> Res<Value> {
    let summary = state.db.run(&run_id).map_err(err)?;
    let sources = state.db.sources(&run_id).map_err(err)?;
    let highlights = state.db.highlights(Some(&run_id)).map_err(err)?;
    let logs: Vec<Value> = state.db.logs(&run_id).map_err(err)?.into_iter().map(|(t, l, m)| json!({"ts": t, "level": l, "message": m})).collect();
    Ok(json!({"summary": summary, "sources": sources, "highlights": highlights, "logs": logs}))
}

#[tauri::command]
fn list_highlights(state: State<AppState>, run_id: Option<String>) -> Res<Vec<Highlight>> {
    let all = state.db.highlights(run_id.as_deref()).map_err(err)?;
    // Hide entries whose file was removed outside the app.
    Ok(all.into_iter().filter(|h| Path::new(&h.file_path).is_file()).collect())
}

#[tauri::command]
fn delete_highlight(state: State<AppState>, id: String, delete_file: bool) -> Res<()> {
    if delete_file {
        if let Some(h) = state.db.highlight(&id).map_err(err)? {
            let _ = std::fs::remove_file(&h.file_path);
            if let Some(t) = h.thumb_path {
                let _ = std::fs::remove_file(t);
            }
        }
    }
    state.db.delete_highlight(&id).map_err(err)
}

#[tauri::command]
fn rerender_highlight(app: AppHandle, state: State<AppState>, id: String, mode: CropMode) -> Res<String> {
    let h = state.db.highlight(&id).map_err(err)?.ok_or("highlight not found")?;
    let db = state.db.clone();
    let max_h = settings(&db).max_output_height;
    Ok(spawn_job(&app, &state, "rerender", move |_, cancel, progress| {
        let n = pipeline::rerender(&db, &h, mode, max_h, cancel, |p| progress(p, "Rendering".into()))?;
        Ok(serde_json::to_value(n)?)
    }))
}

/// Change a take's start / end. `as_new` keeps the original and adds the edited take next to it.
#[tauri::command]
fn edit_highlight(app: AppHandle, state: State<AppState>, id: String, start: f64, end: f64, as_new: bool) -> Res<String> {
    let h = state.db.highlight(&id).map_err(err)?.ok_or("highlight not found")?;
    let db = state.db.clone();
    let max_h = settings(&db).max_output_height;
    Ok(spawn_job(&app, &state, "edit-take", move |_, cancel, progress| {
        let target = if as_new { pipeline::TakeTarget::New } else { pipeline::TakeTarget::Replace };
        let n = pipeline::render_take(&db, &h, start, end, Some(h.crop_mode).filter(|m| *m != CropMode::Native), max_h, target, cancel, |p| progress(p, "Rendering".into()))?;
        Ok(serde_json::to_value(n)?)
    }))
}

/// Cut a take by hand from a source of a run.
#[tauri::command]
fn create_take(app: AppHandle, state: State<AppState>, run_id: String, source_id: String, start: f64, end: f64, orientation: Orientation) -> Res<String> {
    let src = state.db.source(&run_id, &source_id).map_err(err)?.ok_or("source not found")?;
    let run = state.db.run(&run_id).map_err(err)?;
    let db = state.db.clone();
    let st = settings(&db);
    let artist = run.map(|r| r.artist).unwrap_or_default();
    Ok(spawn_job(&app, &state, "create-take", move |_, cancel, progress| {
        let n = pipeline::manual_take(&db, &st.output_dir, &run_id, &artist, &src, orientation, start, end, st.max_output_height, cancel, |p| progress(p, "Rendering".into()))?;
        Ok(serde_json::to_value(n)?)
    }))
}

/// Copy a produced file to a place the user picked ("Save as…"). Never overwrites the source.
#[tauri::command]
fn copy_file(src: String, dest: String) -> Res<u64> {
    let (s, d) = (Path::new(&src), Path::new(&dest));
    if !s.is_file() {
        return Err(tiktake_core::i18n::t("The file no longer exists.", "O arquivo não existe mais.").into());
    }
    if s.canonicalize().ok() == d.canonicalize().ok() {
        return Ok(std::fs::metadata(s).map(|m| m.len()).unwrap_or(0));
    }
    std::fs::copy(s, d).map_err(err)
}

#[tauri::command]
fn export_highlights(app: AppHandle, state: State<AppState>, ids: Vec<String>, dest_dir: String) -> Res<String> {
    let db = state.db.clone();
    Ok(spawn_job(&app, &state, "export", move |_, cancel, progress| {
        std::fs::create_dir_all(&dest_dir)?;
        let mut out = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            cancel.check()?;
            let h = db.highlight(id)?.ok_or_else(|| anyhow::anyhow!("highlight not found"))?;
            let name = Path::new(&h.file_path).file_name().unwrap().to_owned();
            let mut dest = Path::new(&dest_dir).join(&name);
            let mut k = 1;
            while dest.exists() {
                dest = Path::new(&dest_dir).join(format!("{} ({k}).mp4", Path::new(&name).file_stem().unwrap().to_string_lossy()));
                k += 1;
            }
            std::fs::copy(&h.file_path, &dest)?;
            out.push(dest.to_string_lossy().to_string());
            progress((i + 1) as f32 / ids.len() as f32, format!("Copied {}", name.to_string_lossy()));
        }
        Ok(json!({"files": out, "dir": dest_dir}))
    }))
}

#[tauri::command]
fn export_zip(app: AppHandle, state: State<AppState>, ids: Vec<String>, dest: String, include_manifest: bool) -> Res<String> {
    let db = state.db.clone();
    Ok(spawn_job(&app, &state, "zip", move |_, cancel, progress| {
        let mut files: Vec<PathBuf> = Vec::new();
        let mut hls = Vec::new();
        for id in &ids {
            if let Some(h) = db.highlight(id)? {
                files.push(PathBuf::from(&h.file_path));
                hls.push(h);
            }
        }
        let tmp_manifest = std::env::temp_dir().join(format!("tiktake_manifest_{}.json", uuid::Uuid::new_v4()));
        if include_manifest {
            std::fs::write(&tmp_manifest, serde_json::to_vec_pretty(&json!({"app": "TikTake", "viralScoreDisclaimer": tiktake_core::viral::disclaimer(), "highlights": hls}))?)?;
            let named = tmp_manifest.with_file_name("tiktake_manifest.json");
            let _ = std::fs::rename(&tmp_manifest, &named);
            files.push(named);
        }
        let size = convert::zip_files(&files, Path::new(&dest), cancel, |p| progress(p, "Zipping".into()))?;
        Ok(json!({"path": dest, "size": size}))
    }))
}

#[tauri::command]
fn download_source(app: AppHandle, state: State<AppState>, run_id: String, source_id: String, dest_dir: String) -> Res<String> {
    let mut src = state.db.source(&run_id, &source_id).map_err(err)?.ok_or("source not found")?;
    if src.download_url.is_none() && src.local_path.is_none() {
        return Err(if src.processability == Processability::PreviewOnly { src.processability_reason.clone() } else { tiktake_core::i18n::t("This source does not offer a file to download.", "Esta fonte não oferece um arquivo para baixar.").into() });
    }
    let cache = state.data_dir.join("cache").join("sources");
    Ok(spawn_job(&app, &state, "download", move |_, cancel, progress| {
        let p = sources::collect(&mut src, &cache, cancel, |x| progress(x, "Downloading".into()))?;
        std::fs::create_dir_all(&dest_dir)?;
        let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or("mp4".into());
        let name = format!("{}.{}", convert::sanitize(src.title.trim_end_matches(&format!(".{ext}"))), ext);
        let dest = convert::output_path(&ConvertJob { input: String::new(), output_dir: dest_dir.clone(), file_name: Some(name.trim_end_matches(&format!(".{ext}")).to_string()), kind: if ext == "mp3" { convert::ConvertKind::Mp3 } else { convert::ConvertKind::Mp4 }, ..Default::default() });
        let dest = dest.with_extension(&ext);
        std::fs::copy(&p, &dest)?;
        Ok(json!({"path": dest, "license": src.license, "credit": src.channel, "page": src.url}))
    }))
}

// ---------------------------------------------------------------- convert

#[tauri::command]
fn probe_media(path: String) -> Res<MediaInfo> {
    ffmpeg::probe(Path::new(&path)).map_err(err)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ConvertEvent {
    batch_id: String,
    job_id: String,
    status: String,
    progress: f32,
    overall: f32,
    result: Option<convert::JobResult>,
    error: Option<String>,
    /// "download" | "convert"
    stage: Option<String>,
}

#[tauri::command]
async fn check_media_url(url: String, video: bool) -> Res<tiktake_core::media_url::MediaUrl> {
    tauri::async_runtime::spawn_blocking(move || {
        tiktake_core::media_url::resolve(&url, if video { tiktake_core::media_url::Want::Video } else { tiktake_core::media_url::Want::Audio })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[tauri::command]
fn start_convert(app: AppHandle, state: State<AppState>, jobs: Vec<ConvertJob>) -> Res<String> {
    apply_tools_dir(&settings(&state.db));
    ffmpeg::tools().map_err(err)?;
    let batch = uuid::Uuid::new_v4().to_string();
    let cancel = register(&state, &batch);
    let app2 = app.clone();
    let b = batch.clone();
    let cache = state.data_dir.join("cache");
    std::thread::spawn(move || {
        let n = jobs.len().max(1) as f32;
        let ev_stage = |job: &str, status: &str, p: f32, overall: f32, result: Option<convert::JobResult>, error: Option<String>, stage: Option<&str>| {
            let _ = app2.emit("convert://event", ConvertEvent { batch_id: b.clone(), job_id: job.into(), status: status.into(), progress: p, overall, result, error, stage: stage.map(String::from) });
        };
        let ev = |job: &str, status: &str, p: f32, overall: f32, result: Option<convert::JobResult>, error: Option<String>| ev_stage(job, status, p, overall, result, error, None);
        for (i, job) in jobs.iter().enumerate() {
            if cancel.is_cancelled() {
                ev(&job.id, "cancelled", 0.0, i as f32 / n, None, None);
                continue;
            }
            ev(&job.id, "running", 0.0, i as f32 / n, None, None);
            let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
            let r = convert::run_job_any(job, &cache, &cancel, |p, stage| {
                if last.elapsed().as_millis() >= 120 {
                    last = std::time::Instant::now();
                    ev_stage(&job.id, "running", p, (i as f32 + p) / n, None, None, Some(stage));
                }
            });
            match r {
                Ok(res) => ev(&job.id, "done", 1.0, (i + 1) as f32 / n, Some(res), None),
                Err(e) if ffmpeg::is_cancel_error(&e) => ev(&job.id, "cancelled", 0.0, (i + 1) as f32 / n, None, None),
                Err(e) => ev(&job.id, "failed", 0.0, (i + 1) as f32 / n, None, Some(err(e))),
            }
        }
        ev("", "batchDone", 1.0, 1.0, None, None);
        unregister(&app2, &b);
    });
    Ok(batch)
}

// ---------------------------------------------------------------- music

#[tauri::command]
fn list_tracks(state: State<AppState>) -> Res<Vec<MusicTrack>> {
    state.db.tracks().map_err(err)
}

#[tauri::command]
fn scan_music(app: AppHandle, state: State<AppState>, dir: String, files: Option<Vec<String>>) -> Res<String> {
    apply_tools_dir(&settings(&state.db));
    ffmpeg::tools().map_err(err)?;
    let db = state.db.clone();
    Ok(spawn_job(&app, &state, "music", move |_, cancel, progress| {
        let list: Vec<PathBuf> = match files {
            Some(f) if !f.is_empty() => f.into_iter().map(PathBuf::from).collect(),
            _ => walkdir::WalkDir::new(&dir).max_depth(5).into_iter().filter_map(|e| e.ok()).map(|e| e.into_path()).filter(|p| music::is_audio_path(p)).collect(),
        };
        let (mut added, mut skipped, mut failed) = (0, 0, Vec::new());
        for (i, p) in list.iter().enumerate() {
            cancel.check()?;
            let ps = p.to_string_lossy().to_string();
            progress(i as f32 / list.len().max(1) as f32, format!("Analyzing {}", p.file_name().unwrap_or_default().to_string_lossy()));
            if db.track_by_path(&ps)?.is_some() {
                skipped += 1;
                continue;
            }
            match music::analyze_track(p, cancel) {
                Ok(t) => {
                    db.save_track(&t)?;
                    added += 1;
                }
                Err(e) if ffmpeg::is_cancel_error(&e) => return Err(e),
                Err(e) => failed.push(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        Ok(json!({"found": list.len(), "added": added, "skipped": skipped, "failed": failed}))
    }))
}

#[tauri::command]
fn add_manual_track(state: State<AppState>, title: String, artist: Option<String>, category: String, bpm: Option<f32>, reference: Option<String>, moods: Vec<String>) -> Res<MusicTrack> {
    if title.trim().is_empty() {
        return Err("Title is required".into());
    }
    let t = music::manual_track(title.trim(), artist.filter(|a| !a.trim().is_empty()), &category, bpm, reference.filter(|r| !r.trim().is_empty()), moods);
    state.db.save_track(&t).map_err(err)?;
    Ok(t)
}

#[tauri::command]
fn delete_track(state: State<AppState>, id: String) -> Res<()> {
    state.db.delete_track(&id).map_err(err)
}

#[tauri::command]
async fn test_youtube_key() -> Res<String> {
    let key = secrets::get("youtube").ok_or_else(|| tiktake_core::i18n::t("No YouTube key saved yet.", "Nenhuma chave do YouTube salva ainda.").to_string())?;
    tauri::async_runtime::spawn_blocking(move || youtube::check_key(&key))
        .await
        .map_err(err)?
        .map(|_| tiktake_core::i18n::t("YouTube key works.", "A chave do YouTube funciona.").to_string())
        .map_err(err)
}

#[tauri::command]
async fn youtube_trending(region: String) -> Res<Vec<Value>> {
    let key = secrets::get("youtube").ok_or("Add a YouTube Data API key in Settings to load YouTube music trends.")?;
    tauri::async_runtime::spawn_blocking(move || youtube::trending_music(&key, &region))
        .await
        .map_err(err)?
        .map(|v| v.into_iter().map(|(t, c, u)| json!({"title": t, "channel": c, "url": u})).collect())
        .map_err(err)
}

// ---------------------------------------------------------------- entry

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db = Arc::new(Db::open(&data_dir.join("tiktake.db"))?);
            apply_tools_dir(&settings(&db));
            tiktake_core::i18n::set_lang(&settings(&db).language);
            app.manage(AppState { db, data_dir, jobs: Mutex::new(HashMap::new()) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            get_settings,
            save_settings,
            key_status,
            set_api_key,
            delete_api_key,
            start_generate,
            cancel_job,
            list_runs,
            get_run,
            list_highlights,
            delete_highlight,
            edit_highlight,
            create_take,
            copy_file,
            rerender_highlight,
            export_highlights,
            export_zip,
            download_source,
            probe_media,
            start_convert,
            check_media_url,
            list_tracks,
            scan_music,
            add_manual_track,
            delete_track,
            youtube_trending,
            test_youtube_key
        ])
        .run(tauri::generate_context!())
        .expect("error while running TikTake");
}
