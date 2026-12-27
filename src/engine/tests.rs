//! Les mêmes vérifications que la première version. Aucun test ne touche aux vrais fichiers.
use super::{*, bin::*, clean::*, disk::*, dup, index::*, store::*, tidy};
use std::{cell::RefCell, fs::{self, FileTimes}, os::windows::fs::{FileTimesExt, OpenOptionsExt}, path::Path, sync::{Arc, atomic::AtomicU32}, time::{Duration, SystemTime}};

const K: usize = 200_000;

/// Un faux disque complet, dans un dossier jetable.
struct Pc { root: String, at: Places, history: RefCell<History>, bin: RefCell<Vec<String>> }

impl Recycler for Pc {
    fn send(&self, path: &str) -> Option<String> { self.bin.borrow_mut().push(path.into()); fs::remove_file(path).unwrap(); None }
}

impl Drop for Pc { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }

fn none() -> Exclusions { Exclusions::default() }
fn ex(p: &[&str]) -> Exclusions { Exclusions::new(p) }
fn quiet(_: &str) {}
fn go() -> Stop { Stop::default() }
fn there(p: &str) -> bool { Path::new(p).exists() }

impl Pc {
    fn new() -> Pc {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = join(&normalize(&std::env::temp_dir().to_string_lossy()), &format!("rango-tests\\{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let p = |s: &str| { let p = join(&root, s); fs::create_dir_all(&p).unwrap(); p };
        let u = |s: &str| p(&format!(r"Users\camille\{s}"));
        let at = Places {
            drive: root.clone(), profile: p(r"Users\camille"), local: u(r"AppData\Local"), roaming: u(r"AppData\Roaming"), temp: u(r"AppData\Local\Temp"), windows: p("Windows"),
            downloads: u("Downloads"), documents: u("Documents"), desktop: u("Desktop"), videos: u("Videos"), music: u("Music"), pictures: u("Pictures"),
            personal: vec![u("Documents"), u("Downloads"), u("Videos"), u("Desktop")], programs: vec![p("Program Files")], real: false,
        };
        Pc { history: RefCell::new(History::new(&p("donnees"))), root, at, bin: Default::default() }
    }
    fn data(&self) -> String { join(&self.root, "donnees") }
    fn file(&self, rel: &str, size: usize, fill: u8, old: bool) -> String {
        let p = join(&self.root, rel);
        fs::create_dir_all(parent(&p).unwrap()).unwrap();
        fs::write(&p, vec![fill; size]).unwrap();
        if old {
            let t = SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
            fs::File::options().write(true).open(&p).unwrap().set_times(FileTimes::new().set_modified(t).set_created(t)).unwrap();
        }
        p
    }
    fn sized(&self, rel: &str, size: usize, fill: u8) -> String { self.file(&format!(r"Users\camille\{rel}"), size, fill, true) }
    fn user(&self, rel: &str) -> String { self.sized(rel, 10, 1) }
    fn recent(&self, rel: &str) -> String { self.file(&format!(r"Users\camille\{rel}"), 10, 1, false) }
    fn collect(&self) -> Vec<Group> { clean::collect(&self.at, &none(), &go()) }
    fn clean(&self, groups: &[Group], e: &Exclusions) -> Outcome { clean::clean(groups, e, &mut self.history.borrow_mut(), &quiet, self) }
    fn clean_all(&self, e: &Exclusions) -> Outcome { self.clean(&clean::collect(&self.at, e, &go()), e) }
    fn find(&self, e: &Exclusions) -> dup::Scan { dup::find(&self.at, e, true, &quiet, &go()).unwrap() }
    fn remove(&self, s: &dup::Scan) -> Outcome { dup::remove(&s.groups, &none(), &mut self.history.borrow_mut(), &quiet, self) }
    fn plan(&self, e: &Exclusions, s: Settings) -> tidy::Plan { tidy::plan(&self.at, e, &s, &quiet, &go()).unwrap() }
    fn apply(&self, p: &tidy::Plan, e: &Exclusions) -> tidy::Tidied { tidy::apply(p, e, &mut self.history.borrow_mut(), &quiet) }
    fn seen(&self, e: &Exclusions) -> Vec<String> { let mut v: Vec<_> = files(&self.at.profile, e, &go(), None).iter().map(|f| format!("{}|{}|{}", fold(&f.path), f.size, f.written)).collect(); v.sort(); v }
}

#[test]
fn un_dossier_exclu_couvre_ses_sous_dossiers_mais_pas_son_voisin() {
    let e = ex(&[r"C:\Users\x\Dév\"]);
    assert!(e.contains(r"c:\users\X\dÉv"));
    assert!(e.contains(r"C:\Users\x\Dév\a\b.txt"));
    assert!(!e.contains(r"C:\Users\x\Dév2\a.txt"));
    assert!(!e.contains(r"C:\Users\x"));
}

#[test]
fn un_disque_entier_peut_etre_exclu() {
    let e = ex(&[r"D:\"]);
    assert!(e.contains(r"D:\photos\a.jpg"));
    assert!(!e.contains(r"C:\photos\a.jpg"));
}

#[test]
fn le_parcours_n_ouvre_pas_un_dossier_exclu() {
    let pc = Pc::new();
    pc.user(r"Documents\a.txt");
    pc.user(r"Documents\Secret\b.txt");
    let asked = RefCell::new(vec![]);
    let e = ex(&[&join(&pc.at.documents, "Secret")]);
    assert_eq!(files(&pc.at.profile, &e, &go(), Some(&|p| { asked.borrow_mut().push(p.to_string()); true })).len(), 1);
    assert!(!asked.borrow().iter().any(|p| p.contains("Secret")));
}

#[test]
fn le_nettoyage_ne_suit_pas_les_jonctions() {
    let pc = Pc::new();
    let precious = pc.user(r"Documents\important.txt");
    pc.user(r"AppData\Local\npm-cache\_cacache\x");
    let link = join(&pc.at.local, r"npm-cache\_cacache\lien");
    std::process::Command::new("cmd").args(["/c", "mklink", "/J", &link, &pc.at.documents]).output().unwrap();
    assert!(there(&join(&link, "important.txt")));
    pc.clean_all(&none());
    assert!(there(&precious));
    fs::remove_dir(&link).unwrap();
    assert!(there(&precious));
}

#[test]
fn le_nettoyage_retire_les_caches_et_laisse_tout_le_reste() {
    let pc = Pc::new();
    let gone = [r"AppData\Local\Google\Chrome\User Data\Default\Cache\Cache_Data\f_1", r"AppData\Roaming\Discord\Code Cache\js\a", r"AppData\Local\pip\cache\http\a", r".gradle\caches\modules-2\a.jar",
        r"AppData\Roaming\Wondershare\Wondershare Filmora\Render\.Render\a.ts", r"AppData\Local\Temp\vieux\a.tmp"].map(|p| pc.user(p));
    let kept = [r"AppData\Local\Google\Chrome\User Data\Default\Preferences", r"AppData\Local\Google\Chrome\User Data\Default\Login Data", r"AppData\Roaming\Discord\Preferences", r"AppData\Roaming\Discord\Local Storage\a",
        r"AppData\Roaming\AutreAppli\Cache\donnees", r"AppData\Local\Package Cache\{x}\setup.exe", r"AppData\Local\pnpm\store\v11\a", r"AppData\Roaming\Wondershare\Wondershare Filmora\projet.wfp",
        r"Documents\lettre.docx", r"Downloads\film.iso"].map(|p| pc.user(p));
    let r = pc.clean_all(&none());
    for f in &gone { assert!(!there(f), "{f}") }
    for f in &kept { assert!(there(f), "{f}") }
    assert_eq!(r.freed, 60);
    assert_eq!(History::new(&pc.data()).total_freed(), 60);
}

#[test]
fn un_cache_exclu_reste_en_place() {
    let pc = Pc::new();
    let (a, b) = (pc.user(r"AppData\Local\pip\cache\garde\a"), pc.user(r"AppData\Local\pip\cache\b"));
    pc.clean_all(&ex(&[parent(&a).unwrap()]));
    assert!(there(&a) && !there(&b));
}

#[test]
fn une_exclusion_ajoutee_apres_l_analyse_est_respectee() {
    let pc = Pc::new();
    let a = pc.user(r"AppData\Local\pip\cache\a");
    pc.clean(&pc.collect(), &ex(&[parent(&a).unwrap()]));
    assert!(there(&a));
}

#[test]
fn un_element_temporaire_avec_un_fichier_recent_reste_entier() {
    let pc = Pc::new();
    let a = pc.user(r"AppData\Local\Temp\appli\vieux.dll");
    pc.recent(r"AppData\Local\Temp\appli\neuf.log");
    pc.clean_all(&none());
    assert!(there(&a));
}

#[test]
fn un_cache_ouvert_par_une_appli_est_saute_et_signale() {
    let pc = Pc::new();
    pc.user(r"AppData\Roaming\Discord\Preferences");
    let other = pc.user(r"AppData\Roaming\Discord\Cache\Cache_Data\f_1");
    let index = pc.user(r"AppData\Roaming\Discord\Cache\Cache_Data\data_1");
    let _open = fs::OpenOptions::new().read(true).write(true).share_mode(3).open(index).unwrap();
    let r = pc.clean_all(&none());
    assert!(there(&other));
    assert!(r.skipped.len() == 1 && r.skipped[0].reason.contains("Discord"));
}

#[test]
fn une_appli_ouverte_protege_tous_ses_caches() {
    let pc = Pc::new();
    pc.user(r"AppData\Roaming\Canva\Preferences");
    let a = pc.user(r"AppData\Roaming\Canva\Code Cache\js\a");
    let held = pc.user(r"AppData\Roaming\Canva\lockfile");
    { let _open = fs::OpenOptions::new().read(true).write(true).share_mode(1).open(&held).unwrap(); pc.clean_all(&none()); }
    assert!(there(&a));
    fs::remove_file(held).unwrap();
    pc.clean_all(&none());
    assert!(!there(&a));
}

#[test]
fn les_sauvegardes_de_jeu_et_les_vignettes_ne_sont_pas_des_doublons() {
    let pc = Pc::new();
    for n in 1..3 { pc.sized(&format!(r"Documents\PCSX2\memcards\Mcd00{n}.ps2"), K, 1); pc.sized(&format!(r"Videos\.thumbnails\{n}.jpg"), K, 3); }
    assert!(pc.find(&none()).groups.is_empty());
}

#[test]
fn un_fichier_modifie_depuis_l_analyse_reste() {
    let pc = Pc::new();
    let a = pc.user(r"AppData\Local\pip\cache\a");
    let groups = pc.collect();
    fs::write(&a, "nouveau contenu").unwrap();
    pc.clean(&groups, &none());
    assert!(there(&a));
}

#[test]
fn un_fichier_en_lecture_seule_part_avec_son_cache() {
    let pc = Pc::new();
    let a = pc.user(r"AppData\Local\pip\cache\a");
    let mut p = fs::metadata(&a).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&a, p).unwrap();
    assert_eq!(pc.clean_all(&none()).freed, 10);
    assert!(!there(&a));
}

#[test]
fn les_restes_d_installation_vont_a_la_corbeille() {
    let pc = Pc::new();
    let (a, b) = (pc.user(r"AppData\Local\canva-updater\installer.exe"), pc.user(r"AppData\Local\canva-updater\reglages.json"));
    let r = pc.clean_all(&none());
    assert_eq!(*pc.bin.borrow(), [a.clone()]);
    assert!(there(&b) && r.freed == 0);
    assert_eq!(pc.history.borrow().recycled_files(&r.history.unwrap()), [a]);
}

#[test]
fn un_dossier_temporaire_detourne_vers_les_documents_n_est_jamais_vide() {
    let pc = Pc::new();
    let a = pc.user(r"Documents\Temp\a.txt");
    let at = Places { temp: join(&pc.at.documents, "Temp"), ..pc.at.clone() };
    pc.clean(&clean::collect(&at, &none(), &go()), &none());
    assert!(there(&a));
    assert!(!safe(&pc.at.profile, &pc.at) && !safe(&pc.at.drive, &pc.at));
}

#[test]
fn l_analyse_range_chaque_fichier_dans_un_seul_groupe() {
    let pc = Pc::new();
    for (p, n) in [(r"AppData\Local\pip\cache\a", 1000), (r"AppData\Local\appli\a.dll", 2000), (r"Downloads\a.zip", 3000), (r"Downloads\a.iso", 4000), (r"Videos\a.mp4", 5000), (r"Documents\a.docx", 6000), (r"Documents\Travail\b.docx", 50_000)] { pc.sized(p, n, 1); }
    for (p, n) in [(r"Windows\a.dll", 7000), (r"Program Files\a.exe", 8000), (r"Jeux\a.dat", 9000)] { pc.file(p, n, 1, true); }
    let a = analyze::run(&pc.at, &ex(&[&join(&pc.at.documents, "Travail")]), (200_000, 100_000), &quiet, &go()).unwrap();
    // Le dossier exclu n'est connu que par différence.
    assert_eq!((a.clean_bytes(), a.decide_bytes(), a.keep_bytes(), a.unread_bytes()), (1000, 12_000, 32_000, 55_000));
}

#[test]
fn les_doublons_sont_trouves_et_un_exemplaire_reste() {
    let pc = Pc::new();
    let (keep, copy, other) = (pc.sized(r"Documents\Cours\a.pdf", K, 1), pc.sized(r"Downloads\a (1).pdf", K, 1), pc.sized(r"Documents\b.pdf", K, 2));
    let s = pc.find(&none());
    assert_eq!(s.groups.len(), 1);
    assert_eq!(s.groups[0].copies[s.groups[0].keep].path, keep);
    let r = pc.remove(&s);
    assert_eq!(*pc.bin.borrow(), [copy]);
    assert_eq!(r.recycled, K as u64);
    assert!(there(&keep) && there(&other));
}

#[test]
fn deux_noms_du_meme_fichier_ne_sont_pas_des_doublons() {
    let pc = Pc::new();
    let a = pc.sized(r"Documents\a.pdf", K, 1);
    fs::hard_link(&a, join(&pc.at.downloads, "a.pdf")).unwrap();
    assert!(pc.find(&none()).groups.is_empty());
}

#[test]
fn une_copie_changee_apres_l_analyse_n_est_pas_supprimee() {
    let pc = Pc::new();
    pc.sized(r"Documents\a.pdf", K, 1);
    let copy = pc.sized(r"Downloads\a.pdf", K, 1);
    let s = pc.find(&none());
    pc.sized(r"Downloads\a.pdf", K, 9);
    let r = pc.remove(&s);
    assert!(there(&copy) && r.skipped.len() == 1);
}

#[test]
fn si_l_exemplaire_garde_a_disparu_rien_ne_part() {
    let pc = Pc::new();
    let (keep, copy) = (pc.sized(r"Documents\a.pdf", K, 1), pc.sized(r"Downloads\a.pdf", K, 1));
    let s = pc.find(&none());
    fs::remove_file(keep).unwrap();
    pc.remove(&s);
    assert!(there(&copy));
}

fn montage(zipped: bool) {
    use std::io::Write;
    let pc = Pc::new();
    pc.sized(r"Documents\été.mp4", K, 1);
    let used = pc.sized(r"Downloads\été.mp4", K, 1);
    pc.sized(r"Desktop\été.mp4", K, 1);
    let project = join(&pc.at.videos, "Clip.wfp");
    let json = format!("{{\"path\":\"{}\"}}", used.replace('\\', r"\\").replace('é', r"\u00e9"));
    if zipped {
        let mut z = zip::ZipWriter::new(fs::File::create(&project).unwrap());
        z.start_file("projet.json", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(json.as_bytes()).unwrap();
        z.finish().unwrap();
    } else { fs::write(&project, json).unwrap() }
    let mut s = pc.find(&none());
    assert_eq!(s.groups.len(), 1);
    let g = &mut s.groups[0];
    assert_eq!(g.copies[g.keep].path, used);
    assert!(g.copies[g.keep].protected.as_ref().unwrap().contains("Clip"));
    g.keep = g.copies.iter().position(|c| c.path.contains("Documents")).unwrap();
    assert!(!g.leaving().any(|c| c.path == used));
}
#[test]
fn un_fichier_utilise_par_un_montage_est_protege() { montage(false) }
#[test]
fn un_fichier_utilise_par_un_montage_compresse_est_protege() { montage(true) }

#[test]
fn les_projets_de_code_et_les_dossiers_exclus_n_ont_pas_de_doublons() {
    let pc = Pc::new();
    pc.user(r"Documents\site\package.json");
    for p in [r"Documents\a.pdf", r"Documents\site\src\a.pdf", r"Documents\Prive\a.pdf"] { pc.sized(p, K, 1); }
    assert!(pc.find(&ex(&[&join(&pc.at.documents, "Prive")])).groups.is_empty());
}

#[test]
fn un_fichier_part_a_la_vraie_corbeille_et_revient() {
    let pc = Pc::new();
    let a = pc.sized(r"Documents\rango-essai-corbeille.txt", 1234, 1);
    assert_eq!(RecycleBin.send(&a), None);
    assert!(!there(&a));
    assert_eq!(restore(std::slice::from_ref(&a)), (1, vec![]));
    assert_eq!(fs::metadata(&a).unwrap().len(), 1234);
}

#[test]
fn le_rangement_deplace_les_fichiers_isoles_et_s_annule() {
    let pc = Pc::new();
    let moved = [r"Downloads\chanson.mp3", r"Downloads\setup.exe", r"Downloads\Capture d’écran 12.png"].map(|p| pc.user(p));
    let still = [r"Downloads\Album\autre.mp3", r"Downloads\donnees.xyz", r"Desktop\appli.lnk"].map(|p| pc.user(p));
    let r = pc.apply(&pc.plan(&none(), Settings::default()), &none());
    assert_eq!(r.moved, 3);
    assert!(there(&join(&pc.at.music, r"Morceaux\chanson.mp3")) && there(&join(&pc.at.downloads, r"Installateurs\setup.exe")) && there(&join(&pc.at.pictures, r"Captures\Capture d’écran 12.png")));
    assert!(still.iter().all(|p| there(p)));
    assert_eq!(tidy::undo(&History::new(&pc.data()).moves(&r.history.unwrap())), (3, vec![]));
    assert!(moved.iter().all(|p| there(p)) && !there(&join(&pc.at.music, "Morceaux")));
}

#[test]
fn le_rangement_n_ecrase_jamais_et_l_annulation_non_plus() {
    let pc = Pc::new();
    let (first, a) = (pc.sized(r"Music\Morceaux\a.mp3", 50, 7), pc.sized(r"Downloads\a.mp3", 20, 1));
    let r = pc.apply(&pc.plan(&none(), Settings::default()), &none());
    let size = |p: &str| fs::metadata(p).unwrap().len();
    assert_eq!((size(&first), size(&join(&pc.at.music, r"Morceaux\a (2).mp3"))), (50, 20));
    pc.sized(r"Downloads\a.mp3", 99, 1);
    assert_eq!(tidy::undo(&pc.history.borrow().moves(&r.history.unwrap())).1.len(), 1);
    assert_eq!(size(&a), 99);
}

#[test]
fn le_rangement_respecte_les_exclusions_a_l_aller_et_a_l_arrivee() {
    let pc = Pc::new();
    pc.user(r"Downloads\a.mp3");
    pc.user(r"Downloads\setup.exe");
    assert!(pc.plan(&ex(&[&pc.at.downloads]), Settings::default()).groups.is_empty());
    let p = pc.plan(&ex(&[&pc.at.music]), Settings::default());
    assert_eq!(p.groups.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["1 installateur"]);
    assert_eq!(pc.apply(&pc.plan(&none(), Settings::default()), &ex(&[&pc.at.downloads])).moved, 0);
}

#[test]
fn les_montages_les_paires_et_les_fichiers_recents_ne_bougent_pas() {
    let pc = Pc::new();
    let used = pc.user(r"Downloads\plan.mp4");
    pc.user(r"Downloads\film.mkv");
    pc.user(r"Downloads\film.srt");
    pc.recent(r"Downloads\encours.zip");
    fs::write(join(&pc.at.videos, "Clip.wfp"), used).unwrap();
    let p = pc.plan(&none(), Settings::default());
    assert!(p.groups.is_empty() && p.protected == 1);
}

#[test]
fn un_programme_pose_avec_ses_dll_n_est_pas_demonte() {
    let pc = Pc::new();
    pc.user(r"Downloads\jeu.exe");
    pc.user(r"Downloads\jeu.dll");
    assert!(pc.plan(&none(), Settings::default()).groups.is_empty());
}

#[test]
fn les_noms_vagues_et_le_bureau_sont_demandes_puis_deviennent_des_regles() {
    let pc = Pc::new();
    pc.user(r"Downloads\Sans titre.png");
    pc.user(r"Desktop\Lettre de motivation.pdf");
    let mut p = pc.plan(&none(), Settings::default());
    assert!(p.groups.is_empty() && p.asks.len() == 2);
    for a in &mut p.asks { a.to = None }
    assert_eq!(pc.apply(&p, &none()).moved, 0);
    let career = join(&pc.at.documents, "Carrière");
    let rule = |e: &str, from: &str, to: Option<&String>| TidyRule { extension: e.into(), from: from.into(), to: to.cloned(), on: true };
    let p = pc.plan(&none(), Settings { tidy_rules: vec![rule(".pdf", &pc.at.desktop, Some(&career)), rule(".png", &pc.at.downloads, None)], ..Default::default() });
    assert!(p.asks.is_empty() && p.groups.len() == 1 && p.groups[0].to == career);
    assert!(pc.plan(&none(), Settings { tidy_off: vec!["documents".into(), "images".into()], ..Default::default() }).asks.is_empty());
}

#[test]
fn l_index_suit_tous_les_changements_du_disque() {
    let pc = Pc::new();
    let file = join(&pc.root, "index.bin");
    let d = |p: &str| join(&pc.at.documents, p);
    for i in 0..30 { pc.user(&format!(r"Documents\stable{i}\a.txt")); }
    let (grows, gone) = (pc.user(r"Documents\grossit\a.txt"), pc.user(r"Documents\part\a.txt"));
    pc.user(r"Documents\vide\a.txt");
    pc.sized(r"Documents\un\sous\1.txt", 11, 1);
    pc.sized(r"Documents\deux\sous\2.txt", 22, 1);
    let drive = root(&pc.root);
    let Some(index) = DiskIndex::open(drive, &file) else { return };
    let e = none().with(Arc::new(index));
    assert_eq!(pc.seen(&none()), pc.seen(&e));
    e.index.as_ref().unwrap().save(&file, &e);

    fs::write(&grows, vec![b'x'; 5000]).unwrap();
    fs::remove_file(&gone).unwrap();
    pc.user(r"Documents\nouveau\profond\b.txt");
    // Recréé vide, puis deux dossiers qui échangent leurs noms : les pièges d'un index par chemin.
    fs::remove_dir_all(d("vide")).unwrap();
    fs::create_dir(d("vide")).unwrap();
    for (a, b) in [("un", "x"), ("deux", "un"), ("x", "deux")] { fs::rename(d(a), d(b)).unwrap() }

    let index = Arc::new(DiskIndex::open(drive, &file).unwrap());
    assert!(index.len() > 30);
    assert_eq!(index.refresh(&go()), Some(State::Updated));
    let e = none().with(index.clone());
    assert_eq!(pc.seen(&none()), pc.seen(&e));
    assert!((1..=20).contains(&index.reads()), "{}", index.reads());
    // Rien n'a bougé : rien n'est relu.
    assert_eq!(index.refresh(&go()), Some(State::Updated));
    pc.seen(&e);
    assert_eq!(index.reads(), 0);
}

#[test]
fn l_index_n_ouvre_ni_ne_garde_un_dossier_exclu() {
    let pc = Pc::new();
    let file = join(&pc.root, "index.bin");
    pc.user(r"Documents\secret\cache.txt");
    pc.user(r"Documents\public.txt");
    let drive = root(&pc.root);
    let Some(index) = DiskIndex::open(drive, &file).map(Arc::new) else { return };
    assert_eq!(files(&pc.at.documents, &none().with(index.clone()), &go(), None).len(), 2);
    let e = ex(&[&join(&pc.at.documents, "secret")]).with(index.clone());
    assert_eq!(files(&pc.at.documents, &e, &go(), None).len(), 1);
    index.save(&file, &e);
    assert_eq!(DiskIndex::open(drive, &file).unwrap().len(), index.len() - 1);
}

#[test]
fn un_index_trop_ancien_montre_l_ancien_puis_relit_tout() {
    let pc = Pc::new();
    let (data, drive) = (pc.data(), root(&pc.root).to_string());
    pc.user(r"Documents\a.txt");
    let count = |e: &Exclusions| Some(files(&pc.at.documents, e, &go(), None).len());
    let make_old = || { let i = DiskIndex::open(&drive, &path_in(&data)).unwrap(); i.make_old(); i.save(&path_in(&data), &none()) };
    let k = Keeper::new(&data);
    assert!(k.analyze(&drive, &none(), true, |e, _| count(e), &go()).unwrap().fresh);
    k.save(&none());
    if k.size() == 0 { return }
    make_old();
    pc.user(r"Documents\b.txt");

    let k = Keeper::new(&data);
    let old = k.analyze(&drive, &none(), true, |e, _| count(e), &go()).unwrap();
    assert_eq!((old.result, old.fresh), (1, false));
    // Doublons et rangement lisent alors le vrai disque, jamais l'ancien index.
    assert_eq!(k.read(&none(), count, &go()), Some(2));
    // Une relecture interrompue ne remplace rien, puis reprend.
    let halt = go();
    assert_eq!(k.rebuild(&drive, &none(), |e| { count(e); halt.ask(); None::<usize> }, &halt), None);
    assert_eq!(k.rebuild(&drive, &none(), count, &go()), Some(2));
    let again = k.analyze(&drive, &none(), true, |e, _| count(e), &go()).unwrap();
    assert_eq!((again.result, again.fresh), (2, true));

    // Nettoyer refuse l'ancien index : tout est relu avant de répondre.
    make_old();
    let strict = Keeper::new(&data).analyze(&drive, &none(), false, |e, _| count(e), &go()).unwrap();
    assert_eq!((strict.result, strict.fresh), (2, true));
}

#[test]
fn un_index_abime_est_ignore() {
    let pc = Pc::new();
    let file = join(&pc.root, "index.bin");
    pc.user(r"Documents\a.txt");
    let drive = root(&pc.root);
    let Some(index) = DiskIndex::open(drive, &file).map(Arc::new) else { return };
    let e = none().with(index.clone());
    pc.seen(&e);
    index.save(&file, &e);
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    assert_eq!(DiskIndex::open(drive, &file).unwrap().len(), 0);
    fs::write(&file, "n'importe quoi").unwrap();
    assert_eq!(DiskIndex::open(drive, &file).unwrap().len(), 0);
}

#[test]
fn les_reglages_se_relisent() {
    let pc = Pc::new();
    let s = Settings { excluded: vec![r"D:\Photos de famille".into()], welcomed: true, ..Default::default() };
    s.save(&pc.root);
    assert_eq!(Settings::load(&pc.root), s);
    assert!(!Settings::load(&join(&pc.root, "absent")).welcomed);
}

#[test]
fn les_fichiers_de_la_premiere_version_se_relisent() {
    let pc = Pc::new();
    fs::create_dir_all(join(&pc.root, "historique")).unwrap();
    fs::write(join(&pc.root, "reglages.json"), r#"{"Excluded":["D:\\Photos"],"Welcomed":true,"ProtectProjects":false,"Theme":"sombre","TidyOff":["images"],"TidyRules":[{"Extension":".pdf","From":"C:\\a","To":null,"On":true}]}"#).unwrap();
    fs::write(join(&pc.root, r"historique\index.json"), r#"[{"Id":"x","When":"2026-12-24T18:05:06.1234567+01:00","Kind":"analyse","Title":"Première analyse","Detail":"d","Freed":5,"Recycled":0,"Restored":false}]"#).unwrap();
    let s = Settings::load(&pc.root);
    assert!(s.excluded == [r"D:\Photos"] && !s.protect_projects && s.theme == "sombre" && s.tidy_rules[0].to.is_none());
    assert_eq!(History::new(&pc.root).total_freed(), 5);
}

#[test]
fn les_tailles_et_les_nombres_sont_en_francais() {
    for (n, s) in [(0, "0 Go"), (1500, "1 Ko"), (800_000_000, "763 Mo"), (1_800_000_000, "1,7 Go"), (254_000_000_000, "237 Go"), (20_000_000, "19 Mo")] { assert_eq!(fmt::size(n), s) }
    assert_eq!(fmt::count(1, "copie", "copies"), "1 copie");
    assert_eq!(fmt::count(12345, "copie", "copies"), "12\u{202f}345 copies");
}

/// La langue est commune à tout le programme : ce test se lance seul, dans son propre processus.
#[test]
#[ignore = "change la langue de tout le programme : à lancer seul"]
fn en_anglais() {
    let pc = Pc::new();
    let music = tidy::KINDS.iter().find(|k| k.id == "musiques").unwrap();
    super::speak(true);
    for (n, s) in [(0, "0 GB"), (1500, "1 KB"), (800_000_000, "763 MB"), (1_800_000_000, "1.7 GB"), (254_000_000_000, "237 GB")] { assert_eq!(fmt::size(n), s) }
    for (n, s) in [(0, "0 copies"), (1, "1 copy"), (12345, "12,345 copies")] { assert_eq!(fmt::count(n, "copy", "copies"), s) }
    assert_eq!(pc.at.label(&join(&pc.at.downloads, "a.zip")), r"Downloads\a.zip");
    assert_eq!(music.destination(&pc.at).unwrap(), join(&pc.at.music, "Tracks"));
    fs::create_dir_all(join(&pc.at.music, "Morceaux")).unwrap();
    assert_eq!(music.destination(&pc.at).unwrap(), join(&pc.at.music, "Morceaux"));
    fs::create_dir_all(join(&pc.at.music, "Tracks")).unwrap();
    assert_eq!(music.destination(&pc.at).unwrap(), join(&pc.at.music, "Tracks"));
    super::speak(false);
    fs::create_dir_all(join(&pc.at.pictures, "Screenshots")).unwrap();
    assert_eq!(tidy::KINDS[0].destination(&pc.at).unwrap(), join(&pc.at.pictures, "Captures"));
    assert_eq!(music.destination(&pc.at).unwrap(), join(&pc.at.music, "Morceaux"));
}
