//! Audio energy curve (RMS in dBFS mapped to 0..1).

use crate::ffmpeg::{self, s, Cancel};
use anyhow::Result;
use std::path::Path;

pub const SR: usize = 8000;

pub fn energy_curve(path: &Path, cancel: &Cancel) -> Result<(Vec<f32>, f64)> {
    energy_curve_range(path, None, cancel)
}

/// Energy curve of `(start, duration)` only, or of the whole file.
pub fn energy_curve_range(path: &Path, range: Option<(f64, f64)>, cancel: &Cancel) -> Result<(Vec<f32>, f64)> {
    let step = 0.25;
    let win = (SR as f64 * step) as usize;
    let mut args: Vec<String> = match range {
        Some((a, d)) => vec![s("-ss"), format!("{a:.3}"), s("-t"), format!("{d:.3}")],
        None => vec![],
    };
    args.extend([s("-i"), path.to_string_lossy().into(), s("-vn"), s("-ac"), s("1"), s("-ar"), SR.to_string(), s("-f"), s("f32le"), s("pipe:1")]);
    let mut out = Vec::new();
    ffmpeg::stream_raw(&args, win * 4, cancel, |buf| {
        let mut acc = 0f64;
        for c in buf.chunks_exact(4) {
            let v = f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64;
            acc += v * v;
        }
        let rms = (acc / win as f64).sqrt();
        out.push(db_to_unit(20.0 * (rms + 1e-9).log10()));
        true
    })?;
    Ok((out, step))
}

/// -50 dBFS → 0, -5 dBFS → 1
pub fn db_to_unit(db: f64) -> f32 {
    (((db + 50.0) / 45.0).clamp(0.0, 1.0)) as f32
}
