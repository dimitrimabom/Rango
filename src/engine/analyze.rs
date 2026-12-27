//! Lit le disque et range chaque fichier dans un seul groupe.
use crate::engine::dit;
use super::{Progress, Stop, clean::{self, Group}, disk::*};
use chrono::{DateTime, Local};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict { Clean, Decide, Keep, Unread }

#[derive(Clone, Debug)]
pub struct Block { pub name: &'static str, pub bytes: u64, pub verdict: Verdict }

pub type Row = (&'static str, u64);

#[derive(Clone, Debug)]
pub struct Analysis {
    pub total: u64, pub free: u64,
    pub clean: Vec<Group>, pub decide: Vec<Row>, pub keep: Vec<Row>, pub boxes: Vec<Block>, pub big: Vec<Entry>,
    pub when: DateTime<Local>,
    /// Faux : chiffres de la dernière fois, le disque est en train d'être relu.
    pub fresh: bool,
}

fn sum(rows: &[Row]) -> u64 { rows.iter().map(|r| r.1).sum() }

impl Analysis {
    pub fn clean_bytes(&self) -> u64 { self.clean.iter().map(Group::bytes).sum() }
    pub fn decide_bytes(&self) -> u64 { sum(&self.decide) }
    pub fn keep_bytes(&self) -> u64 { sum(&self.keep) }
    pub fn unread_bytes(&self) -> u64 { self.boxes.iter().filter(|b| b.verdict == Verdict::Unread).map(|b| b.bytes).sum() }
}

const BIG: u64 = 100 << 20;
const HUGE: u64 = 1 << 30;
const VIDEO: &str = " mp4 mkv avi mov wmv flv webm m4v mpg mpeg ts m2ts 3gp vob ";
const MEDIA: &str = " jpg jpeg png gif bmp webp heic heif tif tiff raw cr2 nef arw dng psd mp3 flac wav m4a aac ogg opus wma aiff ";
const ARCHIVE: &str = " zip rar 7z tar gz xz bz2 ";

/// Vrai si l'extension est dans cette liste, écrite avec une espace autour de chaque mot.
pub(crate) fn among(list: &str, ext: &str) -> bool { !ext.is_empty() && !ext.contains(' ') && list.contains(&format!(" {ext} ")) }

#[derive(Default)]
struct Mine { apps: u64, huge: u64, video: u64, media: u64, archives: u64, iso: u64, downloads: u64, other: u64, big: Vec<Entry> }

/// Rien si la lecture a été interrompue.
pub fn run(at: &Places, ex: &Exclusions, (total, free): (u64, u64), progress: Progress, stop: &Stop) -> Option<Analysis> {
    progress(dit("Recherche de ce qui peut partir", "Looking for what can go"));
    let clean = clean::collect(at, ex, stop);
    let counted: HashSet<String> = clean.iter().flat_map(|g| &g.units).flat_map(|u| &u.files).map(|f| fold(&f.path)).collect();
    let count = |f: &Entry| !is_online_only(f.attributes) && !counted.contains(&fold(&f.path));
    let total_of = |root: &str, enter: Enter| { let mut n = 0; walk(root, ex, stop, enter, &mut |f| if count(&f) { n += f.size }); n };

    let app_data = parent(&at.local).unwrap_or(&at.local);
    let sxs = join(&at.windows, "WinSxS");
    progress(dit("Lecture de vos dossiers", "Reading your folders"));

    let personal = || {
        let mut m = Mine::default();
        walk(&at.profile, ex, stop, Some(&|p| !is_under(p, app_data)), &mut |f| {
            if !count(&f) { return }
            // Les dossiers qui commencent par un point (.gradle, .android…) appartiennent à des outils.
            if after(&f.path, &at.profile).is_some_and(|r| r.starts_with("\\.")) { m.apps += f.size; return }
            let (ext, download) = (ext(&f.path), is_under(&f.path, &at.downloads));
            *(if among(VIDEO, &ext) { if f.size >= HUGE { &mut m.huge } else { &mut m.video } }
                else if download && among(ARCHIVE, &ext) { &mut m.archives }
                else if download && ext == "iso" { &mut m.iso }
                else if download { &mut m.downloads }
                else if among(MEDIA, &ext) { &mut m.media }
                else { &mut m.other }) += f.size;
            if f.size >= BIG { m.big.push(f) }
        });
        m
    };
    // Le reste du disque : fichiers système à la racine, puis dossiers hors de Windows, des programmes et du profil.
    let rest = || {
        let done: Vec<&String> = [&at.windows, &at.profile].into_iter().chain(&at.programs).collect();
        let (mut system, mut other) = (0, 0);
        walk(&at.drive, ex, stop, Some(&|p| !done.iter().any(|d| is_under(p, d))), &mut |f| {
            if count(&f) { *(if f.attributes & SYSTEM != 0 || parent(&f.path) == Some(&at.drive) { &mut system } else { &mut other }) += f.size }
        });
        (system, other)
    };
    let (windows, programs, data, mut m) = std::thread::scope(|s| {
        // WinSxS est surtout fait de doubles liens vers System32 : le compter gonflerait Windows.
        let w = s.spawn(|| total_of(&at.windows, Some(&|p| !is_under(p, &sxs))));
        let p = s.spawn(|| at.programs.iter().map(|p| total_of(p, None)).sum::<u64>());
        let a = s.spawn(|| total_of(app_data, None));
        let m = personal();
        (w.join().unwrap(), p.join().unwrap(), a.join().unwrap(), m)
    });
    let (system, other) = rest();
    if stop.asked() { return None }

    let rows = |all: &[Row]| all.iter().copied().filter(|r| r.1 > 0).collect::<Vec<_>>();
    let decide = rows(&[(dit("Vidéos de plus de 1 Go", "Videos over 1 GB"), m.huge), (dit("Autres vidéos", "Other videos"), m.video), (dit("Archives zip et rar", "Zip and rar archives"), m.archives), (dit("Images disque ISO", "ISO disk images"), m.iso), (dit("Autres téléchargements", "Other downloads"), m.downloads)]);
    let keep = rows(&[(dit("Applications", "Apps"), programs + data + m.apps), ("Windows", windows + system), (dit("Photos et musique", "Photos and music"), m.media), (dit("Documents et autres", "Documents and other"), m.other + other)]);
    let clean_bytes = clean.iter().map(Group::bytes).sum();
    let unread = total.saturating_sub(free + clean_bytes + sum(&decide) + sum(&keep));

    let mut boxes = vec![(dit("À nettoyer", "To clean"), clean_bytes, Verdict::Clean), (dit("Vidéos", "Videos"), m.huge + m.video, Verdict::Decide), (dit("Téléchargements", "Downloads"), m.archives + m.iso + m.downloads, Verdict::Decide)];
    boxes.extend(keep.iter().map(|r| (r.0, r.1, Verdict::Keep)));
    boxes.push((dit("Non analysé", "Not read"), unread, Verdict::Unread));
    m.big.sort_by_key(|f| std::cmp::Reverse(f.size));
    m.big.truncate(300);
    Some(Analysis {
        total, free, clean, decide, keep, big: m.big, when: Local::now(), fresh: true,
        boxes: boxes.into_iter().filter(|b| b.1 > 0).map(|(name, bytes, verdict)| Block { name, bytes, verdict }).collect(),
    })
}
