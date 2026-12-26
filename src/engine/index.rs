//! La mémoire du disque : le contenu de chaque dossier déjà lu. Le journal de Windows dit quels dossiers ont changé
//! depuis, et eux seuls sont relus. Un dossier absent de l'index est lu sur le disque, puis retenu.
//! L'index ne sert qu'à montrer : avant d'effacer ou de déplacer, chaque fichier est revérifié sur le disque.
use super::{Stop, disk::{self, Exclusions, fold, join, parent}};
use chrono::{DateTime, Local};
use std::{
    collections::{HashMap, HashSet}, fs, io::{self, BufReader, BufWriter, Read, Write}, os::windows::fs::MetadataExt,
    sync::{Arc, Mutex, RwLock, TryLockError, atomic::{AtomicUsize, Ordering}},
};

/// Updated : seuls les changements seront relus. Empty : rien en mémoire. TooOld : le journal ne remonte pas assez loin, l'index est intact mais ancien.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State { Updated, Empty, TooOld }

const VERSION: u32 = 0x5247_0001;
const END: u32 = 0x5247_4F21;

pub(crate) struct Item { pub name: Box<str>, pub size: u64, pub attributes: u32, pub written: u64, pub created: u64 }

#[derive(Default)]
pub(crate) struct Folder { path: Box<str>, pub files: Vec<Item>, pub subs: Vec<(Box<str>, u32)> }

#[derive(Clone, Copy, Default)]
struct Mark { journal: u64, position: i64, when: i64 }

pub struct DiskIndex { drive: String, folders: RwLock<HashMap<String, Arc<Folder>>>, mark: Mutex<Mark>, reads: AtomicUsize }

pub fn path_in(data: &str) -> String { join(data, "disque.bin") }

impl DiskIndex {
    fn empty(drive: &str, mark: Mark) -> Self { DiskIndex { drive: drive.into(), folders: Default::default(), mark: Mutex::new(mark), reads: Default::default() } }

    /// L'index enregistré, ou un index vide. Rien si ce disque n'a pas de journal : on lit alors tout, comme sans index.
    pub fn open(drive: &str, file: &str) -> Option<Self> {
        let now = journal::query(&journal::volume(drive)?)?;
        Some(Self::load(drive, file).unwrap_or_else(|| Self::empty(drive, Mark { journal: now.0, position: now.2, when: 0 })))
    }

    /// Un index vide, à remplir. La position du journal est prise avant toute lecture.
    pub fn new(drive: &str) -> Self { let i = Self::empty(drive, Mark::default()); i.restart(); i }

    pub fn len(&self) -> usize { self.folders.read().unwrap().len() }
    /// Nombre de dossiers lus sur le disque depuis la dernière mise à jour.
    pub fn reads(&self) -> usize { self.reads.load(Ordering::Relaxed) }
    /// Quand la dernière analyse complète a été faite.
    pub fn when(&self) -> Option<DateTime<Local>> { DateTime::from_timestamp_millis(self.mark.lock().unwrap().when).filter(|t| t.timestamp() > 0).map(Into::into) }
    fn stamp(&self) { self.mark.lock().unwrap().when = Local::now().timestamp_millis() }
    #[cfg(test)]
    pub fn make_old(&self) { self.mark.lock().unwrap().position = 1 }

    fn restart(&self) {
        self.folders.write().unwrap().clear();
        if let Some(now) = journal::volume(&self.drive).and_then(|v| journal::query(&v)) { let mut m = self.mark.lock().unwrap(); (m.journal, m.position) = (now.0, now.2) }
    }

