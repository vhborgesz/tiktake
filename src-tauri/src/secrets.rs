//! API keys in the OS credential store (Windows Credential Manager, macOS
//! Keychain, Linux kernel keyring). Values never travel to the web UI.

use anyhow::{anyhow, Result};

const SERVICE: &str = "app.tiktake.desktop";
pub const PROVIDERS: &[&str] = &["youtube", "anthropic"];

fn entry(provider: &str) -> Result<keyring::Entry> {
    if !PROVIDERS.contains(&provider) {
        return Err(anyhow!("unknown provider {provider}"));
    }
    Ok(keyring::Entry::new(SERVICE, provider)?)
}

pub fn set(provider: &str, value: &str) -> Result<()> {
    let v = value.trim();
    if v.is_empty() {
        return delete(provider);
    }
    entry(provider)?.set_password(v)?;
    Ok(())
}

pub fn get(provider: &str) -> Option<String> {
    entry(provider).ok()?.get_password().ok().filter(|s| !s.is_empty())
}

pub fn delete(provider: &str) -> Result<()> {
    match entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Show only the last 4 characters.
pub fn masked(provider: &str) -> Option<String> {
    get(provider).map(|k| {
        let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        format!("••••{tail}")
    })
}
