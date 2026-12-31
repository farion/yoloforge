//! UI language is a local preference. Never translate user content or API values.
use serde::{Deserialize, Serialize};
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/i18n/support/imports_3.rs"
));
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Auto,
    English,
    German,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Auto, Self::English, Self::German];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::English => "English",
            Self::German => "Deutsch",
        }
    }

    pub fn resolve(self, locale: &str) -> Self {
        match self {
            Self::Auto => {
                let language = locale.split(['_', '-', '.', '@']).next().unwrap_or("");
                if language.eq_ignore_ascii_case("de") {
                    Self::German
                } else {
                    Self::English
                }
            }
            explicit => explicit,
        }
    }
}

// One desktop process has one local preference, shared with backend workers.
// Independent render tests use thread-local preferences instead.
#[cfg(not(test))]
static GERMAN: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/i18n/support/thread_local.rs"
));

pub fn is_german() -> bool {
    #[cfg(test)]
    {
        GERMAN.with(Cell::get)
    }
    #[cfg(not(test))]
    {
        GERMAN.load(Ordering::Relaxed)
    }
}

pub fn set_language(language: Language) {
    let locale = system_locale();
    let german = language.resolve(&locale) == Language::German;
    #[cfg(test)]
    GERMAN.with(|current| current.set(german));
    #[cfg(not(test))]
    GERMAN.store(german, Ordering::Relaxed);
}

fn system_locale() -> String {
    // sys-locale uses native APIs on Windows/macOS, locale environment on Unix.
    // LC_ALL and LC_MESSAGES must take precedence over LANG for message language.
    #[cfg(unix)]
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                return value;
            }
        }
    }
    sys_locale::get_locale().unwrap_or_else(|| "en".into())
}

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

/// Re-render retained UI metadata after switching languages. Only use for
/// application-owned titles/help text, never for user content or server output.
pub fn label(text: &str) -> &str {
    CATALOG
        .iter()
        .find_map(|(key, de, en)| {
            (*key == text || *de == text || *en == text).then_some(if is_german() {
                *de
            } else {
                *en
            })
        })
        .unwrap_or(text)
}

#[cfg(test)]
#[path = "../tests/unit/i18n/tests.rs"]
mod tests;
