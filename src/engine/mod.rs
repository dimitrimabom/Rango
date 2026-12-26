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
