//! TikTake core engine — independent of the desktop shell so it can be tested headless.

#[macro_use]
pub mod i18n;
pub mod ai;
pub mod analysis;
pub mod convert;
pub mod crop;
pub mod db;
pub mod discovery;
pub mod ffmpeg;
pub mod highlights;
pub mod media_url;
pub mod models;
pub mod music;
pub mod pipeline;
pub mod render;
pub mod settings;
pub mod sources;
pub mod viral;
