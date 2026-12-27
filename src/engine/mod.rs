//! Le moteur : rien ici ne dépend de l'interface.
pub mod analyze;
pub mod bin;
pub mod clean;
pub mod disk;
pub mod dup;
pub mod fmt;
pub mod index;
pub mod store;
pub mod tidy;
#[cfg(test)]
mod tests;

/// Vrai en anglais. Chaque texte est écrit dans les deux langues, côte à côte.
static ENGLISH: AtomicBool = AtomicBool::new(false);
pub fn english() -> bool { ENGLISH.load(Ordering::Relaxed) }
pub fn speak(english: bool) { ENGLISH.store(english, Ordering::Relaxed) }
pub fn dit<'a>(fr: &'a str, en: &'a str) -> &'a str { if english() { en } else { fr } }
/// Comme `format!`, avec les deux langues.
#[macro_export]
macro_rules! dire { ($fr:literal, $en:literal $(, $a:expr)* $(,)?) => { if $crate::engine::english() { format!($en $(, $a)*) } else { format!($fr $(, $a)*) } }; }

/// Le français si Windows est en français, l'anglais sinon.
pub fn windows_is_french() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetUserDefaultUILanguage() -> u16; }
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x0c }
}

use std::sync::atomic::{AtomicBool, Ordering};

/// Demande d'arrêt d'une lecture. Une lecture interrompue ne rend jamais un résultat partiel.
#[derive(Default)]
pub struct Stop(AtomicBool);

impl Stop {
    pub fn ask(&self) { self.0.store(true, Ordering::Relaxed) }
    pub fn asked(&self) -> bool { self.0.load(Ordering::Relaxed) }
}

/// Reçoit le nom de l'étape en cours.
pub type Progress<'a> = &'a (dyn Fn(&str) + Sync);

#[derive(Clone, Debug)]
pub struct Skipped { pub path: String, pub bytes: u64, pub reason: String }

/// Ce qu'une suppression a vraiment fait.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Effacé pour de bon : la place est libre tout de suite.
    pub freed: u64,
    /// Dans la Corbeille : la place sera libre quand elle sera vidée.
    pub recycled: u64,
    pub files: usize,
    pub skipped: Vec<Skipped>,
    pub history: Option<String>,
}

impl Outcome {
    pub fn skipped_bytes(&self) -> u64 { self.skipped.iter().map(|s| s.bytes).sum() }
    pub(crate) fn skip(&mut self, path: &str, bytes: u64, reason: &str) { self.skipped.push(Skipped { path: path.into(), bytes, reason: reason.into() }) }
}
