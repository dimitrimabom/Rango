//! Les chemins et la lecture du disque.
use crate::engine::dit;
use super::{Stop, index::DiskIndex};
use std::{fs, os::windows::fs::{MetadataExt, OpenOptionsExt}, sync::Arc};
use windows::{Win32::{Foundation::HANDLE, Storage::FileSystem::*, System::Com::CoTaskMemFree, UI::Shell::*}, core::{GUID, HSTRING}};

pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;
pub const REPARSE: u32 = 0x400;

/// Un fichier vu pendant un parcours. Les dates sont celles de Windows, en dixièmes de microseconde depuis 1601.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub path: String, pub size: u64, pub attributes: u32, pub written: u64, pub created: u64 }

// ---- Chemins ----

fn fold_char(c: char) -> char {
    if c.is_ascii() { return c.to_ascii_uppercase() }
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) { (Some(x), None) => x, _ => c }
}

/// Clé de comparaison sans tenir compte des majuscules, comme Windows.
pub fn fold(s: &str) -> String { s.chars().map(fold_char).collect() }

pub fn same(a: &str, b: &str) -> bool { a.chars().map(fold_char).eq(b.chars().map(fold_char)) }

/// Ce qui reste de `s` après `start`, sans tenir compte des majuscules.
pub fn after<'a>(s: &'a str, start: &str) -> Option<&'a str> {
    let mut rest = s.chars();
    for c in start.chars() { if fold_char(rest.next()?) != fold_char(c) { return None } }
    Some(rest.as_str())
}

/// Vrai si `path` est ce dossier ou se trouve dedans. « Dev2 » n'est pas dans « Dev ».
pub fn is_under(path: &str, folder: &str) -> bool {
    after(path, folder).is_some_and(|r| r.is_empty() || folder.ends_with('\\') || r.starts_with('\\'))
}

pub fn join(folder: &str, name: &str) -> String { if folder.ends_with('\\') { format!("{folder}{name}") } else { format!("{folder}\\{name}") } }

pub fn name(path: &str) -> &str { path.rsplit('\\').next().unwrap_or(path) }

/// L'extension en minuscules, sans le point.
pub fn ext(path: &str) -> String { name(path).rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase()) }

pub fn stem(path: &str) -> &str { let n = name(path); n.rsplit_once('.').map_or(n, |(s, _)| s) }

/// Le dossier parent, ou rien pour la racine d'un disque.
pub fn parent(path: &str) -> Option<&str> {
    let (up, last) = path.rsplit_once('\\')?;
    if last.is_empty() { return None }
    Some(if up.ends_with(':') { &path[..up.len() + 1] } else { up })
}

pub fn root(path: &str) -> &str { path.get(..3).filter(|r| r.ends_with(":\\")).unwrap_or(path) }

/// Chemin complet, noms longs, sans barre finale (sauf une racine de disque).
pub fn normalize(path: &str) -> String {
    let mut full = std::path::absolute(path).map_or_else(|_| path.to_string(), |p| p.to_string_lossy().into_owned());
    if full.contains('~') {
        let mut b = vec![0u16; 32768];
        let n = unsafe { GetLongPathNameW(&HSTRING::from(&full), Some(&mut b)) } as usize;
        if n > 0 && n < b.len() { full = String::from_utf16_lossy(&b[..n]) }
    }
    while full.ends_with('\\') && !full.ends_with(":\\") { full.pop(); }
    full
}

/// Suit les raccourcis de dossier (jonctions) jusqu'à la vraie cible.
pub fn real_path(path: &str) -> String {
    let Ok(p) = fs::canonicalize(path) else { return path.into() };
    let p = p.to_string_lossy();
    match p.strip_prefix(r"\\?\UNC\") { Some(net) => format!(r"\\{net}"), None => p.strip_prefix(r"\\?\").unwrap_or(&p).to_string() }
}

// ---- Emplacements ----

/// Les emplacements de l'ordinateur. Remplaçable par un faux disque dans les tests.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub drive: String, pub profile: String, pub local: String, pub roaming: String, pub temp: String, pub windows: String,
    pub downloads: String, pub documents: String, pub desktop: String, pub music: String, pub pictures: String, pub videos: String,
    /// Les dossiers personnels où l'on cherche les doublons.
    pub personal: Vec<String>,
    pub programs: Vec<String>,
    /// Faux pour le faux disque des tests : un navigateur ouvert sur ce PC ne le concerne pas.
    pub real: bool,
}

