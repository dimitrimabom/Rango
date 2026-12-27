//! Les doublons : les trouver, choisir l'exemplaire à garder, mettre les autres à la Corbeille.
use crate::engine::dit;
use crate::dire;
use super::{Outcome, Progress, Stop, analyze::among, bin::Recycler, disk::*, fmt, store::History};
use regex::{Regex, RegexBuilder};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, io::{Cursor, Read, Seek, SeekFrom}, os::windows::fs::OpenOptionsExt, sync::{LazyLock, atomic::{AtomicUsize, Ordering}}};
use windows::{Win32::System::Registry::*, core::w};

/// Un exemplaire. `protected` dit pourquoi il ne peut pas partir.
#[derive(Clone, Debug)]
pub struct Copy { pub path: String, pub written: u64, pub protected: Option<String> }

#[derive(Clone, Debug)]
pub struct CopyGroup {
    pub size: u64,
    pub copies: Vec<Copy>,
    pub keep: usize,
    /// L'utilisateur veut garder tous ces exemplaires.
    pub keep_all: bool,
}

impl CopyGroup {
    pub fn name(&self) -> &str { name(&self.copies[self.keep].path) }
    pub fn leaving(&self) -> impl Iterator<Item = &Copy> { self.copies.iter().enumerate().filter(|(i, c)| !self.keep_all && *i != self.keep && c.protected.is_none()).map(|(_, c)| c) }
    pub fn gain(&self) -> u64 { self.size * self.leaving().count() as u64 }
}

// ---- Montages vidéo ----

/// Les fichiers dont un montage vidéo a besoin là où ils sont.
#[derive(Default)]
pub struct Links {
    links: HashMap<String, String>,
    /// Projets impossibles à lire : leurs fichiers ne peuvent pas être protégés.
    pub unreadable: usize,
}

static PATH: LazyLock<Regex> = LazyLock::new(|| RegexBuilder::new(r#"[A-Za-z]:(?:\\\\|\\/|/|\\)[^"<>|*?\r\n\x00]{3,400}"#).size_limit(64 << 20).build().unwrap());
static ESCAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\\u[0-9a-fA-F]{4})+").unwrap());
static ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x?[0-9a-fA-F]+|amp|apos|quot|lt|gt);").unwrap());

fn is_project(path: &str) -> bool { among(" wfp logicut kdenlive prproj mlt osp veg ", &ext(path)) }

fn percent(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        match b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(c) => { out.push(c); i += 3 }
            None => { out.push(b[i]); i += 1 }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn html(s: &str) -> String {
    ENTITY.replace_all(s, |c: &regex::Captures| match &c[1] {
        "amp" => "&".to_string(), "apos" => "'".into(), "quot" => "\"".into(), "lt" => "<".into(), "gt" => ">".into(),
        n => n.strip_prefix("#x").map_or_else(|| n[1..].parse().ok(), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32).map_or_else(|| c[0].to_string(), |c| c.to_string()),
    }).into_owned()
}

impl Links {
    fn read(&mut self, project: &str) { if self.try_read(project).is_none() { self.unreadable += 1 } }

    fn try_read(&mut self, project: &str) -> Option<()> {
        const MOST: u64 = 80_000_000;
        let (title, bytes) = (stem(project).to_string(), fs::read(project).ok()?);
        if bytes.starts_with(b"PK") {
            let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).ok()?;
            for i in 0..zip.len() {
                let e = zip.by_index(i).ok()?;
                if e.size() == 0 || e.size() >= MOST { continue }
                let mut b = vec![];
                e.take(MOST).read_to_end(&mut b).ok()?;
                self.scan(&b, &title);
            }
        } else if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut b = vec![];
            flate2::read::MultiGzDecoder::new(&bytes[..]).take(MOST * 4).read_to_end(&mut b).ok()?;
            self.scan(&b, &title);
        } else { self.scan(&bytes, &title) }
        Some(())
    }

    fn scan(&mut self, data: &[u8], project: &str) {
        let wide = |b: &[u8]| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        for raw in [String::from_utf8_lossy(data).into_owned(), wide(data), wide(data.get(1..).unwrap_or_default())] {
            let text = ESCAPED.replace_all(&raw, |c: &regex::Captures| {
                String::from_utf16_lossy(&c[0].as_bytes().chunks(6).map(|h| u16::from_str_radix(std::str::from_utf8(&h[2..]).unwrap(), 16).unwrap()).collect::<Vec<_>>())
            });
            for m in PATH.find_iter(&text) {
                let p = m.as_str().replace(r"\\", r"\").replace(r"\/", r"\").replace('/', r"\");
                if p.contains('%') { self.add(&percent(&p), project) }
                if p.contains('&') { self.add(&html(&p), project) }
                self.add(&p, project);
            }
        }
    }

    fn add(&mut self, path: &str, project: &str) { self.links.entry(fold(path.trim_end())).or_insert_with(|| project.into()); }

    /// Le montage qui utilise ce fichier. Accepte un chemin suivi d'autre texte : mieux vaut protéger trop.
    pub fn used_by(&self, path: &str) -> Option<&str> {
        let key = fold(path);
        self.links.get(&key).or_else(|| self.links.iter().find(|(l, _)| l.starts_with(&key)).map(|(_, p)| p)).map(String::as_str)
    }
}

