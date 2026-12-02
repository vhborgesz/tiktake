//! Automation pipeline: 12 stages, real progress, cancellation, per-source fault tolerance.

use crate::ai::{self, AiConfig};
use crate::analysis::{self, VideoAnalysis};
use crate::crop;
use crate::db::Db;
use crate::discovery::{self, DiscoveryConfig};
use crate::ffmpeg::{self, fmt_ts, is_cancel_error, Cancel};
use crate::highlights::{self, Candidate};
use crate::models::*;
use crate::music;
use crate::render::{self, RenderJob};
use crate::settings::AppSettings;
use crate::sources;
use crate::viral;
use std::path::{Path, PathBuf};

pub struct Context<'a> {
    pub db: &'a Db,
    pub settings: &'a AppSettings,
    pub youtube_key: Option<String>,
    pub ai: Option<AiConfig>,
    pub cache_dir: PathBuf,
}

struct Reporter<'a> {
    run_id: String,
    emit: &'a dyn Fn(PipelineEvent),
    db: &'a Db,
    summary: RunSummary,
}

impl<'a> Reporter<'a> {
    fn stage(&self, i: usize, status: StageStatus, progress: Option<f32>, msg: impl Into<String>) {
        (self.emit)(PipelineEvent::Stage {
            run_id: self.run_id.clone(),
            index: i,
            name: STAGES[i].into(),
            status,
            progress,
            message: msg.into(),
        });
    }
    fn log(&self, level: &str, msg: impl Into<String>) {
        let m = msg.into();
        let _ = self.db.log(&self.run_id, level, &m);
        (self.emit)(PipelineEvent::Log { run_id: self.run_id.clone(), level: level.into(), message: m });
    }
    fn error(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.log("error", m.clone());
        self.summary.errors.push(m);
    }
    fn note(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.log("info", m.clone());
        self.summary.notes.push(m);
    }
}

fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let n = n.trim_matches('_').to_string();
    if n.is_empty() { "artist".into() } else { n.chars().take(40).collect() }
}

/// Run the full pipeline. Never panics on source failures; returns the final summary.
pub fn run(ctx: &Context, run_id: &str, opts: GenerateOptions, cancel: &Cancel, emit: &dyn Fn(PipelineEvent)) -> RunSummary {
    let started = chrono::Local::now();
    let mut rep = Reporter {
        run_id: run_id.into(),
        emit,
        db: ctx.db,
        summary: RunSummary {
            run_id: run_id.into(),
            artist: opts.artist.trim().into(),
            status: "running".into(),
            requested: opts.count,
            started_at: started.to_rfc3339(),
            ..Default::default()
        },
    };
    let _ = ctx.db.save_run(&rep.summary);
    let result = run_inner(ctx, &mut rep, &opts, cancel, started);
    match result {
        Ok(()) => rep.summary.status = "completed".into(),
        Err(e) if is_cancel_error(&e) => {
            rep.summary.status = "cancelled".into();
            rep.log("warn", "Run cancelled by user");
        }
        Err(e) => {
            rep.summary.status = "failed".into();
            rep.error(format!("{e:#}"));
        }
    }
    rep.summary.finished_at = Some(chrono::Local::now().to_rfc3339());
    let _ = ctx.db.save_run(&rep.summary);
    (rep.emit)(PipelineEvent::Finished { run_id: run_id.into(), summary: rep.summary.clone() });
    rep.summary
}

struct Collected {
    source: SourceCandidate,
    path: PathBuf,
}

