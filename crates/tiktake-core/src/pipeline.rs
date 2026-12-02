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
    if n.is_empty() { "take".into() } else { n.chars().take(40).collect() }
}

/// Run the full pipeline. Never panics on source failures; returns the final summary.
pub fn run(ctx: &Context, run_id: &str, opts: GenerateOptions, cancel: &Cancel, emit: &dyn Fn(PipelineEvent)) -> RunSummary {
    crate::i18n::set_lang(&ctx.settings.language);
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
            rep.log("warn", crate::i18n::t("Run cancelled by user", "Execução cancelada pelo usuário"));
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
    let has_own = !opts.local_files.is_empty() || !opts.direct_urls.is_empty() || !opts.youtube_sources.is_empty();
    if artist.is_empty() && !has_own {
        anyhow::bail!(crate::i18n::t("Type an artist name, or add your own files or links.", "Digite o nome de um artista ou adicione seus próprios arquivos ou links."));
    }
    let (min_d, max_d) = (opts.min_duration.clamp(3.0, 180.0), opts.max_duration.clamp(3.0, 180.0).max(opts.min_duration));
    ffmpeg::tools()?; // fail early with a clear message when FFmpeg is missing

    // 0 — Searching for artist (query planning)
    if artist.is_empty() || opts.only_provided {
        rep.stage(0, StageStatus::Skipped, None, crate::i18n::t("No artist: only your files and links are used", "Sem artista: só seus arquivos e links são usados"));
    } else {
    rep.stage(0, StageStatus::Running, None, tr!("Planning searches for {artist}", "Planejando buscas para {artist}"));
    let year: i32 = started.format("%Y").to_string().parse().unwrap_or(2026);
    let plan = discovery::queries::build(&artist, &opts.categories, year);
    rep.log("info", tr!("{} targeted queries planned, e.g. \"{}\"", "{} buscas direcionadas planejadas, ex.: \"{}\"", plan.len(), plan.first().map(|p| p.query.as_str()).unwrap_or("")));
    rep.stage(0, StageStatus::Done, Some(1.0), tr!("{} targeted queries", "{} buscas direcionadas", plan.len()));
    }
    cancel.check()?;

    // 1 — Discovering videos
    rep.stage(1, StageStatus::Running, Some(0.0), crate::i18n::t("Searching sources", "Buscando fontes"));
    let dcfg = DiscoveryConfig {
        youtube_api_key: ctx.youtube_key.clone(),
        max_youtube_queries: ctx.settings.max_youtube_queries,
        use_youtube: ctx.settings.use_youtube,
        use_commons: ctx.settings.use_commons,
        use_archive: ctx.settings.use_archive,
        footage_dir: Some(ctx.settings.footage_dir.clone()),
    };
    let report = discovery::discover(&artist, &opts.categories, &opts.direct_urls, &opts.local_files, &opts.youtube_sources, opts.only_provided, &dcfg, cancel, |p, m| rep.stage(1, StageStatus::Running, Some(p), m))?;
    for n in &report.notes {
        rep.note(n.clone());
    }
    for e in &report.errors {
        rep.error(e.clone());
    }
    let mut cands = report.candidates;
    rep.summary.sources_found = cands.len();
    rep.stage(1, StageStatus::Done, Some(1.0), tr!("{} source(s) found", "{} fonte(s) encontrada(s)", cands.len()));
    cancel.check()?;

    // 2 — Validating sources
    rep.stage(2, StageStatus::Running, Some(0.0), crate::i18n::t("Checking availability, format and permissions", "Verificando disponibilidade, formato e permissões"));
    let n = cands.len().max(1);
    for i in 0..cands.len() {
        cancel.check()?;
        let needs = matches!(cands[i].processability, Processability::Processable) || cands[i].platform == Platform::Youtube;
        let own_file = cands[i].local_path.is_some();
        if needs {
            sources::validate(&mut cands[i], min_d);
            // Poster frame for the user's own files (remote sources carry their own thumbnail URL).
            if own_file && cands[i].processability == Processability::Processable && cands[i].thumbnail.is_none() {
                let src = PathBuf::from(cands[i].local_path.clone().unwrap_or_else(|| cands[i].url.clone()));
                let thumb = ctx.cache_dir.join("thumbs").join(format!("{}.jpg", sources::stable_hash(&src.to_string_lossy())));
                let _ = std::fs::create_dir_all(thumb.parent().unwrap());
                let at = cands[i].duration_sec.map(|d| (d * 0.2).min(10.0)).unwrap_or(1.0);
                if thumb.is_file() || render::thumbnail(&src, at, &thumb).is_ok() {
                    cands[i].thumbnail = Some(thumb.to_string_lossy().into());
                }
            }
        }
        rep.stage(2, StageStatus::Running, Some((i + 1) as f32 / n as f32), tr!("Validated {}", "Validado: {}", cands[i].title));
    }
    let processable = cands.iter().filter(|c| c.processability == Processability::Processable).count();
    rep.summary.sources_processable = processable;
    let _ = ctx.db.save_sources(&rep.run_id, &cands);
    (rep.emit)(PipelineEvent::Sources { run_id: rep.run_id.clone(), sources: cands.clone() });
    let count = |p: Processability| cands.iter().filter(|c| c.processability == p).count();
    let (preview, unavailable) = (count(Processability::PreviewOnly), count(Processability::Unavailable));
    for c in cands.iter().filter(|c| c.processability == Processability::Unavailable && (matches!(c.platform, Platform::LocalFile | Platform::DirectUrl) || c.category == "user footage")) {
        rep.log("warn", format!("Skipped \"{}\": {}", c.title, c.validation.clone().unwrap_or_default()));
    }
    rep.stage(2, StageStatus::Done, Some(1.0), tr!("{processable} processable · {preview} preview-only · {unavailable} unavailable", "{processable} processáveis · {preview} só preview · {unavailable} indisponíveis"));

    if processable == 0 {
        let preview = cands.iter().filter(|c| c.processability == Processability::PreviewOnly).count();
        let with_ts = cands.iter().filter(|c| !c.suggested_timestamps.is_empty()).count();
        rep.note(tr!(
            "No source offers a file that can be processed. {preview} source(s) are available for preview only{}: the platform does not provide the file. Add your own copy of the video (Your files, or attach it to the YouTube link) to generate MP4 takes.", "Nenhuma fonte oferece um arquivo que possa ser processado. {preview} fonte(s) disponível(is) só para preview{}: a plataforma não disponibiliza o arquivo. Adicione sua cópia do vídeo (Seus arquivos, ou anexe ao link do YouTube) para gerar takes em MP4.",
            if with_ts > 0 { tr!(" ({with_ts} with suggested timestamps from chapters)", " ({with_ts} com timestamps sugeridos pelos capítulos)") } else { String::new() }
        ));
        for i in 3..11 {
            rep.stage(i, StageStatus::Skipped, None, crate::i18n::t("No processable file", "Nenhum arquivo processável"));
        }
        rep.stage(11, StageStatus::Done, Some(1.0), crate::i18n::t("Completed — sources listed for preview only", "Concluído — fontes listadas só para preview"));
        return Ok(());
    }

    // 3 — Collecting footage
    rep.stage(3, StageStatus::Running, Some(0.0), crate::i18n::t("Collecting files", "Coletando arquivos"));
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
            Err(e) => rep.error(tr!("Could not collect \"{title}\": {e:#}", "Não foi possível coletar \"{title}\": {e:#}")),
        }
    }
    let _ = ctx.db.save_sources(&rep.run_id, &cands);
    if collected.is_empty() {
        for i in 4..11 {
            rep.stage(i, StageStatus::Skipped, None, crate::i18n::t("No footage collected", "Nenhum footage coletado"));
        }
        rep.stage(3, StageStatus::Failed, None, crate::i18n::t("No file could be collected", "Nenhum arquivo pôde ser coletado"));
        rep.stage(11, StageStatus::Done, Some(1.0), crate::i18n::t("Completed without highlights", "Concluído sem highlights"));
        return Ok(());
    }
    rep.stage(3, StageStatus::Done, Some(1.0), tr!("{} file(s) ready", "{} arquivo(s) pronto(s)", collected.len()));

    // 4 — Analyzing footage
    rep.stage(4, StageStatus::Running, Some(0.0), crate::i18n::t("Extracting frames and measuring", "Extraindo frames e medindo"));
    let aspect = opts.orientation.aspect();
    let mut analyses: Vec<(usize, VideoAnalysis)> = Vec::new();
    let total_dur: f64 = collected.iter().map(|c| c.source.duration_sec.unwrap_or(60.0).max(1.0)).sum();
    let mut done_dur = 0.0;
    for (ci, c) in collected.iter().enumerate() {
        cancel.check()?;
        let d = c.source.duration_sec.unwrap_or(60.0).max(1.0);
        let title = c.source.title.clone();
        let r = analysis::analyze(&c.path, aspect, cancel, |p| {
            rep.stage(4, StageStatus::Running, Some(((done_dur + d * p as f64) / total_dur) as f32), tr!("Analyzing {title}", "Analisando {title}"))
        });
        done_dur += d;
        match r {
            Ok(a) => {
                rep.log("info", tr!("{}: {} frames @ {} fps, {} scene cuts, audio: {}", "{}: {} frames @ {} fps, {} cortes de cena, áudio: {}", title, a.frames.len(), a.fps, a.cuts.len(), if a.audio.is_empty() { "none" } else { "yes" }));
                analyses.push((ci, a));
            }
            Err(e) if is_cancel_error(&e) => return Err(e),
            Err(e) => rep.error(tr!("Analysis failed for \"{title}\": {e:#}", "Falha na análise de \"{title}\": {e:#}")),
        }
    }
    rep.summary.sources_processed = analyses.len();
    rep.stage(4, StageStatus::Done, Some(1.0), tr!("{} video(s) analysed", "{} vídeo(s) analisado(s)", analyses.len()));

    // 5 — Detecting highlights
    rep.stage(5, StageStatus::Running, Some(0.0), crate::i18n::t("Scoring candidate windows", "Pontuando trechos candidatos"));
    let mut all: Vec<Candidate> = Vec::new();
    let an = analyses.len().max(1) as f32;
    for (k, (ci, a)) in analyses.iter().enumerate() {
        cancel.check()?;
        let c = highlights::candidates(a, *ci, min_d, max_d, opts.style);
        let ok = c.iter().filter(|x| x.rejected.is_none()).count();
        rep.log("info", tr!("{}: {} windows evaluated, {} pass the quality bar", "{}: {} trechos avaliados, {} passam no filtro de qualidade", collected[*ci].source.title, c.len(), ok));
        all.extend(c);
        rep.stage(5, StageStatus::Running, Some((k + 1) as f32 / an), crate::i18n::t("Scoring candidate windows", "Pontuando trechos candidatos"));
    }
    let passing = all.iter().filter(|c| c.rejected.is_none()).count();
    rep.stage(5, StageStatus::Done, Some(1.0), tr!("{passing} candidate moments above the quality bar", "{passing} momentos candidatos acima do filtro de qualidade"));

    // 6 — Selecting best moments (+ optional AI re-ranking)
    rep.stage(6, StageStatus::Running, None, crate::i18n::t("Selecting diverse best moments", "Selecionando os melhores momentos, com variedade"));
    let pool = if ctx.ai.is_some() && opts.use_ai { opts.count * 2 } else { opts.count };
    let mut chosen = highlights::select(all, pool);
    let mut ai_notes: Vec<Option<String>> = vec![None; chosen.len()];
    if let (Some(cfg), true) = (&ctx.ai, opts.use_ai) {
        let budget = cfg.max_requests.min(chosen.len());
        rep.log("info", tr!("AI re-ranking {} candidate(s) with {} (max {} requests)", "Reavaliando {} candidato(s) com IA ({}, máx. {} requisições)", budget, cfg.model, cfg.max_requests));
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
                Err(e) => rep.error(tr!("AI rating skipped: {e:#}", "Avaliação por IA ignorada: {e:#}")),
            }
            rep.stage(6, StageStatus::Running, Some((k + 1) as f32 / budget.max(1) as f32), crate::i18n::t("AI re-ranking", "Reavaliação por IA"));
        }
        let mut idx: Vec<usize> = (0..chosen.len()).collect();
        idx.sort_by(|a, b| chosen[*b].metrics.score.partial_cmp(&chosen[*a].metrics.score).unwrap());
        idx.truncate(opts.count);
        chosen = idx.iter().map(|&i| chosen[i].clone()).collect();
        ai_notes = idx.iter().map(|&i| ai_notes[i].clone()).collect();
    }
    if chosen.is_empty() {
        rep.note(crate::i18n::t("No moment reached the quality bar — no clips were generated rather than delivering weak cuts.", "Nenhum momento atingiu o filtro de qualidade — nenhum clipe foi gerado, em vez de entregar cortes fracos.").to_string());
        for i in 7..11 {
            rep.stage(i, StageStatus::Skipped, None, crate::i18n::t("No moment above the quality bar", "Nenhum momento acima do filtro de qualidade"));
        }
        rep.stage(6, StageStatus::Done, Some(1.0), crate::i18n::t("0 moments selected", "0 momentos selecionados"));
        rep.stage(11, StageStatus::Done, Some(1.0), crate::i18n::t("Completed without highlights", "Concluído sem highlights"));
        return Ok(());
    }
    if chosen.len() < opts.count {
        rep.note(tr!("Only {} moment(s) met the quality bar (requested {}). Weak cuts were not used to fill the gap.", "Só {} momento(s) atingiram o filtro de qualidade (pedidos: {}). Cortes fracos não foram usados para completar.", chosen.len(), opts.count));
    }
    rep.stage(6, StageStatus::Done, Some(1.0), tr!("{} moment(s) selected", "{} momento(s) selecionado(s)", chosen.len()));

    // Output folder
    let out_root = opts.output_dir.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| ctx.settings.output_dir.clone());
    let out_dir = PathBuf::from(out_root).join(safe_name(if artist.is_empty() { "footage" } else { &artist })).join(started.format("%Y-%m-%d_%H-%M-%S").to_string());
    std::fs::create_dir_all(&out_dir)?;
    rep.summary.output_dir = out_dir.to_string_lossy().into();

    import_music_folder(ctx, rep, cancel)?;
    let tracks = ctx.db.tracks().unwrap_or_default();
    let music_for = |c: &Candidate| music::recommend(&c.metrics, c.end - c.start, opts.style, &tracks, 3);

    // 7 — Creating vertical clips
    rep.stage(7, StageStatus::Running, Some(0.0), crate::i18n::t("Rendering clips", "Renderizando clipes"));
    let mut rendered: Vec<(usize, PathBuf, crop::CropPlan)> = Vec::new();
    let total_render: f64 = chosen.iter().map(|c| c.end - c.start).sum();
    let mut done_render = 0.0;
    if opts.audio_mode == AudioMode::MixRecommended && !tracks.iter().any(|t| t.path.is_some()) {
        rep.note(crate::i18n::t("Music mix requested but your local music library is empty — clips keep their original audio.", "Mixagem de música pedida, mas sua biblioteca local está vazia — os clipes mantêm o áudio original.").to_string());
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
        let r = render::render(&job, cancel, |p| rep.stage(7, StageStatus::Running, Some(((done_render + dur * p as f64) / total_render) as f32), tr!("Rendering clip {}/{}", "Renderizando clipe {}/{}", k + 1, chosen.len())));
        done_render += dur;
        match r {
            Ok(()) => rendered.push((k, out, plan)),
            Err(e) if is_cancel_error(&e) => {
                let _ = std::fs::remove_file(&out);
                return Err(e);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                rep.error(tr!("Render failed for clip {}: {e:#}", "Falha ao renderizar o clipe {}: {e:#}", k + 1));
            }
        }
    }
    if rendered.is_empty() {
        rep.stage(7, StageStatus::Failed, None, crate::i18n::t("No clip could be rendered", "Nenhum clipe pôde ser renderizado"));
        for i in 8..11 {
            rep.stage(i, StageStatus::Skipped, None, crate::i18n::t("No clips", "Sem clipes"));
        }
        rep.stage(11, StageStatus::Done, Some(1.0), crate::i18n::t("Completed with errors", "Concluído com erros"));
        return Ok(());
    }
    rep.stage(7, StageStatus::Done, Some(1.0), tr!("{} clip(s) rendered", "{} clipe(s) renderizado(s)", rendered.len()));

    // 8 — Matching music
    rep.stage(8, StageStatus::Running, None, crate::i18n::t("Matching your music library", "Comparando com sua biblioteca de músicas"));
    let music_recs: Vec<Vec<MusicRecommendation>> = rendered.iter().map(|(k, _, _)| music_for(&chosen[*k])).collect();
    rep.stage(8, StageStatus::Done, Some(1.0), if tracks.is_empty() { crate::i18n::t("No music library yet — add tracks in Settings", "Ainda não há biblioteca de músicas — adicione faixas em Configurações").to_string() } else { tr!("Compared against {} track(s)", "Comparado com {} faixa(s)", tracks.len()) });

    // 9 — Viral Score
    rep.stage(9, StageStatus::Running, None, crate::i18n::t("Scoring", "Pontuando"));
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
    rep.stage(9, StageStatus::Done, Some(1.0), crate::i18n::t("Scores computed (internal estimate)", "Scores calculados (estimativa interna)"));

    // 10 — Exporting results
    rep.stage(10, StageStatus::Running, Some(0.0), crate::i18n::t("Thumbnails and manifest", "Miniaturas e manifesto"));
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
        rep.stage(10, StageStatus::Running, Some((i + 1) as f32 / hn), crate::i18n::t("Saving", "Salvando"));
    }
    write_manifest(&out_dir, &rep.summary, &hls)?;
    rep.summary.highlights = hls.len();
    rep.stage(10, StageStatus::Done, Some(1.0), tr!("Saved to {}", "Salvo em {}", out_dir.display()));
    rep.stage(11, StageStatus::Done, Some(1.0), tr!("{} highlight(s) ready", "{} highlight(s) pronto(s)", hls.len()));
    Ok(())
}

