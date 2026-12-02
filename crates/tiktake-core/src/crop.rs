//! Smart vertical crop: subject trajectory from per-frame saliency, smoothed
//! with a dead zone and a speed limit, compiled into an FFmpeg `crop`
//! expression. Falls back to "fit + blurred background" when the subject is
//! spread across a wide frame, and never upscales beyond `MAX_UPSCALE`.

use crate::analysis::VideoAnalysis;
use crate::models::CropMode;
use serde::{Deserialize, Serialize};

pub const MAX_UPSCALE: f64 = 1.8;
/// Mean saliency coverage below which a tracked crop is judged to cut people out.
pub const MIN_COVERAGE: f32 = 0.52;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropPlan {
    pub mode: CropMode,
    /// Source display size (square pixels).
    pub src_w: u32,
    pub src_h: u32,
    pub needs_square_pixels: bool,
    pub crop_w: u32,
    pub crop_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    /// (seconds relative to clip start, x in source pixels)
    pub keyframes: Vec<(f64, f64)>,
    pub y: u32,
    pub coverage: f32,
    pub note: Option<String>,
}

fn even(v: f64) -> u32 {
    ((v / 2.0).floor() as u32 * 2).max(2)
}

/// Output size for a crop of `ch` source rows, respecting `max_h` and the upscale cap.
pub fn output_size(crop_w: u32, crop_h: u32, aspect: f64, max_h: u32) -> (u32, u32, bool) {
    let target_h = (max_h as f64).min(crop_h as f64 * MAX_UPSCALE);
    let target_h = target_h.min(max_h as f64);
    let limited = (crop_h as f64 * MAX_UPSCALE) < max_h as f64;
    let mut h = even(target_h);
    let mut w = even(h as f64 * aspect);
    if crop_w > 0 && crop_h > 0 && w == 0 {
        w = 2;
        h = 2;
    }
    (w, h, limited)
}

