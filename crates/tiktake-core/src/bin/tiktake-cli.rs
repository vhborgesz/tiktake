//! Headless CLI over the TikTake core — used for automated tests and scripting.
//!
//!   tiktake-cli discover <artist>
//!   tiktake-cli generate [--artist NAME] [--local FILE]... [--youtube URL[::FILE]]... [--url URL]... [--only-provided] [--out DIR] [--count N] [--min S] [--max S]
//!                        [--orientation vertical|square|horizontal] [--style auto|energetic|cinematic|dark|closeups] [--audio original|mute|mix]
//!                        [--music-dir DIR] [--no-remote] [--cancel-after SECS] [--db FILE]
//!   tiktake-cli takes --db FILE
//!   tiktake-cli edit-take --db FILE --id ID --start S --end S [--new]
//!   tiktake-cli analyze <video>
//!   tiktake-cli music <file-or-dir>
//!   tiktake-cli convert <input|URL> mp4|mp3|audio-mp4 <outdir> [--height N] [--width N] [--bitrate N]
//!                       [--image FILE] [--waveform] [--quality high|balanced|small] [--cancel-after SECS]

use std::path::PathBuf;
use tiktake_core::{analysis, convert, db::Db, discovery, ffmpeg::Cancel, highlights, models::*, music, pipeline, settings::AppSettings};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}
fn args_all(args: &[String], name: &str) -> Vec<String> {
    args.iter().enumerate().filter(|(_, a)| *a == name).filter_map(|(i, _)| args.get(i + 1).cloned()).collect()
}

fn cancel_after(args: &[String]) -> Cancel {
    let c = Cancel::new();
    if let Some(s) = arg(args, "--cancel-after").and_then(|s| s.parse::<f64>().ok()) {
        let c2 = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(s));
            eprintln!("[cli] cancelling");
            c2.cancel();
        });
    }
    c
}