fn write_manifest(dir: &Path, s: &RunSummary, hls: &[Highlight]) -> anyhow::Result<()> {
    let manifest = serde_json::json!({
        "app": "TikTake",
        "artist": s.artist,
        "createdAt": s.started_at,
        "viralScoreDisclaimer": viral::disclaimer(),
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
/// What to do with a re-rendered take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeTarget {
    /// Replace the take (same id; the old file is removed after the new one is written).
    Replace,
    /// Keep the original and add the result as a new take in the same run.
    New,
}

/// Re-render a take of `base`'s source between `start` and `end` (seconds in the source),
/// optionally forcing a framing mode. Only the selected range is analysed, then the window
/// is scored again (Viral Score, tags, music) so the take stays consistent with its content.
#[allow(clippy::too_many_arguments)]
pub fn render_take(db: &Db, base: &Highlight, start: f64, end: f64, mode: Option<CropMode>, max_h: u32, target: TakeTarget, cancel: &Cancel, mut progress: impl FnMut(f32)) -> anyhow::Result<Highlight> {
    let src = Path::new(&base.source_path);
    if !src.is_file() {
        anyhow::bail!("{}", tr!("The source video is no longer at {}. Move it back or process it again.", "O vídeo de origem não está mais em {}. Coloque-o de volta ou processe de novo.", src.display()));
    }
    let info = ffmpeg::probe(src)?;
    let start = (start * 100.0).round() / 100.0;
    let end = ((end.min(info.duration)) * 100.0).round() / 100.0;
    if start < 0.0 || end - start < 1.0 {
        anyhow::bail!(crate::i18n::t("A take must be at least 1 second long and inside the video.", "Um take precisa ter pelo menos 1 segundo e estar dentro do vídeo."));
    }
    if end - start > 600.0 {
        anyhow::bail!(crate::i18n::t("A take can be at most 10 minutes long.", "Um take pode ter no máximo 10 minutos."));
    }
    let aspect = base.width as f64 / base.height.max(1) as f64;
    let a = analysis::analyze_range(src, aspect, Some(((start - 0.5).max(0.0), (end + 0.5).min(info.duration))), cancel, |p| progress(p * 0.3))?;
    let plan = crop::plan(&a, start, end, aspect, max_h, mode);
    let style = VisualStyle::Auto;
    let (mut m, _rejected, _) = highlights::evaluate(&a, start, end, style);
    m.vertical_fit = if plan.mode == CropMode::FitBlur { 0.55 } else { plan.coverage };
    let tracks = db.tracks().unwrap_or_default();
    let recs = music::recommend(&m, end - start, style, &tracks, 3);
    let user_source = matches!(base.source_platform, Platform::LocalFile | Platform::DirectUrl | Platform::Youtube);
    let (score, comps, why) = viral::score(&m, if user_source { 1.0 } else { 0.8 }, recs.first().map(|r| r.match_score));

    let run_items = db.highlights(Some(&base.run_id)).unwrap_or_default();
    let index = match target {
        TakeTarget::Replace => base.index,
        TakeTarget::New => run_items.iter().map(|h| h.index).max().unwrap_or(0) + 1,
    };
    let dir = Path::new(&base.file_path).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let stem = format!("TikTake_{}_{:02}_{}-{}", safe_name(&base.artist), index, fmt_ts(start).replace(':', ""), fmt_ts(end).replace(':', ""));
    let mut out = dir.join(format!("{stem}.mp4"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem}_v{n}.mp4"));
        n += 1;
    }
    let r = render::render(
        &RenderJob { source: src, start, duration: end - start, plan: &plan, audio_mode: AudioMode::Original, source_has_audio: info.has_audio, source_fps: info.fps, music: None, output: &out },
        cancel,
        |p| progress(0.3 + p * 0.68),
    );
    if let Err(e) = r {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    let out_info = ffmpeg::probe(&out).ok();
    let mut h = base.clone();
    if target == TakeTarget::New {
        h.id = uuid::Uuid::new_v4().to_string();
        h.ai_note = None;
    }
    h.index = index;
    h.start = start;
    h.end = end;
    h.duration = out_info.as_ref().map(|i| i.duration).unwrap_or(end - start);
    h.file_path = out.to_string_lossy().into();
    h.width = out_info.as_ref().map(|i| i.width).unwrap_or(plan.out_w);
    h.height = out_info.as_ref().map(|i| i.height).unwrap_or(plan.out_h);
    h.crop_mode = plan.mode;
    h.crop_note = plan.note.clone();
    h.viral_score = score;
    h.score_breakdown = comps;
    h.justification = why;
    h.music = recs;
    h.tags = highlights::tags_for(&m);
    h.metrics = m;
    h.created_at = chrono::Local::now().to_rfc3339();
    let thumb_dir = dir.join(".thumbs");
    let _ = std::fs::create_dir_all(&thumb_dir);
    let thumb = thumb_dir.join(out.with_extension("jpg").file_name().unwrap());
    h.thumb_path = render::thumbnail(&out, (h.duration * 0.3).min(3.0), &thumb).is_ok().then(|| thumb.to_string_lossy().into());
    db.save_highlight(&h)?;
    if target == TakeTarget::New {
        if let Ok(Some(mut run)) = db.run(&base.run_id) {
            run.highlights = db.highlights(Some(&base.run_id)).map(|v| v.len()).unwrap_or(run.highlights + 1);
            let _ = db.save_run(&run);
        }
    }
    if target == TakeTarget::Replace && base.file_path != h.file_path {
        let _ = std::fs::remove_file(&base.file_path);
        if let Some(t) = &base.thumb_path {
            let _ = std::fs::remove_file(t);
        }
    }
    progress(1.0);
    Ok(h)
}

/// Create a take by hand from a source of a run (your own start / end).
#[allow(clippy::too_many_arguments)]
pub fn manual_take(db: &Db, output_root: &str, run_id: &str, artist: &str, src: &SourceCandidate, orientation: Orientation, start: f64, end: f64, max_h: u32, cancel: &Cancel, progress: impl FnMut(f32)) -> anyhow::Result<Highlight> {
    let path = src.local_path.clone().filter(|p| Path::new(p).is_file()).ok_or_else(|| {
        anyhow::anyhow!(crate::i18n::t("This source has no local file yet. Takes can be cut from your files, attached copies, or sources that were downloaded in the run.", "Esta fonte ainda não tem arquivo local. Takes podem ser cortados dos seus arquivos, de cópias anexadas ou de fontes baixadas na execução."))
    })?;
    // Put manual takes next to the run's other takes, or in a folder of their own.
    let existing = db.highlights(Some(run_id)).unwrap_or_default();
    let dir = existing.first().and_then(|h| Path::new(&h.file_path).parent().map(Path::to_path_buf)).unwrap_or_else(|| {
        PathBuf::from(output_root).join(safe_name(if artist.is_empty() { "footage" } else { artist })).join(chrono::Local::now().format("%Y-%m-%d_%H-%M-%S_manual").to_string())
    });
    std::fs::create_dir_all(&dir)?;
    let (w, h) = match orientation { Orientation::Horizontal => (1920, 1080), Orientation::Square => (1080, 1080), Orientation::Vertical => (1080, 1920) };
    let base = Highlight {
        id: uuid::Uuid::new_v4().to_string(),
        run_id: run_id.into(),
        index: 0,
        artist: artist.into(),
        source_id: src.id.clone(),
        source_title: src.title.clone(),
        source_url: src.url.clone(),
        source_platform: src.platform,
        source_path: path,
        start,
        end,
        duration: end - start,
        file_path: dir.join("manual.mp4").to_string_lossy().into(),
        thumb_path: None,
        width: w,
        height: h,
        crop_mode: CropMode::Native,
        crop_note: None,
        viral_score: 0,
        score_breakdown: vec![],
        justification: String::new(),
        ai_note: None,
        music: vec![],
        tags: vec![],
        metrics: WindowMetrics::default(),
        created_at: String::new(),
    };
    render_take(db, &base, start, end, None, max_h, TakeTarget::New, cancel, progress)
}

/// Alternative framing of an existing take, added next to it.
pub fn rerender(db: &Db, h: &Highlight, mode: CropMode, max_h: u32, cancel: &Cancel, progress: impl FnMut(f32)) -> anyhow::Result<Highlight> {
    render_take(db, h, h.start, h.end, Some(mode), max_h, TakeTarget::New, cancel, progress)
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
    rep.log("info", tr!("Analysing {} new track(s) from the music folder", "Analisando {} faixa(s) nova(s) da pasta de músicas", new.len()));
    let mut ok = 0;
    for p in &new {
        cancel.check()?;
        match music::analyze_track(p, cancel) {
            Ok(t) => { let _ = ctx.db.save_track(&t); ok += 1; }
            Err(e) if is_cancel_error(&e) => return Err(e),
            Err(e) => rep.log("warn", tr!("Music file skipped ({}): {e}", "Arquivo de música ignorado ({}): {e}", p.display())),
        }
    }
    rep.log("info", tr!("{ok} track(s) added to the music library", "{ok} faixa(s) adicionada(s) à biblioteca de músicas"));
    Ok(())
}
