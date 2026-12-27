//! La liste fermée de ce que Rango a le droit de nettoyer. Rien d'autre n'est jamais supprimé par l'écran Nettoyer.
//! Volontairement absents : le magasin pnpm (des installations globales y sont liées), Package Cache
//! (nécessaire pour désinstaller) et les dossiers de compilation des projets.
use crate::engine::dit;
use crate::dire;
use super::{Outcome, Progress, Stop, bin::Recycler, disk::*, fmt, store::{History, Pending}};
use std::fs;
use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};

/// Une catégorie de l'écran Nettoyer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule { Caches, Dev, Renders, Temp, Installers }

impl Rule {
    pub fn name(self) -> &'static str {
        match self { Rule::Caches => dit("Caches des applications", "App caches"), Rule::Dev => dit("Outils de développement", "Developer tools"), Rule::Renders => dit("Rendus de montage vidéo", "Video editing renders"), Rule::Temp => dit("Fichiers temporaires", "Temporary files"), Rule::Installers => dit("Restes d’installation", "Installer leftovers") }
    }
    pub fn after(self) -> &'static str {
        match self {
            Rule::Caches => dit("Certaines applis seront plus lentes à leur prochaine ouverture.", "Some apps will be slower the next time they open."),
            Rule::Dev => dit("Les paquets seront retéléchargés au besoin.", "Packages will be downloaded again when needed."),
            Rule::Renders => dit("Les aperçus seront recalculés. Vos montages ne changent pas.", "Previews will be rendered again. Your projects do not change."),
            Rule::Temp => dit("Rien à faire. Les fichiers récents ou en cours d’utilisation sont ignorés.", "Nothing to do. Recent files and files in use are skipped."),
            Rule::Installers => dit("Rien à faire. Les logiciels restent installés.", "Nothing to do. Your software stays installed."),
        }
    }
    /// Effacé pour de bon, sans passer par la Corbeille.
    pub fn permanent(self) -> bool { self != Rule::Installers }
    pub fn checked(self) -> bool { self != Rule::Renders }
}

/// Un ensemble de fichiers qui part d'un bloc : un cache, ou un élément du dossier temporaire.
#[derive(Clone, Debug, Default)]
pub struct Unit {
    pub root: String,
    pub files: Vec<Entry>,
    pub app: Option<String>,
    pub processes: Vec<&'static str>,
    pub keep_root: bool,
    pub check_all_locks: bool,
    /// Tenu ouvert tant que l'appli tourne.
    pub lock_file: Option<String>,
}

impl Unit { pub fn bytes(&self) -> u64 { self.files.iter().map(|f| f.size).sum() } }

#[derive(Clone, Debug)]
pub struct Group { pub rule: Rule, pub units: Vec<Unit> }

impl Group { pub fn bytes(&self) -> u64 { self.units.iter().map(Unit::bytes).sum() } }

struct Look<'a> { at: &'a Places, ex: &'a Exclusions, stop: &'a Stop }

pub fn collect(at: &Places, ex: &Exclusions, stop: &Stop) -> Vec<Group> {
    let l = Look { at, ex, stop };
    [(Rule::Caches, l.app_caches()), (Rule::Dev, l.dev_caches()), (Rule::Renders, l.video_renders()), (Rule::Temp, l.temp_entries()), (Rule::Installers, l.leftovers())]
        .into_iter().map(|(rule, units)| Group { rule, units: units.into_iter().filter(|u| !u.files.is_empty()).collect() }).collect()
}

/// Dernier garde-fou : jamais un dossier personnel, ni un dossier qui en contient un.
pub fn safe(folder: &str, at: &Places) -> bool {
    let precious = [&at.profile, &at.local, &at.roaming, &at.windows, &at.drive];
    !precious.into_iter().chain(&at.personal).chain(&at.programs).any(|p| is_under(p, folder)) && !at.personal.iter().any(|p| is_under(folder, p))
}