/// Les fichiers utilisés par les montages des dossiers personnels.
pub(crate) fn links(at: &Places, ex: &Exclusions, stop: &Stop) -> Links {
    let mut links = Links::default();
    for r in roots(at) { walk(&r, ex, stop, None, &mut |f| if is_project(&f.path) && !is_online_only(f.attributes) { links.read(&f.path) }) }
    links
}

pub(crate) fn wallpaper() -> String {
    let (mut b, mut n) = ([0u16; 1024], 2048);
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, w!(r"Control Panel\Desktop"), w!("WallPaper"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_err() { return String::new() }
    }
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)])
}

// ---- Recherche ----

pub struct Scan { pub groups: Vec<CopyGroup>, pub unreadable: usize }

impl Scan { pub fn gain(&self) -> u64 { self.groups.iter().map(CopyGroup::gain).sum() } }

const SAMPLE: u64 = 64 * 1024;
const SMALLEST: u64 = 100 * 1024;

/// Seulement des types de fichiers que l'on range soi-même. Une sauvegarde de jeu ou une base de données
/// identique à une autre a son propre rôle : elle n'est jamais proposée.
const PERSONAL: &str = " pdf doc docx odt rtf txt xls xlsx ods csv ppt pptx odp epub mobi \
    jpg jpeg png gif bmp webp heic heif tif tiff raw cr2 cr3 nef arw dng psd psb ai eps svg indd xcf fig sketch \
    mp4 mkv avi mov wmv flv webm m4v mpg mpeg 3gp ts m2ts mp3 flac wav m4a aac ogg opus wma aiff \
    zip rar 7z tar gz xz iso exe msi apk aab ttf otf ";

/// Un dossier personnel peut en contenir un autre : on ne lit chaque fichier qu'une fois.
fn roots(at: &Places) -> Vec<String> { at.personal.iter().filter(|p| !at.personal.iter().any(|o| !same(o, p) && is_under(p, o))).cloned().collect() }