fn known(id: &GUID) -> String {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) else { return String::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        if s.is_empty() { s } else { normalize(&s) }
    }
}

impl Places {
    pub fn current() -> Places {
        let (windows, profile) = (known(&FOLDERID_Windows), known(&FOLDERID_Profile));
        let downloads = match known(&FOLDERID_Downloads) { d if d.is_empty() => join(&profile, "Downloads"), d => d };
        let (documents, desktop, music) = (known(&FOLDERID_Documents), known(&FOLDERID_Desktop), known(&FOLDERID_Music));
        let (pictures, videos) = (known(&FOLDERID_Pictures), known(&FOLDERID_Videos));
        let mut personal: Vec<String> = vec![];
        for p in [&documents, &downloads, &music, &pictures, &videos, &desktop] {
            if !p.is_empty() && !personal.iter().any(|o| same(o, p)) { personal.push(p.clone()) }
        }
        Places {
            drive: root(&windows).into(), local: known(&FOLDERID_LocalAppData), roaming: known(&FOLDERID_RoamingAppData), temp: normalize(&std::env::temp_dir().to_string_lossy()),
            programs: [known(&FOLDERID_ProgramFiles), known(&FOLDERID_ProgramFilesX86), known(&FOLDERID_ProgramData)].into_iter().filter(|p| !p.is_empty()).collect(),
            windows, profile, downloads, documents, desktop, music, pictures, videos, personal, real: true,
        }
    }

    /// Le chemin tel que l'Explorateur le montre : « Téléchargements\a.zip ».
    pub fn label(&self, path: &str) -> String {
        for (folder, name) in [(&self.downloads, dit("Téléchargements", "Downloads")), (&self.desktop, dit("Bureau", "Desktop")), (&self.music, dit("Musique", "Music")), (&self.pictures, dit("Images", "Pictures")), (&self.videos, dit("Vidéos", "Videos")), (&self.documents, "Documents")] {
            if !folder.is_empty() && is_under(path, folder) { return format!("{name}{}", after(path, folder).unwrap()) }
        }
        if same(path, &self.profile) { return dit("Dossier personnel", "Personal folder").into() }
        if is_under(path, &self.profile) { after(path, &self.profile).unwrap().trim_start_matches('\\').into() } else { path.into() }
    }

    /// Place totale et place libre du disque.
    pub fn space(&self) -> (u64, u64) {
        let (mut free, mut total) = (0, 0);
        unsafe { let _ = GetDiskFreeSpaceExW(&HSTRING::from(&self.drive), None, Some(&mut total), Some(&mut free)); }
        (total, free)
    }
}

// ---- Exclusions ----

/// Les dossiers que l'utilisateur interdit. Un dossier exclu n'est jamais ouvert.
#[derive(Clone, Default)]
pub struct Exclusions {
    folders: Arc<Vec<String>>,
    /// L'index à utiliser pour lire le disque, s'il y en a un.
    pub index: Option<Arc<DiskIndex>>,
}

impl Exclusions {
    pub fn new<S: AsRef<str>>(folders: &[S]) -> Self {
        let mut all: Vec<String> = vec![];
        for f in folders {
            for p in [normalize(f.as_ref()), normalize(&real_path(f.as_ref()))] { if !all.iter().any(|o| same(o, &p)) { all.push(p) } }
        }
        Exclusions { folders: Arc::new(all), index: None }
    }
    pub fn with(&self, index: Arc<DiskIndex>) -> Self { Exclusions { folders: self.folders.clone(), index: Some(index) } }
    pub fn contains(&self, path: &str) -> bool { self.folders.iter().any(|f| is_under(path, f)) }
}

// ---- Lecture ----

/// Les dossiers OneDrive portent aussi l'attribut « point d'analyse », mais ce ne sont pas des liens.
pub(crate) fn is_link(attributes: u32) -> bool { attributes & REPARSE != 0 && attributes & 0x80000 == 0 }