impl Look<'_> {
    fn unit(&self, folder: String, app: Option<&str>, processes: &[&'static str]) -> Option<Unit> {
        if !fs::metadata(&folder).is_ok_and(|m| m.is_dir()) || !safe(&folder, self.at) { return None }
        Some(Unit { files: files(&folder, self.ex, self.stop, None), root: folder, app: app.map(Into::into), processes: processes.into(), keep_root: true, ..Default::default() })
    }

    fn app_caches(&self) -> Vec<Unit> {
        let mut all = vec![];
        for (app, folder, process) in [("Chrome", r"Google\Chrome\User Data", "chrome"), ("Edge", r"Microsoft\Edge\User Data", "msedge"), ("Brave", r"BraveSoftware\Brave-Browser\User Data", "brave"), ("Vivaldi", r"Vivaldi\User Data", "vivaldi")] {
            let data = join(&self.at.local, folder);
            let running: &[&str] = if self.at.real { &[process] } else { &[] };
            for place in [data.clone()].into_iter().chain(folders(&data, self.ex)) { self.chromium(&place, app, &data, running, &mut all) }
        }
        // Applis faites avec Electron (Discord, Slack, VS Code…) : même moteur, mêmes caches.
        for app in folders(&self.at.roaming, self.ex) { self.chromium(&app, name(&app), &app, &[], &mut all) }
        for p in folders(&join(&self.at.local, r"Mozilla\Firefox\Profiles"), self.ex) { all.extend(self.unit(join(&p, "cache2"), Some("Firefox"), &["firefox"])) }
        for p in ["D3DSCache", r"Microsoft\Windows\INetCache\IE"] { all.extend(self.unit(join(&self.at.local, p), None, &[])) }
        all
    }

    fn chromium(&self, place: &str, app: &str, data: &str, processes: &[&'static str], all: &mut Vec<Unit>) {
        // Un dossier nommé « Cache » n'est touché que s'il appartient vraiment à une appli Chromium.
        if !is_file(&join(place, "Preferences")) && !is_file(&join(place, "Local State")) { return }
        for c in ["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "GrShaderCache", "ShaderCache"] {
            if let Some(u) = self.unit(join(place, c), Some(app), processes) { all.push(Unit { lock_file: Some(join(data, "lockfile")), ..u }) }
        }
    }

    fn dev_caches(&self) -> Vec<Unit> {
        let (l, r) = (&self.at.local, &self.at.roaming);
        let mut all: Vec<Unit> = [join(l, r"npm-cache\_cacache"), join(r, r"npm-cache\_cacache"), join(l, r"pip\cache"), join(l, r"Yarn\Cache"), join(l, r"NuGet\v3-cache"), join(l, "go-build")]
            .into_iter().filter_map(|p| self.unit(p, None, &[])).collect();
        all.extend(self.unit(join(&self.at.profile, r".gradle\caches"), Some("Gradle"), &[]));
        all
    }

    fn video_renders(&self) -> Vec<Unit> {
        let (l, r) = (&self.at.local, &self.at.roaming);
        let filmora = ["Wondershare Filmora", "Filmora"];
        [join(r, r"Wondershare\Wondershare Filmora\Render"), join(l, r"Wondershare\Wondershare Filmora\cache")].into_iter().filter_map(|p| self.unit(p, Some("Filmora"), &filmora))
            .chain([r"Adobe\Common\Media Cache Files", r"Adobe\Common\Peak Files"].into_iter().filter_map(|p| self.unit(join(r, p), Some("Premiere Pro"), &["Adobe Premiere Pro", "AfterFX"]))).collect()
    }

    fn temp_entries(&self) -> Vec<Unit> {
        const WEEK: u64 = 7 * 24 * 3600 * 10_000_000;
        let limit = filetime_now() - WEEK;
        let old = |f: &Entry| f.written < limit && f.created < limit;
        let mut all = vec![];
        for temp in [self.at.temp.clone(), join(&self.at.windows, "Temp")] {
            // Un TEMP détourné vers un dossier de travail ne doit jamais être vidé.
            if !same(name(&temp), "Temp") || !safe(&temp, self.at) { continue }
            for folder in folders(&temp, self.ex) {
                let files = files(&folder, self.ex, self.stop, None);
                // Un seul fichier récent, et tout l'élément reste : un programme s'en sert peut-être.
                if !files.is_empty() && files.iter().all(old) { all.push(Unit { root: folder, files, check_all_locks: true, ..Default::default() }) }
            }
            for f in files(&temp, self.ex, self.stop, Some(&|p| same(p, &temp))) {
                if old(&f) { all.push(Unit { root: f.path.clone(), files: vec![f], keep_root: true, check_all_locks: true, ..Default::default() }) }
            }
        }
        all.extend(self.unit(join(&self.at.local, "CrashDumps"), None, &[]));
        all
    }

    fn leftovers(&self) -> Vec<Unit> {
        let mut all = vec![];
        for updater in folders(&self.at.local, self.ex).into_iter().filter(|d| d.to_lowercase().ends_with("-updater")) {
            let pending = join(&updater, "pending");
            let mut files = files(&updater, self.ex, self.stop, None);
            files.retain(|f| is_under(&f.path, &pending) || same(name(&f.path), "installer.exe"));
            if !files.is_empty() { all.push(Unit { root: updater, files, keep_root: true, check_all_locks: true, ..Default::default() }) }
        }
        for p in [r"NVIDIA\DisplayDriver", "AMD"] { all.extend(self.unit(join(&self.at.drive, p), None, &[])) }
        all
    }
}

pub fn filetime_now() -> u64 { (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() / 100) as u64 + 116_444_736_000_000_000 }

fn running() -> Vec<String> {
    let mut all = vec![];
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            all.push(String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase());
            more = Process32NextW(h, &mut e).is_ok();
        }
        let _ = CloseHandle(h);
    }
    all
}