    /// Oublie les dossiers qui ont changé. Rien si la lecture a été interrompue : l'index n'a alors pas bougé.
    pub fn refresh(&self, stop: &Stop) -> Option<State> {
        self.reads.store(0, Ordering::Relaxed);
        if self.len() == 0 { self.restart(); return Some(State::Empty) }
        let mark = *self.mark.lock().unwrap();
        let Some(volume) = journal::volume(&self.drive) else { return Some(State::TooOld) };
        // La position est notée avant de lire : un changement pendant la lecture sera revu la fois suivante.
        let Some((id, first, next)) = journal::query(&volume) else { return Some(State::TooOld) };
        if id != mark.journal || mark.position < first || mark.position > next { return Some(State::TooOld) }
        let changes = journal::changes(&volume, id, mark.position, next, stop);
        if stop.asked() { return None }
        let Some((touched, replaced)) = changes else { return Some(State::TooOld) };
        let touched = journal::paths(&self.drive, &touched, stop);
        // Un dossier créé, renommé ou remplacé : rien de ce qu'on savait sous ce chemin n'est sûr.
        let replaced: HashSet<String> = journal::paths(&self.drive, &replaced, stop).iter().map(|p| fold(p)).collect();
        if stop.asked() { return None }
        let mut folders = self.folders.write().unwrap();
        for p in touched { folders.remove(&fold(&p)); }
        if !replaced.is_empty() { folders.retain(|k, _| !std::iter::successors(Some(k.as_str()), |p| parent(p)).any(|p| replaced.contains(p))) }
        self.mark.lock().unwrap().position = next;
        Some(State::Updated)
    }

    pub fn covers(&self, path: &str) -> bool { disk::is_under(path, &self.drive) }

    pub(crate) fn get(&self, path: &str) -> Arc<Folder> {
        let key = fold(path);
        if let Some(f) = self.folders.read().unwrap().get(&key) { return f.clone() }
        self.reads.fetch_add(1, Ordering::Relaxed);
        let mut f = Folder { path: path.into(), ..Default::default() };
        let mut whole = true;
        match fs::read_dir(path) {
            Ok(items) => for i in items {
                let Ok(i) = i else { whole = false; break };
                let Ok(m) = i.metadata() else { whole = false; continue };
                let name = i.file_name().to_string_lossy().into();
                if m.file_attributes() & 0x10 != 0 { f.subs.push((name, m.file_attributes())) }
                else { f.files.push(Item { name, size: m.file_size(), attributes: m.file_attributes(), written: m.last_write_time(), created: m.creation_time() }) }
            },
            // Interdit par Windows : retenu comme vide, pour ne pas réessayer à chaque fois.
            Err(e) => whole = e.kind() == io::ErrorKind::PermissionDenied,
        }
        let f = Arc::new(f);
        if whole { self.folders.write().unwrap().insert(key, f.clone()); }
        f
    }

    /// Enregistre ce qui est encore atteignable, sans les dossiers exclus.
    pub fn save(&self, file: &str, ex: &Exclusions) {
        let folders = self.folders.read().unwrap();
        // Les dossiers de départ sont ceux dont le parent n'est pas dans l'index.
        let mut todo: Vec<String> = folders.keys().filter(|k| parent(k).is_none_or(|up| !folders.contains_key(up))).cloned().collect();
        let mut keep = vec![];
        while let Some(k) = todo.pop() {
            let Some(f) = folders.get(&k) else { continue };
            if ex.contains(&f.path) { continue }
            keep.push(f);
            todo.extend(f.subs.iter().map(|s| join(&k, &fold(&s.0))));
        }
        let temp = format!("{file}.tmp");
        let write = || -> io::Result<()> {
            if let Some(up) = parent(file) { fs::create_dir_all(up)? }
            let mut w = BufWriter::with_capacity(1 << 16, flate2::write::GzEncoder::new(fs::File::create(&temp)?, flate2::Compression::fast()));
            let m = *self.mark.lock().unwrap();
            w.write_all(&VERSION.to_le_bytes())?;
            text(&mut w, &self.drive)?;
            for n in [m.journal, m.position as u64, m.when as u64, keep.len() as u64] { w.write_all(&n.to_le_bytes())? }
            for f in keep {
                text(&mut w, &f.path)?;
                number(&mut w, f.subs.len() as u64)?;
                for s in &f.subs { text(&mut w, &s.0)?; w.write_all(&s.1.to_le_bytes())? }
                number(&mut w, f.files.len() as u64)?;
                for i in &f.files { text(&mut w, &i.name)?; number(&mut w, i.size)?; w.write_all(&i.attributes.to_le_bytes())?; w.write_all(&i.written.to_le_bytes())?; w.write_all(&i.created.to_le_bytes())? }
            }
            w.write_all(&END.to_le_bytes())?;
            w.into_inner().map_err(|e| e.into_error())?.finish()?;
            fs::rename(&temp, file)
        };
        // Sans index enregistré, la prochaine analyse relira tout.
        if write().is_err() { let _ = fs::remove_file(&temp); }
    }