pub fn plan(a: &VideoAnalysis, start: f64, end: f64, aspect: f64, max_out_h: u32, force: Option<CropMode>) -> CropPlan {
    let sw = a.info.display_width.max(2);
    let sh = a.info.display_height.max(2);
    let needs_sq = sw != a.info.width && a.info.rotation % 180 == 0;
    let src_aspect = sw as f64 / sh as f64;
    // `max_out_h` is the long side for vertical output (1920 → 1080x1920);
    // square / horizontal outputs are capped at 1080 rows for the same setting.
    let max_out_h = if aspect >= 1.0 { ((max_out_h as f64) * 0.5625).round() as u32 } else { max_out_h };
    let base = CropPlan {
        mode: CropMode::Native,
        src_w: sw,
        src_h: sh,
        needs_square_pixels: needs_sq,
        crop_w: sw,
        crop_h: sh,
        out_w: 0,
        out_h: 0,
        keyframes: vec![],
        y: 0,
        coverage: 1.0,
        note: None,
    };
    // Already the target shape.
    if (src_aspect - aspect).abs() < 0.03 {
        let (w, h, lim) = output_size(sw, sh, aspect, max_out_h);
        return CropPlan { out_w: w, out_h: h, note: lim.then(|| tr!("Source is {sw}x{sh}; output kept at {w}x{h} to avoid excessive upscaling.", "A fonte tem {sw}x{sh}; saída mantida em {w}x{h} para evitar ampliação excessiva.")), ..base };
    }
    if src_aspect < aspect {
        // Source taller than target: crop height around upper-middle (heads).
        let ch = even(sw as f64 / aspect).min(sh);
        let y = (((sh - ch) as f64) * 0.4).round() as u32;
        let (w, h, lim) = output_size(sw, ch, aspect, max_out_h);
        // e.g. phone footage (9:16) into 16:9: a crop would keep only ~1/3 of the frame,
        // so default to the full frame over a blurred background.
        let keep = ch as f32 / sh as f32;
        if force == Some(CropMode::FitBlur) || (force.is_none() && keep < 0.6) {
            let note = tr!(
                "Source is taller than the target format (a crop would keep only {:.0}% of the frame) — rendered full frame over a blurred background. You can re-render with a crop.", "A fonte é mais alta que o formato de saída (um corte manteria só {:.0}% do quadro) — renderizado com o quadro inteiro sobre fundo desfocado. Você pode renderizar de novo com corte.",
                keep * 100.0
            );
            return CropPlan { mode: CropMode::FitBlur, crop_w: even(sw as f64), crop_h: ch, out_w: w, out_h: h, coverage: keep, note: Some(note), ..base };
        }
        return CropPlan {
            mode: CropMode::Tracked,
            crop_w: even(sw as f64),
            crop_h: ch,
            y: y & !1,
            out_w: w,
            out_h: h,
            keyframes: vec![(0.0, 0.0)],
            note: lim.then(|| crate::i18n::t("Output resolution limited by the source to avoid excessive upscaling.", "Resolução de saída limitada pela fonte para evitar ampliação excessiva.").into()),
            ..base
        };
    }
    // Wider than target: horizontal tracking.
    let cw = even(sh as f64 * aspect).min(sw);
    let ch = sh - sh % 2;
    let frames = a.frames_in(start, end);
    let coverage = if frames.is_empty() { 1.0 } else { frames.iter().map(|f| f.crop_coverage).sum::<f32>() / frames.len() as f32 };
    let (ow, oh, lim) = output_size(cw, ch, aspect, max_out_h);
    let mut notes = Vec::new();
    if lim {
        notes.push(tr!("Output {ow}x{oh}: source height {sh}p limits upscaling to {MAX_UPSCALE}x.", "Saída {ow}x{oh}: a altura da fonte ({sh}p) limita a ampliação a {MAX_UPSCALE}x."));
    }
    let mode = match force {
        Some(m) => m,
        None if coverage < MIN_COVERAGE => {
            notes.push(tr!(
                "Subject spread across the wide frame (tracked crop would keep only {:.0}% of the action) — rendered full frame over a blurred background. You can re-render with the tracked crop.", "A ação está espalhada pelo quadro largo (o corte rastreado manteria só {:.0}% dela) — renderizado com o quadro inteiro sobre fundo desfocado. Você pode renderizar de novo com o corte rastreado.",
                coverage * 100.0
            ));
            CropMode::FitBlur
        }
        None => CropMode::Tracked,
    };
    if mode == CropMode::FitBlur {
        return CropPlan { mode, crop_w: cw, crop_h: ch, out_w: ow, out_h: oh, coverage, note: (!notes.is_empty()).then(|| notes.join(" ")), ..base };
    }
    // ---- trajectory ----
    let centers: Vec<f32> = frames.iter().map(|f| f.crop_center).collect();
    let n = centers.len();
    // median filter (5)
    let med: Vec<f32> = (0..n)
        .map(|i| {
            let mut w: Vec<f32> = centers[i.saturating_sub(2)..(i + 3).min(n)].to_vec();
            w.sort_by(|a, b| a.partial_cmp(b).unwrap());
            w[w.len() / 2]
        })
        .collect();
    let fps = a.fps as f32;
    let dead = 0.07f32; // fraction of source width
    let max_speed = 0.22f32 / fps; // fraction of width per analysis frame
    let mut pos = if n > 0 {
        let k = (fps as usize).clamp(1, n);
        let mut first: Vec<f32> = med[..k].to_vec();
        first.sort_by(|a, b| a.partial_cmp(b).unwrap());
        first[first.len() / 2]
    } else {
        0.5
    };
    let mut kf: Vec<(f64, f64)> = Vec::new();
    let half = cw as f64 / 2.0;
    let to_x = |p: f32| ((p as f64 * sw as f64) - half).clamp(0.0, (sw - cw) as f64);
    for (i, f) in frames.iter().enumerate() {
        let t = (f.t - start).max(0.0);
        if f.cut && i > 0 {
            // Hard cut in the footage: re-frame instantly (look ahead a little).
            let ahead = &med[i..(i + (fps as usize).max(1)).min(n)];
            let mut v = ahead.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let np = v[v.len() / 2];
            kf.push((t - 0.01, to_x(pos)));
            pos = np;
            kf.push((t, to_x(pos)));
            continue;
        }
        let target = med[i];
        let diff = target - pos;
        if diff.abs() > dead {
            let step = (diff.abs() - dead * 0.5).min(max_speed);
            pos += step * diff.signum();
        }
        kf.push((t, to_x(pos)));
    }
    let kf = simplify(&kf, 3.0);
    let moving = kf.windows(2).any(|w| (w[0].1 - w[1].1).abs() > 2.0);
    if !moving {
        notes.push(crate::i18n::t("Static crop centred on the subject.", "Corte fixo centralizado no assunto.").into());
    }
    CropPlan {
        mode: CropMode::Tracked,
        crop_w: cw,
        crop_h: ch,
        out_w: ow,
        out_h: oh,
        keyframes: kf,
        coverage,
        note: (!notes.is_empty()).then(|| notes.join(" ")),
        ..base
    }
}