/// L'appli qui se sert de cet élément en ce moment.
pub fn in_use_by(u: &Unit) -> Option<String> {
    let app = || Some(u.app.clone().unwrap_or(dit("Une appli", "An app").into()));
    if !u.processes.is_empty() {
        let running = running();
        if u.processes.iter().any(|p| running.contains(&format!("{}.exe", p.to_lowercase()))) { return app() }
    }
    if u.lock_file.as_ref().is_some_and(|l| is_locked(l)) { return app() }
    for f in &u.files {
        let n = name(&f.path);
        if (u.check_all_locks || matches!(n, "index" | "data_0" | "data_1") || n.to_lowercase().ends_with(".lock")) && is_locked(&f.path) { return app() }
    }
    None
}

pub fn clean(groups: &[Group], ex: &Exclusions, history: &mut History, progress: Progress, bin: &dyn Recycler) -> Outcome {
    let mut r = Outcome::default();
    let mut log = history.begin("nettoyage");
    for g in groups {
        progress(g.rule.name());
        for u in &g.units {
            if let Some(app) = in_use_by(u) { r.skip(&u.root, u.bytes(), &dire!("{app} est en cours d’utilisation", "{app} is in use")); continue }
            for f in &u.files { one(f, g.rule.permanent(), ex, bin, &mut log, &mut r) }
            remove_empty(&u.root, u.keep_root, ex);
        }
    }
    if r.files > 0 {
        let mut parts = vec![];
        if r.freed > 0 { parts.push(dire!("{} effacés définitivement", "{} erased for good", fmt::size(r.freed))) }
        if r.recycled > 0 { parts.push(dire!("{} dans la Corbeille", "{} in the Recycle Bin", fmt::size(r.recycled))) }
        r.history = Some(history.commit(log, &dire!("Nettoyage, {}", "Cleaning, {}", fmt::size(r.freed + r.recycled)), &format!("{}.", parts.join(", ")), r.freed, r.recycled));
    }
    r
}

fn one(f: &Entry, permanent: bool, ex: &Exclusions, bin: &dyn Recycler, log: &mut Pending, r: &mut Outcome) {
    if ex.contains(&f.path) { return }
    let Some(now) = now(&f.path) else { return };
    // Changé depuis l'analyse : quelqu'un s'en sert.
    if now.written != f.written || now.size != f.size { return r.skip(&f.path, f.size, dit("Modifié depuis l’analyse", "Changed since the scan")) }
    if permanent {
        if now.attributes & 1 != 0 && let Ok(m) = fs::symlink_metadata(&f.path) {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = fs::set_permissions(&f.path, p);
        }
        if fs::remove_file(&f.path).is_err() { return r.skip(&f.path, f.size, dit("Windows a refusé l’accès", "Windows denied access")) }
        r.freed += f.size;
    } else {
        if let Some(why) = bin.send(&f.path) { return r.skip(&f.path, f.size, &why) }
        r.recycled += f.size;
    }
    r.files += 1;
    log.add(&f.path, !permanent);
}

/// Retire seulement les dossiers vides : Windows refuse d'effacer un dossier où il reste quelque chose.
fn remove_empty(root: &str, keep_root: bool, ex: &Exclusions) {
    if ex.contains(root) || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) { return }
    for d in folders(root, ex) { remove_empty(&d, false, ex) }
    if !keep_root { let _ = fs::remove_dir(root); }
}
