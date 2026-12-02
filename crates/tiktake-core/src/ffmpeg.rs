//! FFmpeg / FFprobe discovery and process helpers (progress parsing, cancellation).

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Cooperative cancellation flag shared between UI and worker threads.
#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            bail!("cancelled")
        }
        Ok(())
    }
}

pub fn is_cancel_error(e: &anyhow::Error) -> bool {
    e.to_string() == "cancelled"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPaths {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

static OVERRIDE_DIR: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// Set a user-configured folder that contains ffmpeg(.exe) and ffprobe(.exe).
pub fn set_tools_dir(dir: Option<PathBuf>) {
    let m = OVERRIDE_DIR.get_or_init(|| Mutex::new(None));
    *m.lock().unwrap() = dir;
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let file = exe(name);
    if let Some(m) = OVERRIDE_DIR.get() {
        if let Some(dir) = m.lock().unwrap().clone() {
            let p = dir.join(&file);
            if p.is_file() {
                return Some(p);
            }
            let p = dir.join("bin").join(&file);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // Next to the running executable (bundled build): ./ffmpeg/ffmpeg.exe or ./ffmpeg.exe
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            for cand in [dir.join("ffmpeg").join(&file), dir.join(&file), dir.join("resources").join("ffmpeg").join(&file)] {
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    which::which(name).ok()
}

pub fn tools() -> Result<ToolPaths> {
    let ffmpeg = find_tool("ffmpeg").ok_or_else(|| {
        anyhow!("FFmpeg not found. Install FFmpeg (e.g. `winget install Gyan.FFmpeg`) or set its folder in Settings.")
    })?;
    let ffprobe = find_tool("ffprobe").ok_or_else(|| anyhow!("FFprobe not found (it ships with FFmpeg)."))?;
    Ok(ToolPaths { ffmpeg, ffprobe })
}

pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub fn ffmpeg_cmd() -> Result<Command> {
    let mut c = command(&tools()?.ffmpeg);
    c.args(["-hide_banner", "-nostdin"]);
    Ok(c)
}

pub fn version() -> Result<String> {
    let out = command(&tools()?.ffmpeg).arg("-version").output()?;
    let line = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").to_string();
    Ok(line.split(" Copyright").next().unwrap_or(&line).trim().to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub path: String,
    pub duration: f64,
    pub size: u64,
    pub format: String,
    pub has_video: bool,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    /// Display aspect corrected width (accounts for SAR and rotation).
    pub display_width: u32,
    pub display_height: u32,
    pub fps: f64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_bitrate: Option<u64>,
    pub bitrate: Option<u64>,
    pub rotation: i32,
}

fn parse_rate(s: &str) -> f64 {
    let mut it = s.split('/');
    let a: f64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let b: f64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(1.0);
    if b == 0.0 {
        0.0
    } else {
        a / b
    }
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let t = tools()?;
    let out = command(&t.ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .with_context(|| format!("running ffprobe on {}", path.display()))?;
    if !out.status.success() {
        bail!("ffprobe could not read {}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let mut info = MediaInfo { path: path.to_string_lossy().into(), ..Default::default() };
    let fmt = &v["format"];
    info.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    info.size = fmt["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    info.format = fmt["format_name"].as_str().unwrap_or("").to_string();
    info.bitrate = fmt["bit_rate"].as_str().and_then(|s| s.parse().ok());
    if let Some(streams) = v["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str() {
                Some("video") if !info.has_video => {
                    // Skip cover art
                    if s["disposition"]["attached_pic"].as_i64() == Some(1) {
                        continue;
                    }
                    info.has_video = true;
                    info.width = s["width"].as_u64().unwrap_or(0) as u32;
                    info.height = s["height"].as_u64().unwrap_or(0) as u32;
                    info.video_codec = s["codec_name"].as_str().map(String::from);
                    let r = parse_rate(s["avg_frame_rate"].as_str().unwrap_or("0/1"));
                    info.fps = if r > 0.0 && r < 300.0 { r } else { parse_rate(s["r_frame_rate"].as_str().unwrap_or("0/1")) };
                    let mut rot = s["tags"]["rotate"].as_str().and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
                    if let Some(sd) = s["side_data_list"].as_array() {
                        for d in sd {
                            if let Some(r) = d["rotation"].as_i64() {
                                rot = r as i32;
                            }
                        }
                    }
                    info.rotation = rot;
                    let sar = s["sample_aspect_ratio"].as_str().unwrap_or("1:1").replace(':', "/");
                    let sar = parse_rate(&sar);
                    let sar = if sar > 0.0 { sar } else { 1.0 };
                    let (mut dw, mut dh) = ((info.width as f64 * sar).round() as u32, info.height);
                    if rot.abs() % 180 == 90 {
                        std::mem::swap(&mut dw, &mut dh);
                    }
                    info.display_width = dw;
                    info.display_height = dh;
                    if info.duration == 0.0 {
                        info.duration = s["duration"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                    }
                }
                Some("audio") if !info.has_audio => {
                    info.has_audio = true;
                    info.audio_codec = s["codec_name"].as_str().map(String::from);
                    info.audio_bitrate = s["bit_rate"].as_str().and_then(|x| x.parse().ok());
                }
                _ => {}
            }
        }
    }
    if info.size == 0 {
        info.size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    Ok(info)
}

fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Run an ffmpeg command (args *after* the binary), reporting real progress
/// (0..1) from `-progress pipe:1`, relative to `total_duration` seconds.
pub fn run_with_progress(
    args: &[String],
    total_duration: f64,
    cancel: &Cancel,
    mut on_progress: impl FnMut(f32),
) -> Result<()> {
    let mut cmd = ffmpeg_cmd()?;
    cmd.args(["-v", "error", "-nostats", "-progress", "pipe:1", "-y"]);
    cmd.args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let mut child = cmd.spawn().context("failed to start ffmpeg")?;
    let stderr = child.stderr.take().unwrap();
    let err_buf = Arc::new(Mutex::new(String::new()));
    let eb = err_buf.clone();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = BufReader::new(stderr).read_to_string(&mut s);
        *eb.lock().unwrap() = s;
    });
    let stdout = child.stdout.take().unwrap();
    for line in BufReader::new(stdout).lines() {
        if cancel.is_cancelled() {
            kill(&mut child);
            bail!("cancelled");
        }
        let Ok(line) = line else { break };
        if let Some(v) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
            if let Ok(us) = v.trim().parse::<f64>() {
                if total_duration > 0.0 {
                    on_progress(((us / 1e6) / total_duration).clamp(0.0, 1.0) as f32);
                }
            }
        } else if line.trim() == "progress=end" {
            on_progress(1.0);
        }
    }
    let status = child.wait()?;
    let _ = err_thread.join();
    if cancel.is_cancelled() {
        bail!("cancelled");
    }
    if !status.success() {
        let e = err_buf.lock().unwrap().clone();
        let tail: Vec<&str> = e.lines().rev().take(6).collect();
        bail!("ffmpeg failed: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" | "));
    }
    Ok(())
}

/// Spawn ffmpeg writing raw data to stdout and stream it in fixed-size chunks.
/// The callback returns `false` to stop early.
pub fn stream_raw(
    args: &[String],
    chunk: usize,
    cancel: &Cancel,
    mut on_chunk: impl FnMut(&[u8]) -> bool,
) -> Result<()> {
    let mut cmd = ffmpeg_cmd()?;
    cmd.args(["-v", "error"]);
    cmd.args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let mut child = cmd.spawn().context("failed to start ffmpeg")?;
    let stderr = child.stderr.take().unwrap();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = BufReader::new(stderr).read_to_string(&mut s);
        s
    });
    let mut out = child.stdout.take().unwrap();
    let mut buf = vec![0u8; chunk];
    let mut stopped = false;
    'outer: loop {
        let mut filled = 0;
        while filled < chunk {
            if cancel.is_cancelled() {
                kill(&mut child);
                bail!("cancelled");
            }
            let n = out.read(&mut buf[filled..])?;
            if n == 0 {
                break 'outer;
            }
            filled += n;
        }
        if !on_chunk(&buf) {
            stopped = true;
            break;
        }
    }
    if stopped {
        kill(&mut child);
        let _ = err_thread.join();
        return Ok(());
    }
    let status = child.wait()?;
    let err = err_thread.join().unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg failed: {}", err.lines().last().unwrap_or("unknown error"));
    }
    Ok(())
}

/// Run ffmpeg to completion without progress (short jobs like thumbnails).
pub fn run_simple(args: &[String]) -> Result<()> {
    let mut cmd = ffmpeg_cmd()?;
    cmd.args(["-v", "error", "-y"]);
    cmd.args(args);
    let out = cmd.stdin(Stdio::null()).output()?;
    if !out.status.success() {
        bail!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or(""));
    }
    Ok(())
}

pub fn s<T: ToString>(v: T) -> String {
    v.to_string()
}

/// Seconds → `mm:ss` (or `h:mm:ss`).
pub fn fmt_ts(t: f64) -> String {
    let t = t.max(0.0);
    let total = t.floor() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