/// Drop keyframes that lie on the line between their neighbours (tolerance in px).
fn simplify(kf: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    if kf.len() <= 2 {
        return kf.to_vec();
    }
    let mut out = vec![kf[0]];
    for i in 1..kf.len() - 1 {
        let a = *out.last().unwrap();
        let b = kf[i + 1];
        let p = kf[i];
        let interp = if (b.0 - a.0).abs() < 1e-6 { a.1 } else { a.1 + (b.1 - a.1) * (p.0 - a.0) / (b.0 - a.0) };
        if (interp - p.1).abs() > tol || (p.0 - a.0) > 4.0 {
            out.push(p);
        }
    }
    out.push(*kf.last().unwrap());
    // ffmpeg expression nesting: keep it reasonable
    if out.len() > 90 {
        let step = out.len() as f64 / 90.0;
        let mut r: Vec<_> = (0..90).map(|i| out[(i as f64 * step) as usize]).collect();
        r.push(*out.last().unwrap());
        return r;
    }
    out
}

/// Piecewise-linear x(t) expression for the ffmpeg crop filter.
pub fn x_expression(kf: &[(f64, f64)]) -> String {
    if kf.is_empty() {
        return "0".into();
    }
    if kf.len() == 1 || kf.windows(2).all(|w| (w[0].1 - w[1].1).abs() < 1.0) {
        return format!("{:.0}", kf[0].1);
    }
    let mut expr = format!("{:.1}", kf.last().unwrap().1);
    for i in (0..kf.len() - 1).rev() {
        let (t0, x0) = kf[i];
        let (t1, x1) = kf[i + 1];
        let seg = if (t1 - t0).abs() < 1e-4 || (x1 - x0).abs() < 0.5 {
            format!("{x0:.1}")
        } else {
            format!("{x0:.1}+({:.3})*(t-{t0:.3})", (x1 - x0) / (t1 - t0))
        };
        expr = format!("if(lt(t,{t1:.3}),{seg},{expr})");
    }
    format!("if(lt(t,{:.3}),{:.1},{expr})", kf[0].0, kf[0].1)
}

/// The video filter graph for a plan (input label [0:v], output [v]).
pub fn filter_graph(p: &CropPlan) -> String {
    let pre = if p.needs_square_pixels { format!("scale={}:{},setsar=1,", p.src_w, p.src_h) } else { String::new() };
    match p.mode {
        CropMode::Native => format!("[0:v]{pre}scale={}:{}:flags=lanczos,setsar=1,format=yuv420p[v]", p.out_w, p.out_h),
        CropMode::Tracked => {
            let x = x_expression(&p.keyframes);
            // Commas inside expressions must be escaped for the filtergraph parser.
            let x = x.replace(',', "\\,");
            format!(
                "[0:v]{pre}crop=w={}:h={}:x='{}':y={},scale={}:{}:flags=lanczos,setsar=1,format=yuv420p[v]",
                p.crop_w, p.crop_h, x, p.y, p.out_w, p.out_h
            )
        }
        CropMode::FitBlur => format!(
            "[0:v]{pre}split=2[a][b];[a]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},boxblur=24:2,eq=brightness=-0.06:saturation=1.1[bg];[b]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1,format=yuv420p[v]",
            w = p.out_w,
            h = p.out_h
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expr() {
        let e = x_expression(&[(0.0, 100.0), (1.0, 200.0), (2.0, 200.0)]);
        assert!(e.starts_with("if(lt(t,0.000),100.0,"));
        assert!(e.contains("100.0+(100.000)*(t-0.000)"));
        assert_eq!(x_expression(&[(0.0, 50.0), (3.0, 50.4)]), "50");
    }
    #[test]
    fn sizes() {
        // 1080p source → 607x1080 crop → 1080x1920
        assert_eq!(output_size(606, 1080, 9.0 / 16.0, 1920), (1080, 1920, false));
        // 480p source: crop 270x480 → capped at 1.8x = 864 high
        let (w, h, lim) = output_size(270, 480, 9.0 / 16.0, 1920);
        assert_eq!((w, h, lim), (486, 864, true));
        // 16:9 output from a 720p source: plan() caps rows at 1080 for the 1920 setting
        assert_eq!(output_size(1280, 720, 16.0 / 9.0, 1080), (1920, 1080, false));
        // 480p source → 16:9 limited by the 1.8x upscale cap
        assert_eq!(output_size(854, 480, 16.0 / 9.0, 1080), (1536, 864, true));
    }
}
