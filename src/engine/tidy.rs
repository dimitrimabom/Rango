//! Remet à leur place les fichiers isolés, posés directement dans Téléchargements, sur le Bureau ou à la racine du profil.
//! Un fichier déjà dans un sous-dossier a été rangé par quelqu'un : il ne bouge jamais.
use crate::engine::dit;
use crate::dire;
use super::{english, Progress, Skipped, Stop, analyze::among, clean::filetime_now, disk::*, dup, fmt, store::{History, Move, Settings}};
use regex::Regex;
use std::{collections::{HashMap, HashSet}, fs, path::Path, sync::LazyLock};

/// Un mot en français et en anglais.
type Both = (&'static str, &'static str);

/// Une sorte de fichier et le dossier où elle va d'habitude.
pub struct Kind { pub id: &'static str, one: Both, many: Both, rule: Both, types: &'static str, home: fn(&Places) -> &String, folder: Both }

impl Kind {
    pub fn rule(&self) -> &'static str { dit(self.rule.0, self.rule.1) }
    pub fn destination(&self, at: &Places) -> Option<String> { let h = (self.home)(at); 
        if h.is_empty() { return None }
        // Un dossier déjà créé dans l'autre langue sert encore : jamais deux dossiers pour la même chose.
        // Sauf les captures : « Screenshots » est aussi un dossier de Windows.
        let (mine, other) = if english() { (self.folder.1, self.folder.0) } else { self.folder };
        let (mine, other) = (join(h, mine), join(h, other));
        Some(if self.id != "captures" && !Path::new(&mine).is_dir() && Path::new(&other).is_dir() { other } else { mine })
    }
}

pub static KINDS: [Kind; 7] = [
    Kind { id: "captures", one: ("capture d’écran", "screenshot"), many: ("captures d’écran", "screenshots"), rule: ("Les captures d’écran", "Screenshots"), types: " png jpg jpeg ", home: |p| &p.pictures, folder: ("Captures", "Screenshots") },
    Kind { id: "musiques", one: ("musique", "track"), many: ("musiques", "tracks"), rule: ("Les musiques isolées", "Loose tracks"), types: " mp3 flac wav m4a aac ogg opus wma ", home: |p| &p.music, folder: ("Morceaux", "Tracks") },
    Kind { id: "images", one: ("image", "picture"), many: ("images", "pictures"), rule: ("Les images", "Pictures"), types: " jpg jpeg png gif bmp webp heic tif tiff svg ", home: |p| &p.pictures, folder: ("Téléchargées", "Downloaded") },
    Kind { id: "videos", one: ("vidéo", "video"), many: ("vidéos", "videos"), rule: ("Les vidéos", "Videos"), types: " mp4 mkv avi mov wmv webm m4v ", home: |p| &p.videos, folder: ("Téléchargées", "Downloaded") },
    Kind { id: "installateurs", one: ("installateur", "installer"), many: ("installateurs", "installers"), rule: ("Les installateurs", "Installers"), types: " exe msi msix msixbundle apk ", home: |p| &p.downloads, folder: ("Installateurs", "Installers") },
    Kind { id: "archives", one: ("archive", "archive"), many: ("archives", "archives"), rule: ("Les archives", "Archives"), types: " zip rar 7z iso ", home: |p| &p.downloads, folder: ("Archives", "Archives") },
    Kind { id: "documents", one: ("document", "document"), many: ("documents", "documents"), rule: ("Les documents PDF et Office", "PDF and Office documents"), types: " pdf doc docx odt rtf xls xlsx ods ppt pptx odp epub ", home: |p| &p.documents, folder: ("À trier", "To sort") },
];

#[derive(Clone, Debug)]
pub struct TidyGroup { pub label: String, pub to: String, pub files: Vec<Entry>, pub on: bool }

/// Un fichier que Rango ne sait pas classer seul.
#[derive(Clone, Debug)]
pub struct Ask {
    pub file: Entry,
    pub choices: Vec<String>,
    /// Le dossier choisi, ou rien pour laisser en place.
    pub to: Option<String>,
    pub always: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Plan { pub groups: Vec<TidyGroup>, pub asks: Vec<Ask>, pub protected: usize }

#[derive(Clone, Debug, Default)]
pub struct Tidied { pub moved: usize, pub skipped: Vec<Skipped>, pub history: Option<String> }

/// Un nom qui ne dit rien du contenu.
static VAGUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(sans titre|untitled|sans nom|unnamed|nouveau|new|document|doc|image|img|photo|scan|download|téléchargement|fichier|file)[ _\-]?\(?\d*\)?$").unwrap());
static SCREENSHOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(capture d.?.?écran|capture|screenshot|screen shot|screenshot_)").unwrap());

fn kind_of(path: &str) -> Option<&'static Kind> {
    let e = ext(path);
    KINDS.iter().find(|k| among(k.types, &e) && (k.id != "captures" || SCREENSHOT.is_match(name(path))))
}

/// Le genre d'un fichier d'après son extension, pour choisir son dessin.
pub fn sort_of(path: &str) -> &'static str { let e = ext(path); KINDS.iter().find(|k| k.id != "captures" && among(k.types, &e)).map_or("", |k| k.id) }

pub fn same_drive(a: &str, b: &str) -> bool { same(root(a), root(b)) }

