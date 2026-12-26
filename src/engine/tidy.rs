//! Remet à leur place les fichiers isolés, posés directement dans Téléchargements, sur le Bureau ou à la racine du profil.
//! Un fichier déjà dans un sous-dossier a été rangé par quelqu'un : il ne bouge jamais.
use super::{Progress, Skipped, Stop, analyze::among, clean::filetime_now, disk::*, dup, fmt, store::{History, Move, Settings}};
use regex::Regex;
use std::{collections::{HashMap, HashSet}, fs, sync::LazyLock};

/// Une sorte de fichier et le dossier où elle va d'habitude.
pub struct Kind { pub id: &'static str, one: &'static str, many: &'static str, pub rule: &'static str, types: &'static str, home: fn(&Places) -> &String, folder: &'static str }

impl Kind {
    pub fn destination(&self, at: &Places) -> Option<String> { let h = (self.home)(at); (!h.is_empty()).then(|| join(h, self.folder)) }
}

pub static KINDS: [Kind; 7] = [
    Kind { id: "captures", one: "capture d’écran", many: "captures d’écran", rule: "Les captures d’écran", types: " png jpg jpeg ", home: |p| &p.pictures, folder: "Captures" },
    Kind { id: "musiques", one: "musique", many: "musiques", rule: "Les musiques isolées", types: " mp3 flac wav m4a aac ogg opus wma ", home: |p| &p.music, folder: "Morceaux" },
    Kind { id: "images", one: "image", many: "images", rule: "Les images", types: " jpg jpeg png gif bmp webp heic tif tiff svg ", home: |p| &p.pictures, folder: "Téléchargées" },
    Kind { id: "videos", one: "vidéo", many: "vidéos", rule: "Les vidéos", types: " mp4 mkv avi mov wmv webm m4v ", home: |p| &p.videos, folder: "Téléchargées" },
    Kind { id: "installateurs", one: "installateur", many: "installateurs", rule: "Les installateurs", types: " exe msi msix msixbundle apk ", home: |p| &p.downloads, folder: "Installateurs" },
    Kind { id: "archives", one: "archive", many: "archives", rule: "Les archives", types: " zip rar 7z iso ", home: |p| &p.downloads, folder: "Archives" },
    Kind { id: "documents", one: "document", many: "documents", rule: "Les documents PDF et Office", types: " pdf doc docx odt rtf xls xlsx ods ppt pptx odp epub ", home: |p| &p.documents, folder: "À trier" },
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
    progress("Lecture de vos dossiers");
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
    plan.groups = groups.into_iter().map(|((k, to), files)| TidyGroup { label: fmt::count(files.len(), KINDS[k].one, KINDS[k].many), to, files, on: true }).collect();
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
        let why = if now.size != f.size || now.written != f.written { "Modifié depuis l’aperçu" }
            else if !same_drive(&f.path, folder) { "Sur un autre disque" }
            else if is_locked(&f.path) { "Ouvert dans une appli" }
            else {
                let to = free(folder, &f.path);
                // Noté avant de bouger : même après une panne, l'annulation retrouve le fichier.
                if fs::create_dir_all(folder).is_ok() && log.moving(&f.path, &to) && move_file(&f.path, &to) { r.moved += 1; continue }
                "Windows a refusé l’accès"
            };
        r.skipped.push(Skipped { path: f.path.clone(), bytes: f.size, reason: why.into() });
    }
    if r.moved > 0 { r.history = Some(history.commit(log, &format!("Rangement de {}", fmt::count(r.moved, "fichier", "fichiers")), "Aucun fichier remplacé.", 0, 0)) }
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