    /// Un fichier abîmé ou d'une autre version ne donne rien : on repart de zéro.
    fn load(drive: &str, file: &str) -> Option<Self> {
        let mut r = BufReader::with_capacity(1 << 16, flate2::read::GzDecoder::new(fs::File::open(file).ok()?));
        let r = &mut r;
        if u32::from_le_bytes(raw(r)?) != VERSION || get_text(r)? != drive { return None }
        let mark = Mark { journal: u64::from_le_bytes(raw(r)?), position: i64::from_le_bytes(raw(r)?), when: i64::from_le_bytes(raw(r)?) };
        let mut folders = HashMap::new();
        for _ in 0..u64::from_le_bytes(raw(r)?) {
            let path = get_text(r)?;
            let mut f = Folder { path: path.as_str().into(), ..Default::default() };
            for _ in 0..get_number(r)? { f.subs.push((get_text(r)?.into(), u32::from_le_bytes(raw(r)?))) }
            for _ in 0..get_number(r)? {
                f.files.push(Item { name: get_text(r)?.into(), size: get_number(r)?, attributes: u32::from_le_bytes(raw(r)?), written: u64::from_le_bytes(raw(r)?), created: u64::from_le_bytes(raw(r)?) })
            }
            folders.insert(fold(&path), Arc::new(f));
        }
        if u32::from_le_bytes(raw(r)?) != END { return None }
        Some(DiskIndex { folders: RwLock::new(folders), ..Self::empty(drive, mark) })
    }
}

fn number(w: &mut impl Write, mut n: u64) -> io::Result<()> {
    while n >= 0x80 { w.write_all(&[n as u8 | 0x80])?; n >>= 7 }
    w.write_all(&[n as u8])
}
fn text(w: &mut impl Write, s: &str) -> io::Result<()> { number(w, s.len() as u64)?; w.write_all(s.as_bytes()) }
fn raw<const N: usize>(r: &mut impl Read) -> Option<[u8; N]> { let mut b = [0; N]; r.read_exact(&mut b).ok()?; Some(b) }
fn get_number(r: &mut impl Read) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) { let [b] = raw(r)?; n |= ((b & 0x7f) as u64) << shift; if b < 0x80 { return Some(n) } }
    None
}
fn get_text(r: &mut impl Read) -> Option<String> {
    let n = get_number(r)? as usize;
    if n > 1 << 20 { return None }
    let mut b = vec![0; n];
    r.read_exact(&mut b).ok()?;
    String::from_utf8(b).ok()
}

// ---- Gardien ----

/// Garde l'index du disque pendant que l'appli est ouverte, et décide quand il suffit.
pub struct Keeper { file: String, held: Mutex<Held> }

#[derive(Default)]
struct Held { index: Option<Arc<DiskIndex>>, next: Option<Arc<DiskIndex>> }

pub struct Read_<T> { pub result: T, pub fresh: bool, pub when: DateTime<Local> }

impl Held {
    /// Un index neuf. Une relecture interrompue reprend où elle en était.
    fn next(&mut self, drive: &str, stop: &Stop) -> Option<Arc<DiskIndex>> {
        if let Some(n) = &self.next && n.refresh(stop)? != State::TooOld { return Some(n.clone()) }
        let n = Arc::new(DiskIndex::new(drive));
        self.next = Some(n.clone());
        Some(n)
    }
}