/// Rien si la lecture a été interrompue.
pub fn plan(at: &Places, ex: &Exclusions, settings: &Settings, progress: Progress, stop: &Stop) -> Option<Plan> {
    progress(dit("Lecture de vos dossiers", "Reading your folders"));
    let links = dup::links(at, ex, stop);
    let wall = dup::wallpaper();
    let mut groups: HashMap<(usize, String), Vec<Entry>> = HashMap::new();
    let mut plan = Plan::default();
    let mut done: Vec<&String> = vec![];
    for top in [&at.downloads, &at.desktop, &at.profile, &at.music] {
        if top.is_empty() || done.iter().any(|d| same(d, top)) { continue }
        done.push(top);
        let files = files(top, ex, stop, Some(&|p| same(p, top)));
        // Un programme posé là avec ses fichiers : on ne le démonte pas.
        if files.iter().any(|f| ext(&f.path) == "dll") { continue }
        // « film.mkv » et « film.srt » vont ensemble : les séparer casserait quelque chose.
        let mut kinds: HashMap<String, HashSet<Option<&str>>> = HashMap::new();
        for f in &files { kinds.entry(fold(stem(&f.path))).or_default().insert(kind_of(&f.path).map(|k| k.id)); }
        for f in files {
            if f.attributes & (HIDDEN | SYSTEM | REPARSE) != 0 || is_online_only(f.attributes) || kinds[&fold(stem(&f.path))].len() > 1 { continue }
            let Some(kind) = kind_of(&f.path) else { continue };
            if same(top, &at.music) && kind.id != "musiques" { continue }
            // Téléchargement peut-être encore en cours.
            if f.written > filetime_now() - 10 * 60 * 10_000_000 { continue }
            if (settings.protect_projects && links.used_by(&f.path).is_some()) || same(&f.path, &wall) { plan.protected += 1; continue }

            let dotted = format!(".{}", ext(&f.path));
            let own = settings.tidy_rules.iter().find(|r| r.on && same(&r.extension, &dotted) && same(&r.from, top));
            let to = match own {
                Some(r) => r.to.clone(),
                None if settings.tidy_off.iter().any(|o| o == kind.id) => None,
                None => kind.destination(at),
            };
            let Some(to) = to.filter(|t| !ex.contains(t) && same_drive(&f.path, t)) else { continue };
            if own.is_none() && (VAGUE.is_match(stem(&f.path)) || (same(top, &at.desktop) && matches!(kind.id, "documents" | "images"))) {
                plan.asks.push(Ask { file: f, choices: vec![to.clone()], to: Some(to), always: false });
                continue;
            }
            groups.entry((KINDS.iter().position(|k| k.id == kind.id).unwrap(), to)).or_default().push(f);
        }
    }
    if stop.asked() { return None }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    plan.groups = groups.into_iter().map(|((k, to), files)| TidyGroup { label: fmt::count(files.len(), dit(KINDS[k].one.0, KINDS[k].one.1), dit(KINDS[k].many.0, KINDS[k].many.1)), to, files, on: true }).collect();
    Some(plan)
}

/// Déplace ce que l'aperçu montrait, et rien d'autre. N'écrase jamais un fichier.
pub fn apply(plan: &Plan, ex: &Exclusions, history: &mut History, progress: Progress) -> Tidied {
    let mut r = Tidied::default();
    let mut log = history.begin("rangement");
    let moves = plan.groups.iter().filter(|g| g.on).flat_map(|g| g.files.iter().map(|f| (f, &g.to))).chain(plan.asks.iter().filter_map(|a| Some((&a.file, a.to.as_ref()?))));
    for (f, folder) in moves {
        progress(name(&f.path));
        if ex.contains(&f.path) || ex.contains(folder) { continue }
        let Some(now) = now(&f.path) else { continue };
        let why = if now.size != f.size || now.written != f.written { dit("Modifié depuis l’aperçu", "Changed since the preview") }
            else if !same_drive(&f.path, folder) { dit("Sur un autre disque", "On another disk") }
            else if is_locked(&f.path) { dit("Ouvert dans une appli", "Open in an app") }
            else {
                let to = free(folder, &f.path);
                // Noté avant de bouger : même après une panne, l'annulation retrouve le fichier.
                if fs::create_dir_all(folder).is_ok() && log.moving(&f.path, &to) && move_file(&f.path, &to) { r.moved += 1; continue }
                dit("Windows a refusé l’accès", "Windows denied access")
            };
        r.skipped.push(Skipped { path: f.path.clone(), bytes: f.size, reason: why.into() });
    }
    if r.moved > 0 { r.history = Some(history.commit(log, &dire!("Rangement de {}", "Tidied {}", fmt::count(r.moved, dit("fichier", "file"), dit("fichiers", "files"))), dit("Aucun fichier remplacé.", "No file overwritten."), 0, 0)) }
    r
}

/// Un nom libre dans ce dossier.
fn free(folder: &str, file: &str) -> String {
    let (n, s) = (name(file), stem(file));
    let mut to = join(folder, n);
    let mut i = 2;
    while fs::symlink_metadata(&to).is_ok() { to = join(folder, &format!("{s} ({i}){}", &n[s.len()..])); i += 1 }
    to
}

/// Remet chaque fichier à sa place d'origine, sans rien écraser. Rend le nombre remis et ceux qui manquent.
pub fn undo(moves: &[Move]) -> (usize, Vec<String>) {
    let (mut back, mut missing) = (0, vec![]);
    for m in moves.iter().rev() {
        let (here, there) = (is_file(&m.from), is_file(&m.to));
        if here && !there { continue }
        if here || !there { missing.push(m.from.clone()); continue }
        if let Some(up) = parent(&m.from) { let _ = fs::create_dir_all(up); }
        if !move_file(&m.to, &m.from) { missing.push(m.from.clone()); continue }
        back += 1;
        // Sans effet si le dossier n'est pas vide.
        if let Some(up) = parent(&m.to) { let _ = fs::remove_dir(up); }
    }
    (back, missing)
}