/// Rien si la recherche a été interrompue.
pub fn find(at: &Places, ex: &Exclusions, protect: bool, progress: Progress, stop: &Stop) -> Option<Scan> {
    progress(dit("Lecture de vos dossiers", "Reading your folders"));
    let mut links = Links::default();
    let mut by_size: HashMap<u64, Vec<Entry>> = HashMap::new();
    for r in roots(at) {
        walk(&r, ex, stop, Some(&|p| !is_work_folder(p)), &mut |f| {
            if is_online_only(f.attributes) { return }
            if protect && is_project(&f.path) { links.read(&f.path) }
            if f.size < SMALLEST || f.attributes & (HIDDEN | SYSTEM | REPARSE) != 0 || !among(PERSONAL, &ext(&f.path)) { return }
            by_size.entry(f.size).or_default().push(f);
        });
    }
    progress(dit("Comparaison des fichiers", "Comparing files"));
    let groups = by_size.into_values().filter(|l| l.len() > 1).collect();
    let groups = split(split(groups, false, stop), true, stop);
    if stop.asked() { return None }

    let wall = wallpaper();
    let mut result = vec![];
    for g in groups {
        // Deux noms du même fichier (lien physique) : en retirer un ne libère rien.
        let mut seen = vec![];
        let files: Vec<&Entry> = g.iter().filter(|f| file_id(&f.path).is_none_or(|id| !seen.contains(&id) && { seen.push(id); true })).collect();
        if files.len() < 2 { continue }
        let copies: Vec<Copy> = files.iter().map(|f| Copy {
            path: f.path.clone(), written: f.written,
            protected: match links.used_by(&f.path) {
                Some(p) if protect => Some(dire!("Utilisé par le montage « {p} ». Il ne sera pas supprimé.", "Used by the video project “{p}”. It will not be deleted.")),
                _ if same(&f.path, &wall) => Some(dit("C’est votre fond d’écran. Il ne sera pas supprimé.", "This is your wallpaper. It will not be deleted.").into()),
                _ => None,
            },
        }).collect();
        let group = CopyGroup { size: g[0].size, keep: best(&copies), copies, keep_all: false };
        if group.gain() > 0 { result.push(group) }
    }
    result.sort_by_cached_key(|g| (std::cmp::Reverse(g.gain()), g.copies[g.keep].path.clone()));
    Some(Scan { groups: result, unreadable: links.unreadable })
}

/// Dossier de travail d'un programme : deux fichiers identiques y ont chacun leur rôle.
fn is_work_folder(folder: &str) -> bool {
    // Les dossiers qui commencent par un point (.thumbnails) sont tenus par une appli.
    let n = name(folder);
    if n.starts_with('.') || same(n, "node_modules") { return true }
    let Ok(items) = fs::read_dir(folder) else { return true };
    // Une DLL signale un programme installé là : ses fichiers ne sont pas des doublons à trier.
    items.flatten().any(|i| {
        let n = i.file_name().to_string_lossy().to_lowercase();
        n.ends_with(".dll") || matches!(&*n, ".git" | "package.json" | "pubspec.yaml" | "cargo.toml" | "pyproject.toml" | "build.gradle" | "build.gradle.kts" | "pom.xml" | "composer.json" | "go.mod")
    })
}

