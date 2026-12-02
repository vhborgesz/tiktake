//! Minimal runtime i18n for user-facing backend text (English / Brazilian Portuguese).
//!
//! The active language is process-wide: a desktop app shows one language at a time.
//! Text produced by a run (notes, justifications, logs) is stored in the language that
//! was active when it was generated.

use std::sync::atomic::{AtomicBool, Ordering};

static PT: AtomicBool = AtomicBool::new(false);

/// Accepts "en", "pt-BR"/"pt", or "auto" (system locale).
pub fn set_lang(code: &str) {
    let pt = match code {
        "auto" | "" => sys_locale::get_locale().map(|l| l.to_lowercase().starts_with("pt")).unwrap_or(false),
        c => c.to_lowercase().starts_with("pt"),
    };
    PT.store(pt, Ordering::Relaxed);
}

pub fn lang() -> &'static str {
    if pt() { "pt-BR" } else { "en" }
}

#[inline]
pub fn pt() -> bool {
    PT.load(Ordering::Relaxed)
}

/// Pick a static string for the active language.
#[inline]
pub fn t(en: &'static str, pt_br: &'static str) -> &'static str {
    if pt() { pt_br } else { en }
}

/// `format!` with an English and a Portuguese template (same arguments, same order).
#[macro_export]
macro_rules! tr {
    ($en:literal, $pt:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::pt() { format!($pt $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