impl Keeper {
    pub fn new(data: &str) -> Self { Keeper { file: path_in(data), held: Default::default() } }

    pub fn size(&self) -> u64 { disk::now(&self.file).map_or(0, |f| f.size) }

    /// Lit avec l'index à jour. Si le journal ne remonte pas assez loin : `old` accepte l'ancien index, sinon le disque est relu en entier.
    /// `fresh` dit si le résultat est à jour. `work` reçoit aussi si tout le disque doit être lu. Rien si interrompu.
    pub fn analyze<T>(&self, drive: &str, ex: &Exclusions, old: bool, work: impl Fn(&Exclusions, bool) -> Option<T>, stop: &Stop) -> Option<Read_<T>> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.index.is_none() { held.index = DiskIndex::open(drive, &self.file).map(Arc::new) }
        let Some(mut index) = held.index.clone() else { return Some(Read_ { result: work(ex, true)?, fresh: true, when: Local::now() }) };
        let state = index.refresh(stop)?;
        if state == State::TooOld {
            if old { return Some(Read_ { result: work(&ex.with(index.clone()), false)?, fresh: false, when: index.when().unwrap_or_else(Local::now) }) }
            index = held.next(drive, stop)?;
        }
        let result = work(&ex.with(index.clone()), state != State::Updated || index.when().is_none())?;
        index.stamp();
        *held = Held { index: Some(index), next: None };
        Some(Read_ { result, fresh: true, when: Local::now() })
    }

    /// Relit tout le disque dans un index neuf.
    pub fn rebuild<T>(&self, drive: &str, ex: &Exclusions, work: impl Fn(&Exclusions) -> Option<T>, stop: &Stop) -> Option<T> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let next = held.next(drive, stop)?;
        let result = work(&ex.with(next.clone()))?;
        next.stamp();
        *held = Held { index: Some(next), next: None };
        Some(result)
    }

    fn free(&self) -> Option<std::sync::MutexGuard<'_, Held>> {
        match self.held.try_lock() { Ok(h) => Some(h), Err(TryLockError::Poisoned(e)) => Some(e.into_inner()), Err(TryLockError::WouldBlock) => None }
    }

    /// Lit avec l'index s'il est libre et à jour, sinon directement sur le disque.
    pub fn read<T>(&self, ex: &Exclusions, work: impl Fn(&Exclusions) -> Option<T>, stop: &Stop) -> Option<T> {
        let held = self.free();
        match held.as_ref().and_then(|h| h.index.clone()) {
            Some(i) if i.refresh(stop)? != State::TooOld => work(&ex.with(i)),
            _ => work(ex),
        }
    }

    /// Note les changements avant que Windows ne les oublie. Très rapide.
    pub fn follow(&self) { if let Some(i) = self.free().and_then(|h| h.index.clone()) { i.refresh(&Stop::default()); } }

    pub fn save(&self, ex: &Exclusions) { if let Some(i) = &self.held.lock().unwrap_or_else(|e| e.into_inner()).index { i.save(&self.file, ex) } }

    pub fn clear(&self) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Held::default();
        let _ = fs::remove_file(&self.file);
    }
}

/// Le journal des changements de Windows (NTFS), lu sans droits d'administrateur.
mod journal {
    use super::*;
    use windows::{Win32::{Foundation::*, Storage::FileSystem::*, System::IO::DeviceIoControl}, core::{HSTRING, Owned}};

    const QUERY: u32 = 0x900F4;
    const READ: u32 = 0x903AB;
    // Création, suppression, renommage, droits, jonction : ce qui remplace un dossier par un autre.
    const REPLACING: u32 = 0x100 | 0x200 | 0x800 | 0x1000 | 0x2000 | 0x100000;
    const SHARE: FILE_SHARE_MODE = FILE_SHARE_MODE(7);