/// Fichier qui n'est pas vraiment sur le disque (OneDrive en ligne seulement).
pub fn is_online_only(attributes: u32) -> bool { attributes & (0x400000 | 0x40000 | 0x1000) != 0 }

pub type Enter<'a> = Option<&'a dyn Fn(&str) -> bool>;

/// Tous les fichiers d'un dossier. N'entre ni dans les dossiers exclus, ni dans les liens et jonctions.
/// `enter` peut refuser d'autres dossiers.
pub fn walk(top: &str, ex: &Exclusions, stop: &Stop, enter: Enter, see: &mut dyn FnMut(Entry)) {
    if top.is_empty() || ex.contains(top) { return }
    if !fs::symlink_metadata(top).is_ok_and(|m| m.is_dir() && !is_link(m.file_attributes())) { return }
    if enter.is_some_and(|e| !e(top)) { return }
    let index = ex.index.as_ref().filter(|i| i.covers(top));
    let mut todo = vec![top.to_string()];
    while let Some(folder) = todo.pop() {
        if stop.asked() { return }
        let mut go = |name: &str, attributes: u32| {
            if is_link(attributes) { return }
            let p = join(&folder, name);
            if !ex.contains(&p) && enter.is_none_or(|e| e(&p)) { todo.push(p) }
        };
        if let Some(index) = index {
            let known = index.get(&folder);
            for f in &known.files { see(Entry { path: join(&folder, &f.name), size: f.size, attributes: f.attributes, written: f.written, created: f.created }) }
            for s in &known.subs { go(&s.0, s.1) }
            continue;
        }
        let Ok(items) = fs::read_dir(&folder) else { continue };
        for i in items.flatten() {
            let Ok(m) = i.metadata() else { continue };
            let name = i.file_name();
            let name = name.to_string_lossy();
            if m.file_attributes() & 0x10 != 0 { go(&name, m.file_attributes()) }
            else { see(Entry { path: join(&folder, &name), size: m.file_size(), attributes: m.file_attributes(), written: m.last_write_time(), created: m.creation_time() }) }
        }
    }
}

pub fn files(top: &str, ex: &Exclusions, stop: &Stop, enter: Enter) -> Vec<Entry> {
    let mut all = vec![];
    walk(top, ex, stop, enter, &mut |f| all.push(f));
    all
}

/// Les sous-dossiers directs, sans les liens ni les dossiers exclus.
pub fn folders(parent: &str, ex: &Exclusions) -> Vec<String> {
    if ex.contains(parent) { return vec![] }
    let Ok(items) = fs::read_dir(parent) else { return vec![] };
    items.flatten().filter(|i| i.metadata().is_ok_and(|m| m.file_attributes() & 0x10 != 0 && m.file_attributes() & REPARSE == 0))
        .map(|i| join(parent, &i.file_name().to_string_lossy())).filter(|p| !ex.contains(p)).collect()
}

/// Un fichier tel qu'il est maintenant sur le disque, sans suivre un lien.
pub fn now(path: &str) -> Option<Entry> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.file_attributes() & 0x10 == 0).then(|| Entry { path: path.into(), size: m.file_size(), attributes: m.file_attributes(), written: m.last_write_time(), created: m.creation_time() })
}

pub fn is_file(path: &str) -> bool { now(path).is_some() }

/// Vrai si un programme tient ce fichier ouvert.
pub fn is_locked(path: &str) -> bool {
    match fs::OpenOptions::new().read(true).share_mode(0).open(path) { Ok(_) => false, Err(e) => e.kind() != std::io::ErrorKind::NotFound }
}

/// Déplace un fichier sans jamais en écraser un autre.
pub fn move_file(from: &str, to: &str) -> bool {
    let long = |p: &str| HSTRING::from(if p.starts_with(r"\\") { p.to_string() } else { format!(r"\\?\{p}") });
    unsafe { MoveFileExW(&long(from), &long(to), MOVE_FILE_FLAGS(0)).is_ok() }
}

/// Deux noms qui ont le même identifiant sont un seul et même fichier.
pub fn file_id(path: &str) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    let f = fs::File::open(path).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i).ok()? };
    Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
}
