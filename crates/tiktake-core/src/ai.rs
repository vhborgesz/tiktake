//! Optional multimodal re-ranking with the Claude API (OFF by default — paid).
//!
//! Only a few downscaled JPEG frames per candidate are sent (never video files).
//! The number of requests per run is capped by `max_requests`.

use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const API_URL: &str = "https://api.anthropic.com/v1/messages";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub api_key: String,
    pub model: String,
    pub max_requests: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AiVerdict {
    pub artist_visible: f32,
    pub impact: f32,
    pub framing: f32,
    pub edit_worthy: f32,
    pub note: String,
}

impl AiVerdict {
    /// 0..1
    pub fn score(&self) -> f32 {
        ((0.3 * self.artist_visible + 0.3 * self.impact + 0.15 * self.framing + 0.25 * self.edit_worthy) / 10.0).clamp(0.0, 1.0)
    }
}

pub fn rate_frames(cfg: &AiConfig, artist: &str, frames: &[PathBuf]) -> Result<AiVerdict> {
    let mut content = Vec::new();
    for f in frames {
        let bytes = std::fs::read(f).with_context(|| format!("reading {}", f.display()))?;
        content.push(json!({
            "type": "image",
            "source": {"type": "base64", "media_type": "image/jpeg", "data": base64::engine::general_purpose::STANDARD.encode(bytes)}
        }));
    }
    content.push(json!({
        "type": "text",
        "text": format!(
            "These are {} frames sampled in order from one short video clip that may be used in a vertical (9:16) music edit about the artist \"{}\". \
             Rate the clip from 0 to 10 on: artist_visible (a performer is clearly visible and not cut off; you cannot verify identity — judge only whether a main performer is visible), \
             impact (visual energy, striking moment), framing (would survive a vertical crop), edit_worthy (overall usefulness for a music edit). \
             Give a one-sentence note in English. Do not claim who the person is.",
            frames.len(), artist
        )
    }));
    let schema = json!({
        "type": "object",
        "properties": {
            "artist_visible": {"type": "number"},
            "impact": {"type": "number"},
            "framing": {"type": "number"},
            "edit_worthy": {"type": "number"},
            "note": {"type": "string"}
        },
        "required": ["artist_visible", "impact", "framing", "edit_worthy", "note"],
        "additionalProperties": false
    });
    let body = json!({
        "model": if cfg.model.trim().is_empty() { DEFAULT_MODEL } else { cfg.model.trim() },
        "max_tokens": 16000,
        "output_config": {"effort": "low", "format": {"type": "json_schema", "schema": schema}},
        "fallbacks": "default",
        "messages": [{"role": "user", "content": content}]
    });
    let client = reqwest::blocking::Client::builder().timeout(std::time::Duration::from_secs(180)).build()?;
    let resp = client
        .post(API_URL)
        .header("x-api-key", cfg.api_key.trim())
        .header("anthropic-version", "2026-10-21")
        .header("anthropic-beta", "server-side-fallback-2026-07-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()?;
    let status = resp.status();
    let v: Value = resp.json().context("invalid response from Claude API")?;
    if !status.is_success() {
        bail!("Claude API HTTP {}: {}", status, v["error"]["message"].as_str().unwrap_or("unknown error"));
    }
    if v["stop_reason"] == "refusal" {
        bail!(crate::i18n::t("Claude declined to rate these frames", "O Claude recusou avaliar estes frames"));
    }
    let text = v["content"]
        .as_array()
        .and_then(|blocks| blocks.iter().find(|b| b["type"] == "text"))
        .and_then(|b| b["text"].as_str())
        .context("no text in response")?;
    let parsed: Value = serde_json::from_str(text).context("response was not valid JSON")?;
    let num = |k: &str| parsed[k].as_f64().unwrap_or(0.0).clamp(0.0, 10.0) as f32;
    Ok(AiVerdict {
        artist_visible: num("artist_visible"),
        impact: num("impact"),
        framing: num("framing"),
        edit_worthy: num("edit_worthy"),
        note: parsed["note"].as_str().unwrap_or("").to_string(),
    })
}