fn run_inner(ctx: &Context, rep: &mut Reporter, opts: &GenerateOptions, cancel: &Cancel, started: chrono::DateTime<chrono::Local>) -> anyhow::Result<()> {
    let artist = opts.artist.trim().to_string();
    if artist.is_empty() && opts.local_files.is_empty() {
        anyhow::bail!("Type an artist name (or add your own footage).");
    }
    let (min_d, max_d) = (opts.min_duration.clamp(3.0, 180.0), opts.max_duration.clamp(3.0, 180.0).max(opts.min_duration));
    ffmpeg::tools()?; // fail early with a clear message when FFmpeg is missing

    // 0 — Searching for artist (query planning)
    rep.stage(0, StageStatus::Running, None, format!("Planning searches for {artist}"));
    let year: i32 = started.format("%Y").to_string().parse().unwrap_or(2026);
    let plan = discovery::queries::build(&artist, &opts.categories, year);
    rep.log("info", format!("{} targeted queries planned, e.g. \"{}\"", plan.len(), plan.first().map(|p| p.query.as_str()).unwrap_or("")));
    rep.stage(0, StageStatus::Done, Some(1.0), format!("{} targeted queries", plan.len()));
    cancel.check()?;

    // 1 — Discovering videos
    rep.stage(1, StageStatus::Running, Some(0.0), "Searching sources");
    let dcfg = DiscoveryConfig {
        youtube_api_key: ctx.youtube_key.clone(),
        max_youtube_queries: ctx.settings.max_youtube_queries,
        use_youtube: ctx.settings.use_youtube,
        use_commons: ctx.settings.use_commons,
        use_archive: ctx.settings.use_archive,
        footage_dir: Some(ctx.settings.footage_dir.clone()),
    };
    let report = discovery::discover(&artist, &opts.categories, &opts.direct_urls, &opts.local_files, &dcfg, cancel, |p, m| rep.stage(1, StageStatus::Running, Some(p), m))?;
    for n in &report.notes {
        rep.note(n.clone());
    }
    for e in &report.errors {
        rep.error(e.clone());
    }
    let mut cands = report.candidates;
    rep.summary.sources_found = cands.len();
    rep.stage(1, StageStatus::Done, Some(1.0), format!("{} source(s) found", cands.len()));
    cancel.check()?;

    // 2 — Validating sources
    rep.stage(2, StageStatus::Running, Some(0.0), "Checking availability, format and permissions");
    let n = cands.len().max(1);
    for i in 0..cands.len() {
        cancel.check()?;
        let needs = matches!(cands[i].processability, Processability::Processable) || cands[i].platform == Platform::Youtube;
        if needs {
            sources::validate(&mut cands[i], min_d);
            // Poster frame for the user's own files (remote sources carry their own thumbnail URL).
            if cands[i].platform == Platform::LocalFile && cands[i].processability == Processability::Processable && cands[i].thumbnail.is_none() {
                let src = PathBuf::from(cands[i].local_path.clone().unwrap_or_else(|| cands[i].url.clone()));
                let thumb = ctx.cache_dir.join("thumbs").join(format!("{}.jpg", sources::stable_hash(&src.to_string_lossy())));
                let _ = std::fs::create_dir_all(thumb.parent().unwrap());
                let at = cands[i].duration_sec.map(|d| (d * 0.2).min(10.0)).unwrap_or(1.0);
                if thumb.is_file() || render::thumbnail(&src, at, &thumb).is_ok() {
                    cands[i].thumbnail = Some(thumb.to_string_lossy().into());
                }
            }
        } else if cands[i].validation.is_none() {
            cands[i].validation = Some("Not validated: not authorized for processing.".into());
        }
        rep.stage(2, StageStatus::Running, Some((i + 1) as f32 / n as f32), format!("Validated {}", cands[i].title));
    }
    let processable = cands.iter().filter(|c| c.processability == Processability::Processable).count();
    rep.summary.sources_processable = processable;
    let _ = ctx.db.save_sources(&rep.run_id, &cands);
    (rep.emit)(PipelineEvent::Sources { run_id: rep.run_id.clone(), sources: cands.clone() });
    let count = |p: Processability| cands.iter().filter(|c| c.processability == p).count();
    let (preview, unverified, unavailable) = (count(Processability::PreviewOnly), count(Processability::Unverified), count(Processability::Unavailable));
    for c in cands.iter().filter(|c| c.processability == Processability::Unavailable && matches!(c.platform, Platform::LocalFile | Platform::DirectUrl)) {
        rep.log("warn", format!("Skipped \"{}\": {}", c.title, c.validation.clone().unwrap_or_default()));
    }
    rep.stage(2, StageStatus::Done, Some(1.0), format!("{processable} processable · {preview} preview-only · {unverified} unverified · {unavailable} unavailable"));

    if processable == 0 {
        let preview = cands.iter().filter(|c| c.processability == Processability::PreviewOnly).count();
        let with_ts = cands.iter().filter(|c| !c.suggested_timestamps.is_empty()).count();
        rep.note(format!(
            "No authorized footage to process. {preview} source(s) are available for preview only{}. Add your own files or a licensed source to generate MP4 highlights.",
            if with_ts > 0 { format!(" ({with_ts} with suggested timestamps from chapters)") } else { String::new() }
        ));
        for i in 3..11 {
            rep.stage(i, StageStatus::Skipped, None, "No authorized footage");
        }
        rep.stage(11, StageStatus::Done, Some(1.0), "Completed — sources listed for preview only");
        return Ok(());
    }

    // 3 — Collecting authorized footage
    rep.stage(3, StageStatus::Running, Some(0.0), "Collecting authorized files");
    let queue = sources::priority_queue(&cands, opts.max_sources.max(1));
    let mut collected: Vec<Collected> = Vec::new();
    let qn = queue.len().max(1) as f32;
    for (k, &i) in queue.iter().enumerate() {
        cancel.check()?;
        let title = cands[i].title.clone();
        let base = k as f32 / qn;
        let r = sources::collect(&mut cands[i], &ctx.cache_dir.join("sources"), cancel, |p| rep.stage(3, StageStatus::Running, Some(base + p / qn), format!("Collecting {title}")));
        match r {
            Ok(p) => collected.push(Collected { source: cands[i].clone(), path: p }),
            Err(e) if is_cancel_error(&e) => return Err(e),
            Err(e) => rep.error(format!("Could not collect \"{title}\": {e:#}")),
        }
    }
    let _ = ctx.db.save_sources(&rep.run_id, &cands);
    if collected.is_empty() {
        for i in 4..11 {
            rep.stage(i, StageStatus::Skipped, None, "No footage collected");
        }
        rep.stage(3, StageStatus::Failed, None, "No file could be collected");
        rep.stage(11, StageStatus::Done, Some(1.0), "Completed without highlights");
        return Ok(());
    }
    rep.stage(3, StageStatus::Done, Some(1.0), format!("{} file(s) ready", collected.len()));

    // 4 — Analyzing footage
    rep.stage(4, StageStatus::Running, Some(0.0), "Extracting frames and measuring");
    let aspect = opts.orientation.aspect();
    let mut analyses: Vec<(usize, VideoAnalysis)> = Vec::new();
    let total_dur: f64 = collected.iter().map(|c| c.source.duration_sec.unwrap_or(60.0).max(1.0)).sum();
    let mut done_dur = 0.0;
    for (ci, c) in collected.iter().enumerate() {
        cancel.check()?;
        let d = c.source.duration_sec.unwrap_or(60.0).max(1.0);
        let title = c.source.title.clone();
        let r = analysis::analyze(&c.path, aspect, cancel, |p| {
            rep.stage(4, StageStatus::Running, Some(((done_dur + d * p as f64) / total_dur) as f32), format!("Analyzing {title}"))
        });
        done_dur += d;
        match r {
            Ok(a) => {
                rep.log("info", format!("{}: {} frames @ {} fps, {} scene cuts, audio: {}", title, a.frames.len(), a.fps, a.cuts.len(), if a.audio.is_empty() { "none" } else { "yes" }));
                analyses.push((ci, a));
            }
            Err(e) if is_cancel_error(&e) => return Err(e),
            Err(e) => rep.error(format!("Analysis failed for \"{title}\": {e:#}")),
        }
    }
    rep.summary.sources_processed = analyses.len();
    rep.stage(4, StageStatus::Done, Some(1.0), format!("{} video(s) analysed", analyses.len()));

    // 5 — Detecting highlights
    rep.stage(5, StageStatus::Running, Some(0.0), "Scoring candidate windows");
    let mut all: Vec<Candidate> = Vec::new();
    let an = analyses.len().max(1) as f32;
    for (k, (ci, a)) in analyses.iter().enumerate() {
        cancel.check()?;
        let c = highlights::candidates(a, *ci, min_d, max_d, opts.style);
        let ok = c.iter().filter(|x| x.rejected.is_none()).count();
        rep.log("info", format!("{}: {} windows evaluated, {} pass the quality bar", collected[*ci].source.title, c.len(), ok));
        all.extend(c);
        rep.stage(5, StageStatus::Running, Some((k + 1) as f32 / an), "Scoring candidate windows");
    }
    let passing = all.iter().filter(|c| c.rejected.is_none()).count();
    rep.stage(5, StageStatus::Done, Some(1.0), format!("{passing} candidate moments above the quality bar"));

    // 6 — Selecting best moments (+ optional AI re-ranking)
    rep.stage(6, StageStatus::Running, None, "Selecting diverse best moments");
    let pool = if ctx.ai.is_some() && opts.use_ai { opts.count * 2 } else { opts.count };
    let mut chosen = highlights::select(all, pool);
    let mut ai_notes: Vec<Option<String>> = vec![None; chosen.len()];
    if let (Some(cfg), true) = (&ctx.ai, opts.use_ai) {
        let budget = cfg.max_requests.min(chosen.len());
        rep.log("info", format!("AI re-ranking {} candidate(s) with {} (max {} requests)", budget, cfg.model, cfg.max_requests));
        for (k, c) in chosen.iter_mut().enumerate().take(budget) {
            cancel.check()?;
            let src = &collected[c.source].path;
            let d = c.end - c.start;
            let times = [c.start + d * 0.15, c.start + d * 0.5, c.start + d * 0.85];
            let frames = render::sample_frames(src, &times, &ctx.cache_dir.join("ai"), &format!("{}_{k}", rep.run_id));
            match frames.and_then(|f| ai::rate_frames(cfg, &artist, &f)) {
                Ok(v) => {
                    c.metrics.score = 0.7 * c.metrics.score + 0.3 * v.score();
                    ai_notes[k] = Some(v.note.clone());
                }
                Err(e) => rep.error(format!("AI rating skipped: {e:#}")),
            }
            rep.stage(6, StageStatus::Running, Some((k + 1) as f32 / budget.max(1) as f32), "AI re-ranking");
        }
        let mut idx: Vec<usize> = (0..chosen.len()).collect();
        idx.sort_by(|a, b| chosen[*b].metrics.score.partial_cmp(&chosen[*a].metrics.score).unwrap());
        idx.truncate(opts.count);
        chosen = idx.iter().map(|&i| chosen[i].clone()).collect();
        ai_notes = idx.iter().map(|&i| ai_notes[i].clone()).collect();
    }
    if chosen.is_empty() {
        rep.note("No moment reached the quality bar — no clips were generated rather than delivering weak cuts.".to_string());
        for i in 7..11 {
            rep.stage(i, StageStatus::Skipped, None, "No moment above the quality bar");
        }
        rep.stage(6, StageStatus::Done, Some(1.0), "0 moments selected");
        rep.stage(11, StageStatus::Done, Some(1.0), "Completed without highlights");
        return Ok(());
    }
    if chosen.len() < opts.count {
        rep.note(format!("Only {} moment(s) met the quality bar (requested {}). Weak cuts were not used to fill the gap.", chosen.len(), opts.count));
    }
    rep.stage(6, StageStatus::Done, Some(1.0), format!("{} moment(s) selected", chosen.len()));

    // Output folder
    let out_root = opts.output_dir.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| ctx.settings.output_dir.clone());
    let out_dir = PathBuf::from(out_root).join(safe_name(if artist.is_empty() { "footage" } else { &artist })).join(started.format("%Y-%m-%d_%H-%M-%S").to_string());
    std::fs::create_dir_all(&out_dir)?;
    rep.summary.output_dir = out_dir.to_string_lossy().into();

    import_music_folder(ctx, rep, cancel)?;
    let tracks = ctx.db.tracks().unwrap_or_default();
    let music_for = |c: &Candidate| music::recommend(&c.metrics, c.end - c.start, opts.style, &tracks, 3);

    // 7 — Creating vertical clips
    rep.stage(7, StageStatus::Running, Some(0.0), "Rendering clips");
    let mut rendered: Vec<(usize, PathBuf, crop::CropPlan)> = Vec::new();
    let total_render: f64 = chosen.iter().map(|c| c.end - c.start).sum();
    let mut done_render = 0.0;
    if opts.audio_mode == AudioMode::MixRecommended && !tracks.iter().any(|t| t.path.is_some()) {
        rep.note("Music mix requested but your local music library is empty — clips keep their original audio.".to_string());
    }
    for (k, c) in chosen.iter().enumerate() {
        cancel.check()?;
        let a = &analyses.iter().find(|(ci, _)| *ci == c.source).unwrap().1;
        let plan = crop::plan(a, c.start, c.end, aspect, opts.max_output_height, None);
        let src = &collected[c.source];
        let name = format!("TikTake_{}_{:02}_{}-{}.mp4", safe_name(&artist), k + 1, fmt_ts(c.start).replace(':', ""), fmt_ts(c.end).replace(':', ""));
        let out = out_dir.join(name);
        let mus = if opts.audio_mode == AudioMode::MixRecommended { music_for(c).into_iter().find(|m| m.path.is_some()) } else { None };
        let mus_path = mus.as_ref().and_then(|m| m.path.clone()).map(PathBuf::from);
        let audio_mode = if opts.audio_mode == AudioMode::MixRecommended && mus_path.is_none() { AudioMode::Original } else { opts.audio_mode };
        let job = RenderJob {
            source: &src.path,
            start: c.start,
            duration: c.end - c.start,
            plan: &plan,
            audio_mode,
            source_has_audio: a.info.has_audio,
            source_fps: a.info.fps,
            music: mus_path.as_deref().map(|p| (p, mus.as_ref().and_then(|m| m.suggested_offset).unwrap_or(0.0))),
            output: &out,
        };
        let dur = c.end - c.start;
        let r = render::render(&job, cancel, |p| rep.stage(7, StageStatus::Running, Some(((done_render + dur * p as f64) / total_render) as f32), format!("Rendering clip {}/{}", k + 1, chosen.len())));
        done_render += dur;
        match r {
            Ok(()) => rendered.push((k, out, plan)),
            Err(e) if is_cancel_error(&e) => {
                let _ = std::fs::remove_file(&out);
                return Err(e);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                rep.error(format!("Render failed for clip {}: {e:#}", k + 1));
            }
        }
    }
    if rendered.is_empty() {
        rep.stage(7, StageStatus::Failed, None, "No clip could be rendered");
        for i in 8..11 {
            rep.stage(i, StageStatus::Skipped, None, "No clips");
        }
        rep.stage(11, StageStatus::Done, Some(1.0), "Completed with errors");
        return Ok(());
    }
    rep.stage(7, StageStatus::Done, Some(1.0), format!("{} clip(s) rendered", rendered.len()));

    // 8 — Matching music
    rep.stage(8, StageStatus::Running, None, "Matching your music library");
    let music_recs: Vec<Vec<MusicRecommendation>> = rendered.iter().map(|(k, _, _)| music_for(&chosen[*k])).collect();
    rep.stage(8, StageStatus::Done, Some(1.0), if tracks.is_empty() { "No music library yet — add tracks in Settings".to_string() } else { format!("Compared against {} track(s)", tracks.len()) });

    // 9 — Viral Score
    rep.stage(9, StageStatus::Running, None, "Scoring");
    let mut hls: Vec<Highlight> = Vec::new();
    for (j, (k, out, plan)) in rendered.iter().enumerate() {
        let c = &chosen[*k];
        let src = &collected[c.source].source;
        let mut m = c.metrics.clone();
        m.vertical_fit = if plan.mode == CropMode::FitBlur { 0.55 } else { plan.coverage };
        let mm = music_recs[j].first().map(|r| r.match_score);
        let (score, comps, why) = viral::score(&m, src.artist_match, mm);
        let info = ffmpeg::probe(out).ok();
        hls.push(Highlight {
            id: uuid::Uuid::new_v4().to_string(),
            run_id: rep.run_id.clone(),
            index: j + 1,
            artist: artist.clone(),
            source_id: src.id.clone(),
            source_title: src.title.clone(),
            source_url: src.url.clone(),
            source_platform: src.platform,
            source_path: collected[c.source].path.to_string_lossy().into(),
            start: (c.start * 100.0).round() / 100.0,
            end: (c.end * 100.0).round() / 100.0,
            duration: info.as_ref().map(|i| i.duration).unwrap_or(c.end - c.start),
            file_path: out.to_string_lossy().into(),
            thumb_path: None,
            width: info.as_ref().map(|i| i.width).unwrap_or(plan.out_w),
            height: info.as_ref().map(|i| i.height).unwrap_or(plan.out_h),
            crop_mode: plan.mode,
            crop_note: plan.note.clone(),
            viral_score: score,
            score_breakdown: comps,
            justification: why,
            ai_note: ai_notes.get(*k).cloned().flatten(),
            music: music_recs[j].clone(),
            tags: c.tags.clone(),
            metrics: m,
            created_at: chrono::Local::now().to_rfc3339(),
        });
    }
    rep.stage(9, StageStatus::Done, Some(1.0), "Scores computed (internal estimate)");

    // 10 — Exporting results
    rep.stage(10, StageStatus::Running, Some(0.0), "Thumbnails and manifest");
    let hn = hls.len() as f32;
    for (i, h) in hls.iter_mut().enumerate() {
        let thumb = Path::new(&h.file_path).with_extension("jpg");
        let thumb_dir = out_dir.join(".thumbs");
        let _ = std::fs::create_dir_all(&thumb_dir);
        let thumb = thumb_dir.join(thumb.file_name().unwrap());
        if render::thumbnail(Path::new(&h.file_path), (h.duration * 0.3).min(3.0), &thumb).is_ok() {
            h.thumb_path = Some(thumb.to_string_lossy().into());
        }
        ctx.db.save_highlight(h)?;
        (rep.emit)(PipelineEvent::Highlight { run_id: rep.run_id.clone(), highlight: h.clone() });
        rep.stage(10, StageStatus::Running, Some((i + 1) as f32 / hn), "Saving");
    }
    write_manifest(&out_dir, &rep.summary, &hls)?;
    rep.summary.highlights = hls.len();
    rep.stage(10, StageStatus::Done, Some(1.0), format!("Saved to {}", out_dir.display()));
    rep.stage(11, StageStatus::Done, Some(1.0), format!("{} highlight(s) ready", hls.len()));
    Ok(())
}