/// Sépare les fichiers qui n'ont pas la même empreinte.
fn split(groups: Vec<Vec<Entry>>, full: bool, stop: &Stop) -> Vec<Vec<Entry>> {
    let all: Vec<&str> = groups.iter().flatten().map(|f| f.path.as_str()).collect();
    let next = AtomicUsize::new(0);
    let hashes: HashMap<&str, [u8; 32]> = std::thread::scope(|s| {
        let work: Vec<_> = (0..4).map(|_| s.spawn(|| {
            let mut mine = vec![];
            while !stop.asked() && let Some(p) = all.get(next.fetch_add(1, Ordering::Relaxed)) { if let Some(h) = hash(p, full, stop) { mine.push((*p, h)) } }
            mine
        })).collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    let mut out = vec![];
    for g in &groups {
        let mut parts: Vec<([u8; 32], Vec<Entry>)> = vec![];
        for f in g {
            let Some(h) = hashes.get(f.path.as_str()) else { continue };
            match parts.iter_mut().find(|p| p.0 == *h) { Some(p) => p.1.push(f.clone()), None => parts.push((*h, vec![f.clone()])) }
        }
        out.extend(parts.into_iter().map(|p| p.1).filter(|p| p.len() > 1));
    }
    out
}

fn hash(path: &str, full: bool, stop: &Stop) -> Option<[u8; 32]> {
    let mut f = fs::File::open(path).ok()?;
    let mut sha = Sha256::new();
    if full {
        let mut b = vec![0; 1 << 20];
        loop { if stop.asked() { return None } match f.read(&mut b).ok()? { 0 => break, n => sha.update(&b[..n]) } }
    } else {
        let mut b = vec![];
        (&mut f).take(SAMPLE).read_to_end(&mut b).ok()?;
        let end = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(end.saturating_sub(SAMPLE))).ok()?;
        f.take(SAMPLE).read_to_end(&mut b).ok()?;
        sha.update(&b);
    }
    Some(sha.finalize().into())
}

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(\(\d+\)|_\d|- ?copie|- ?copy)( ?\(\d+\))?$").unwrap());

/// L'exemplaire le mieux rangé : protégé d'abord, puis hors de Téléchargements et du Bureau, puis sans « (2) ».
fn best(copies: &[Copy]) -> usize {
    let place = |p: &str| {
        let inside = |names: [&str; 2]| parent(p).is_some_and(|up| up.split('\\').any(|part| names.iter().any(|n| same(part, n))));
        if inside(["Downloads", "Téléchargements"]) { 2 } else if inside(["Desktop", "Bureau"]) { 1 } else { 0 }
    };
    (0..copies.len()).min_by_key(|&i| { let c = &copies[i]; (c.protected.is_none(), place(&c.path), NUMBERED.is_match(stem(&c.path)), c.written, c.path.chars().count()) }).unwrap_or(0)
}

// ---- Suppression ----

/// Met les copies à la Corbeille. Chaque copie est relue octet par octet face à l'exemplaire gardé.
pub fn remove(groups: &[CopyGroup], ex: &Exclusions, history: &mut History, progress: Progress, bin: &dyn Recycler) -> Outcome {
    let mut r = Outcome::default();
    let mut log = history.begin("doublons");
    for g in groups {
        progress(g.name());
        let kept = &g.copies[g.keep].path;
        for c in g.leaving() {
            if ex.contains(&c.path) || ex.contains(kept) { continue }
            let why = if identical(kept, &c.path) { bin.send(&c.path) } else { Some(dit("N’est plus identique à l’exemplaire gardé", "No longer identical to the copy kept").into()) };
            if let Some(why) = why { r.skip(&c.path, g.size, &why); continue }
            r.recycled += g.size;
            r.files += 1;
            log.add(&c.path, true);
        }
    }
    if r.files > 0 {
        r.history = Some(history.commit(log, &dire!("Doublons mis à la Corbeille, {}", "Duplicates moved to the Recycle Bin, {}", fmt::size(r.recycled)), &dire!("{}. Vous pouvez encore les restaurer.", "{}. You can still restore them.", fmt::count(r.files, dit("copie", "copy"), dit("copies", "copies"))), 0, r.recycled));
    }
    r
}

fn identical(a: &str, b: &str) -> bool {
    if same(a, b) || file_id(a).is_none_or(|i| file_id(b) == Some(i)) { return false }
    // Personne ne peut écrire dans ces fichiers pendant la comparaison.
    let open = |p| fs::OpenOptions::new().read(true).share_mode(1).open(p);
    let (Ok(mut x), Ok(mut y)) = (open(a), open(b)) else { return false };
    let (mut p, mut q) = (Vec::with_capacity(1 << 20), Vec::with_capacity(1 << 20));
    loop {
        p.clear();
        q.clear();
        if (&mut x).take(1 << 20).read_to_end(&mut p).is_err() || (&mut y).take(1 << 20).read_to_end(&mut q).is_err() || p != q { return false }
        if p.is_empty() { return true }
    }
}