fn main() -> anyhow::Result<()> {
    tiktake_core::i18n::set_lang(&std::env::var("TIKTAKE_LANG").unwrap_or_else(|_| "en".into()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("takes") => {
            // tiktake-cli takes --db FILE  → list takes
            let db = Db::open(&PathBuf::from(arg(&args, "--db").expect("--db")))?;
            for h in db.highlights(None)? {
                println!("{} #{} {}–{} {}x{} score={} {}", h.id, h.index, tiktake_core::ffmpeg::fmt_ts(h.start), tiktake_core::ffmpeg::fmt_ts(h.end), h.width, h.height, h.viral_score, h.file_path);
            }
        }
        Some("edit-take") => {
            // tiktake-cli edit-take --db FILE --id ID --start S --end S [--new]
            let db = Db::open(&PathBuf::from(arg(&args, "--db").expect("--db")))?;
            let h = db.highlight(&arg(&args, "--id").expect("--id"))?.expect("take not found");
            let (a, b): (f64, f64) = (arg(&args, "--start").unwrap().parse()?, arg(&args, "--end").unwrap().parse()?);
            let target = if args.iter().any(|x| x == "--new") { pipeline::TakeTarget::New } else { pipeline::TakeTarget::Replace };
            let t = std::time::Instant::now();
            let n = pipeline::render_take(&db, &h, a, b, None, 1920, target, &Cancel::new(), |_| {})?;
            println!("TAKE {} #{} {}–{} ({:.2}s) {}x{} {:?} score={} took={:.1}s | {} | {}", n.id, n.index, tiktake_core::ffmpeg::fmt_ts(n.start), tiktake_core::ffmpeg::fmt_ts(n.end), n.duration, n.width, n.height, n.crop_mode, n.viral_score, t.elapsed().as_secs_f32(), n.justification, n.file_path);
        }
        Some("discover") => {
            let artist = args.get(1).cloned().unwrap_or_default();
            let cfg = discovery::DiscoveryConfig { youtube_api_key: std::env::var("YOUTUBE_API_KEY").ok(), ..Default::default() };
            let r = discovery::discover(&artist, &[], &[], &[], &[], false, &cfg, &Cancel::new(), |p, m| eprintln!("[{:>3.0}%] {m}", p * 100.0))?;
            for n in &r.notes {
                println!("NOTE  {n}");
            }
            for e in &r.errors {
                println!("ERROR {e}");
            }
            for c in &r.candidates {
                println!(
                    "{:<12} {:<17} rel={:.2} match={:.2} {:>5}p {:<14} {}",
                    format!("{:?}", c.processability),
                    c.platform.label(),
                    c.relevance,
                    c.artist_match,
                    c.height.map(|h| h.to_string()).unwrap_or("?".into()),
                    c.category,
                    c.title.chars().take(70).collect::<String>()
                );
            }
        }
        Some("analyze") => {
            let p = PathBuf::from(args.get(1).expect("video path"));
            let t = std::time::Instant::now();
            let a = analysis::analyze(&p, 9.0 / 16.0, &Cancel::new(), |_| {})?;
            println!("frames={} fps={} cuts={:?} audio_windows={} took={:.1}s", a.frames.len(), a.fps, a.cuts, a.audio.len(), t.elapsed().as_secs_f32());
            for f in a.frames.iter().step_by((a.fps as usize * 2).max(1)) {
                println!(
                    "t={:>6.2} bright={:.2} sharp={:.2} lap={:>7.1} motion={:.3} color={:.2} skin={:.3} crop={:.2}/{:.2} score={:.2}",
                    f.t, f.brightness, f.sharpness, f.lap_var, f.motion, f.colorfulness, f.skin, f.crop_center, f.crop_coverage,
                    highlights::frame_score(f, a.audio_at(f.t), !a.audio.is_empty(), VisualStyle::Auto)
                );
            }
            let c = highlights::candidates(&a, 0, 15.0, 30.0, VisualStyle::Auto);
            let ok: Vec<_> = c.iter().filter(|x| x.rejected.is_none()).collect();
            println!("windows={} passing={}", c.len(), ok.len());
            let mut reasons = std::collections::HashMap::new();
            for x in c.iter().filter_map(|x| x.rejected.as_ref()) {
                *reasons.entry(x.split(' ').take(2).collect::<Vec<_>>().join(" ")).or_insert(0) += 1;
            }
            println!("rejections: {reasons:?}");
            for s in highlights::select(c, 5) {
                println!("SELECT {:.2}-{:.2} score={:.3} tags={:?}", s.start, s.end, s.metrics.score, s.tags);
            }
        }
        Some("music") => {
            let p = PathBuf::from(args.get(1).expect("file or dir"));
            let files: Vec<PathBuf> = if p.is_dir() {
                walkdir::WalkDir::new(&p).into_iter().filter_map(|e| e.ok()).map(|e| e.into_path()).filter(|x| music::is_audio_path(x)).collect()
            } else {
                vec![p]
            };
            for f in files {
                match music::analyze_track(&f, &Cancel::new()) {
                    Ok(t) => println!(
                        "{:<32} bpm={:>6} conf={:.2} energy={:.2} bright={:.2} bass={:.2} dyn={:.2} dens={:.2} cat={} moods={:?} impacts={:?}",
                        t.title, t.bpm.map(|b| format!("{b:.1}")).unwrap_or("?".into()), t.bpm_confidence, t.energy, t.brightness, t.bass, t.dynamics, t.onset_density, t.category, t.moods, t.impact_points
                    ),
                    Err(e) => println!("{}: ERROR {e}", f.display()),
                }
            }
        }
        Some("convert") => {
            let input = args.get(1).expect("input").clone();
            let kind = match args.get(2).map(|s| s.as_str()) {
                Some("mp3") => convert::ConvertKind::Mp3,
                Some("audio-mp4") => convert::ConvertKind::AudioToMp4,
                _ => convert::ConvertKind::Mp4,
            };
            let is_url = input.contains("://") || input.starts_with("www.");
            let job = convert::ConvertJob {
                id: "cli".into(),
                input: if is_url { String::new() } else { input.clone() },
                input_url: is_url.then(|| input.clone()),
                kind,
                output_dir: args.get(3).cloned().unwrap_or(".".into()),
                height: arg(&args, "--height").and_then(|s| s.parse().ok()),
                width: arg(&args, "--width").and_then(|s| s.parse().ok()),
                image: arg(&args, "--image"),
                waveform: args.iter().any(|a| a == "--waveform"),
                quality: match arg(&args, "--quality").as_deref() {
                    Some("high") => convert::Quality::High,
                    Some("small") => convert::Quality::Small,
                    _ => convert::Quality::Balanced,
                },
                bitrate: arg(&args, "--bitrate").and_then(|s| s.parse().ok()).unwrap_or(320),
                ..Default::default()
            };
            let cancel = cancel_after(&args);
            let mut last = (-1, String::new());
            let cache = std::env::temp_dir().join("tiktake-cli");
            let r = convert::run_job_any(&job, &cache, &cancel, |p, stage| {
                let pc = (p * 10.0) as i32;
                if pc != last.0 || stage != last.1 {
                    last = (pc, stage.to_string());
                    eprintln!("[{stage}] {:.0}%", p * 100.0);
                }
            });
            match r {
                Ok(r) => println!("OK {} ({} bytes){}", r.output, r.size, r.note.map(|n| format!(" — {n}")).unwrap_or_default()),
                Err(e) => {
                    println!("FAILED: {e}");
                    std::process::exit(2);
                }
            }
        }
        Some("generate") => {
            let artist = arg(&args, "--artist").unwrap_or_default();
            let tmp = std::env::temp_dir().join("tiktake-cli");
            let db = match arg(&args, "--db") {
                Some(p) => Db::open(&PathBuf::from(p))?,
                None => Db::in_memory()?,
            };
            let mut settings = AppSettings { output_dir: arg(&args, "--out").unwrap_or_else(|| tmp.join("out").to_string_lossy().into()), language: std::env::var("TIKTAKE_LANG").unwrap_or_else(|_| "en".into()), ..Default::default() };
            if args.iter().any(|a| a == "--no-remote") {
                settings.use_youtube = false;
                settings.use_commons = false;
                settings.use_archive = false;
            }
            if let Some(d) = arg(&args, "--music-dir") {
                for e in walkdir::WalkDir::new(&d).into_iter().filter_map(|e| e.ok()) {
                    if music::is_audio_path(e.path()) {
                        if let Ok(t) = music::analyze_track(e.path(), &Cancel::new()) {
                            db.save_track(&t)?;
                        }
                    }
                }
            }
            let mut opts = settings.default_options(&artist);
            opts.local_files = args_all(&args, "--local");
            // --youtube URL or --youtube URL::FILE (your own copy of the video)
            opts.youtube_sources = args_all(&args, "--youtube").into_iter().map(|v| match v.split_once("::") {
                Some((u, f)) => YoutubeSourceInput { url: u.into(), file: Some(f.into()) },
                None => YoutubeSourceInput { url: v, file: None },
            }).collect();
            opts.direct_urls = args_all(&args, "--url").into_iter().map(|u| DirectUrlInput { url: u, rights_confirmed: false }).collect();
            opts.only_provided = args.iter().any(|a| a == "--only-provided");
            if let Some(n) = arg(&args, "--count").and_then(|s| s.parse().ok()) {
                opts.count = n;
            }
            if let Some(n) = arg(&args, "--min").and_then(|s| s.parse().ok()) {
                opts.min_duration = n;
            }
            if let Some(n) = arg(&args, "--max").and_then(|s| s.parse().ok()) {
                opts.max_duration = n;
            }
            if let Some(s) = arg(&args, "--orientation") {
                opts.orientation = serde_json::from_value(serde_json::Value::String(s))?;
            }
            if let Some(s) = arg(&args, "--style") {
                opts.style = serde_json::from_value(serde_json::Value::String(s))?;
            }
            opts.audio_mode = match arg(&args, "--audio").as_deref() {
                Some("mute") => AudioMode::Mute,
                Some("mix") => AudioMode::MixRecommended,
                _ => AudioMode::Original,
            };
            let ctx = pipeline::Context { db: &db, settings: &settings, youtube_key: std::env::var("YOUTUBE_API_KEY").ok(), ai: None, cache_dir: tmp.join("cache") };
            let cancel = cancel_after(&args);
            let last_pct = std::cell::Cell::new((usize::MAX, -1i32));
            let summary = pipeline::run(&ctx, "cli-run", opts, &cancel, &|e| match e {
                PipelineEvent::Stage { index, name, status, progress, message, .. } => {
                    let pc = progress.map(|p| (p * 4.0) as i32).unwrap_or(-1);
                    if status != StageStatus::Running || last_pct.get() != (index, pc) {
                        last_pct.set((index, pc));
                        eprintln!("[{:>2}] {:<30} {:<8} {:>4} {}", index + 1, name, format!("{status:?}"), progress.map(|p| format!("{:.0}%", p * 100.0)).unwrap_or_default(), message);
                    }
                }
                PipelineEvent::Log { level, message, .. } => eprintln!("     {level}: {message}"),
                PipelineEvent::Highlight { highlight: h, .. } => println!(
                    "HIGHLIGHT {:02} {}–{} ({:.1}s) {}x{} {:?} score={} | {} | music={} | {}",
                    h.index,
                    tiktake_core::ffmpeg::fmt_ts(h.start),
                    tiktake_core::ffmpeg::fmt_ts(h.end),
                    h.duration,
                    h.width,
                    h.height,
                    h.crop_mode,
                    h.viral_score,
                    h.justification,
                    h.music.first().map(|m| format!("{} ({:.2})", m.title, m.match_score)).unwrap_or("-".into()),
                    h.file_path
                ),
                _ => {}
            });
            println!("SUMMARY {}", serde_json::to_string_pretty(&summary)?);
        }
        _ => {
            eprintln!("usage: tiktake-cli discover|generate|analyze|music|convert … (see source header)");
            std::process::exit(1);
        }
    }
    Ok(())
}
