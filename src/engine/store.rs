//! Les réglages et l'historique, dans le même format que la première version de Rango.
use super::disk::{is_file, join};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};

/// Un choix de l'utilisateur devenu règle : « les .pdf du Bureau vont là », ou restent en place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct TidyRule {
    /// Avec le point.
    pub extension: String,
    pub from: String,
    /// Rien : ces fichiers restent où ils sont.
    pub to: Option<String>,
    pub on: bool,
}

impl Default for TidyRule { fn default() -> Self { TidyRule { extension: String::new(), from: String::new(), to: None, on: true } } }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub excluded: Vec<String>,
    /// Vrai une fois la question des dossiers exclus passée.
    pub welcomed: bool,
    pub protect_projects: bool,
    /// « windows », « clair » ou « sombre ».
    pub theme: String,
    /// « windows », « fr » ou « en ».
    pub language: String,
    /// Règles de rangement coupées par l'utilisateur.
    pub tidy_off: Vec<String>,
    pub tidy_rules: Vec<TidyRule>,
}

impl Default for Settings {
    fn default() -> Self { Settings { excluded: vec![], welcomed: false, protect_projects: true, theme: "windows".into(), language: "windows".into(), tidy_off: vec![], tidy_rules: vec![] } }
}

pub fn folder() -> String {
    std::env::var("RANGO_DATA").unwrap_or_else(|_| join(&std::env::var("LOCALAPPDATA").unwrap_or_default(), "Rango"))
}

fn read<T: for<'a> Deserialize<'a>>(path: &str) -> Option<T> { serde_json::from_str(fs::read_to_string(path).ok()?.trim_start_matches('\u{feff}')).ok() }

fn write(path: &str, value: &impl Serialize) -> bool {
    let temp = format!("{path}.tmp");
    let go = || -> std::io::Result<()> {
        if let Some(up) = super::disk::parent(path) { fs::create_dir_all(up)? }
        fs::write(&temp, serde_json::to_string_pretty(value)?)?;
        fs::rename(&temp, path)
    };
    go().is_ok()
}

impl Settings {
    /// Un fichier illisible ne doit pas faire oublier les exclusions en silence : on repose la question.
    pub fn load(folder: &str) -> Self { read(&join(folder, "reglages.json")).unwrap_or_default() }
    pub fn save(&self, folder: &str) -> bool { write(&join(folder, "reglages.json"), self) }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    pub when: DateTime<Local>,
    pub kind: String,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub freed: u64,
    #[serde(default)]
    pub recycled: u64,
    #[serde(default)]
    pub restored: bool,
}

/// Le journal : une fiche par action, et à côté la liste complète des fichiers.
#[derive(Clone)]
pub struct History { folder: String, pub items: Vec<Item> }

#[derive(Clone, Debug, PartialEq)]
pub struct Move { pub from: String, pub to: String }

fn new_id(kind: &str) -> String { format!("{}-{kind}", Local::now().format("%Y%m%d-%H%M%S%3f")) }

impl History {
    pub fn new(data: &str) -> Self {
        let folder = join(data, "historique");
        let items = read(&join(&folder, "index.json")).unwrap_or_default();
        History { folder, items }
    }

    pub fn list_path(&self, id: &str) -> String { join(&self.folder, &format!("{id}.txt")) }
    pub fn has_list(&self, id: &str) -> bool { is_file(&self.list_path(id)) }
    pub fn total_freed(&self) -> u64 { self.items.iter().map(|i| i.freed).sum() }
    pub fn save(&self) -> bool { write(&join(&self.folder, "index.json"), &self.items) }

    fn insert(&mut self, id: String, kind: &str, title: &str, detail: &str, freed: u64, recycled: u64) {
        self.items.insert(0, Item { id, when: Local::now(), kind: kind.into(), title: title.into(), detail: detail.into(), freed, recycled, restored: false });
        self.save();
    }

    pub fn note(&mut self, kind: &str, title: &str, detail: &str) { self.insert(new_id(kind), kind, title, detail, 0, 0) }

    pub fn begin(&self, kind: &str) -> Pending {
        let id = new_id(kind);
        Pending { path: self.list_path(&id), folder: self.folder.clone(), id, kind: kind.into(), file: None }
    }

    pub fn commit(&mut self, log: Pending, title: &str, detail: &str, freed: u64, recycled: u64) -> String {
        self.insert(log.id.clone(), &log.kind, title, detail, freed, recycled);
        log.id
    }

    fn lines(&self, id: &str) -> Vec<String> { fs::read_to_string(self.list_path(id)).unwrap_or_default().trim_start_matches('\u{feff}').lines().map(Into::into).collect() }

    /// Les fichiers qu'une action a mis à la Corbeille.
    pub fn recycled_files(&self, id: &str) -> Vec<String> { self.lines(id).iter().filter_map(|l| l.strip_prefix("Corbeille\t")).map(Into::into).collect() }

    /// Les déplacements d'un rangement, pour l'annuler.
    pub fn moves(&self, id: &str) -> Vec<Move> {
        self.lines(id).iter().filter_map(|l| l.strip_prefix("Déplacé\t")?.split_once('\t')).map(|(from, to)| Move { from: from.into(), to: to.into() }).collect()
    }
}

/// Écrit chaque fichier dès qu'il est traité : même si l'appli s'arrête net, la trace existe.
pub struct Pending { id: String, kind: String, folder: String, path: String, file: Option<fs::File> }

impl Pending {
    pub fn add(&mut self, path: &str, recycled: bool) { self.line(&format!("{}\t{path}", if recycled { "Corbeille" } else { "Effacé" })); }

    /// Faux si la trace n'a pas pu être écrite : le déplacement ne doit alors pas avoir lieu.
    #[must_use]
    pub fn moving(&mut self, from: &str, to: &str) -> bool { self.line(&format!("Déplacé\t{from}\t{to}")) }

    fn line(&mut self, text: &str) -> bool {
        if self.file.is_none() {
            let _ = fs::create_dir_all(&self.folder);
            self.file = fs::File::create(&self.path).ok();
        }
        self.file.as_mut().is_some_and(|f| f.write_all(format!("{text}\r\n").as_bytes()).is_ok())
    }
}