    type Handle = Owned<HANDLE>;

    fn open(name: &str, access: u32, flags: u32) -> Option<Handle> {
        unsafe { CreateFileW(&HSTRING::from(name), access, SHARE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(flags), None).ok().map(|h| Owned::new(h)) }
    }

    pub fn volume(drive: &str) -> Option<Handle> { open(&format!(r"\\.\{}", drive.trim_end_matches('\\')), 0x100020, 0) }

    fn int(b: &[u8], at: usize) -> i64 { i64::from_le_bytes(b[at..at + 8].try_into().unwrap()) }
    fn small(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }

    /// Identifiant, première position connue, prochaine position.
    pub fn query(v: &Handle) -> Option<(u64, i64, i64)> {
        let (mut o, mut n) = ([0u8; 80], 0);
        unsafe { DeviceIoControl(**v, QUERY, None, 0, Some(o.as_mut_ptr() as _), 80, Some(&mut n), None).ok()? };
        Some((int(&o, 0) as u64, int(&o, 8), int(&o, 16)))
    }

    /// Les dossiers dont le contenu a bougé, et ceux qui ont eux-mêmes été remplacés.
    pub fn changes(v: &Handle, id: u64, mut from: i64, to: i64, stop: &Stop) -> Option<(HashSet<i64>, HashSet<i64>)> {
        let (mut touched, mut replaced) = (HashSet::new(), HashSet::new());
        let (mut ask, mut got) = ([0u8; 40], vec![0u8; 1 << 20]);
        ask[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        ask[32..].copy_from_slice(&id.to_le_bytes());
        while from < to {
            if stop.asked() { return None }
            ask[..8].copy_from_slice(&from.to_le_bytes());
            let mut size = 0;
            unsafe { DeviceIoControl(**v, READ, Some(ask.as_ptr() as _), 40, Some(got.as_mut_ptr() as _), got.len() as u32, Some(&mut size), None).ok()? };
            let (size, mut p) = (size as usize, 8);
            while p + 60 <= size {
                let length = small(&got, p) as usize;
                if length < 60 || small(&got, p + 4) & 0xffff != 2 { return None }
                touched.insert(int(&got, p + 16));
                if small(&got, p + 40) & REPLACING != 0 && small(&got, p + 52) & 0x10 != 0 { replaced.insert(int(&got, p + 8)); }
                p += length;
            }
            let next = int(&got, 0);
            if next <= from { break }
            from = next;
        }
        Some((touched, replaced))
    }

    /// Le chemin actuel de chaque dossier. Un dossier disparu n'en a plus : son parent, lui, est marqué comme changé.
    pub fn paths(drive: &str, ids: &HashSet<i64>, stop: &Stop) -> Vec<String> {
        let ids: Vec<i64> = ids.iter().copied().collect();
        if ids.is_empty() { return vec![] }
        std::thread::scope(|s| {
            let work: Vec<_> = ids.chunks(ids.len().div_ceil(4)).map(|part| s.spawn(move || {
                let Some(top) = open(drive, 0x80, 0x0200_0000) else { return vec![] };
                let mut b = vec![0u16; 32768];
                part.iter().take_while(|_| !stop.asked()).filter_map(|&id| unsafe {
                    let d = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id } };
                    let h = Owned::new(OpenFileById(*top, &d, 0x80, SHARE, None, FILE_FLAGS_AND_ATTRIBUTES(0x0220_0000)).ok()?);
                    let n = GetFinalPathNameByHandleW(*h, &mut b, GETFINALPATHNAMEBYHANDLE_FLAGS(0)) as usize;
                    if n == 0 || n >= b.len() { return None }
                    let p = String::from_utf16_lossy(&b[..n]);
                    Some(p.strip_prefix(r"\\?\").unwrap_or(&p).to_string())
                }).collect()
            })).collect();
            work.into_iter().flat_map(|w| w.join().unwrap()).collect()
        })
    }
}