fn write_manifest(dir: &Path, s: &RunSummary, hls: &[Highlight]) -> anyhow::Result<()> {
    let manifest = serde_json::json!({
        "app": "TikTake",
        "artist": s.artist,
        "createdAt": s.started_at,
        "viralScoreDisclaimer": viral::DISCLAIMER,
        "highlights": hls,
    });
    std::fs::write(dir.join("tiktake_manifest.json"), serde_json::to_vec_pretty(&manifest)?)?;
    let mut csv = String::from("index,file,source,source_url,start,end,duration,width,height,viral_score,music\n");
    for h in hls {
        csv.push_str(&format!(
            "{},\"{}\",\"{}\",\"{}\",{},{},{:.2},{},{},{},\"{}\"\n",
            h.index,
            Path::new(&h.file_path).file_name().unwrap().to_string_lossy(),
            h.source_title.replace('"', "'"),
            h.source_url,
            fmt_ts(h.start),
            fmt_ts(h.end),
            h.duration,
            h.width,
            h.height,
            h.viral_score,
            h.music.first().map(|m| m.title.replace('"', "'")).unwrap_or_default()
        ));
    }
    std::fs::write(dir.join("tiktake_timestamps.csv"), csv)?;
    Ok(())
}

/// Re-render one highlight with a different framing (e.g. tracked ↔ fit-blur).
pub fn rerender(db: &Db, h: &Highlight, mode: CropMode, max_h: u32, cancel: &Cancel, progress: impl FnMut(f32)) -> anyhow::Result<Highlight> {
    let src = Path::new(&h.source_path);
    let a = analysis::analyze(src, 9.0 / 16.0, cancel, |_| {})?;
    let aspect = h.width as f64 / h.height.max(1) as f64;
    let plan = crop::plan(&a, h.start, h.end, aspect, max_h, Some(mode));
    let out = Path::new(&h.file_path).with_file_name(format!(
        "{}_{}.mp4",
        Path::new(&h.file_path).file_stem().unwrap().to_string_lossy(),
        match mode { CropMode::Tracked => "tracked", CropMode::FitBlur => "fit", CropMode::Native => "native" }
    ));
    render::render(
        &RenderJob { source: src, start: h.start, duration: h.end - h.start, plan: &plan, audio_mode: AudioMode::Original, source_has_audio: a.info.has_audio, source_fps: a.info.fps, music: None, output: &out },
        cancel,
        progress,
    )?;
    let mut n = h.clone();
    n.id = uuid::Uuid::new_v4().to_string();
    n.file_path = out.to_string_lossy().into();
    n.crop_mode = plan.mode;
    n.crop_note = plan.note.clone();
    n.width = plan.out_w;
    n.height = plan.out_h;
    n.created_at = chrono::Local::now().to_rfc3339();
    let thumb = Path::new(&n.file_path).parent().unwrap().join(".thumbs").join(Path::new(&n.file_path).with_extension("jpg").file_name().unwrap());
    if render::thumbnail(&out, (n.duration * 0.3).min(3.0), &thumb).is_ok() {
        n.thumb_path = Some(thumb.to_string_lossy().into());
    }
    db.save_highlight(&n)?;
    Ok(n)
}

/// Analyse audio files in the configured music folder that are not in the library yet.
fn import_music_folder(ctx: &Context, rep: &mut Reporter, cancel: &Cancel) -> anyhow::Result<()> {
    let dir = ctx.settings.music_dir.trim();
    if dir.is_empty() || !Path::new(dir).is_dir() {
        return Ok(());
    }
    let new: Vec<PathBuf> = walkdir::WalkDir::new(dir).max_depth(4).into_iter().filter_map(|e| e.ok())
        .map(|e| e.into_path())
        .filter(|p| p.is_file() && music::is_audio_path(p))
        .filter(|p| ctx.db.track_by_path(&p.to_string_lossy()).ok().flatten().is_none())
        .take(200)
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    rep.log("info", format!("Analysing {} new track(s) from the music folder", new.len()));
    let mut ok = 0;
    for p in &new {
        cancel.check()?;
        match music::analyze_track(p, cancel) {
            Ok(t) => { let _ = ctx.db.save_track(&t); ok += 1; }
            Err(e) if is_cancel_error(&e) => return Err(e),
            Err(e) => rep.log("warn", format!("Music file skipped ({}): {e}", p.display())),
        }
    }
    rep.log("info", format!("{ok} track(s) added to the music library"));
    Ok(())
}
