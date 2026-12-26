//! Captures et mesures, avec les données d'exemple de la maquette. Absent de la version livrée.
use crate::{Theme, ui::Ui, engine::{Outcome, Skipped, Stop, analyze::{self, Analysis, Block, Verdict}, clean::{self, Group, Rule, Unit}, disk::*, dup::{self, Copy, CopyGroup, Scan}, fmt, index::DiskIndex, store::*, tidy::{self, Ask, Plan, TidyGroup}}};
use chrono::Local;
use slint::{ComponentHandle, Timer};
use std::{fmt::Write, fs, rc::Rc, sync::Arc, time::{Duration, Instant}};

const ME: &str = r"C:\Users\Camille";
fn go(v: f64) -> u64 { (v * (1u64 << 30) as f64) as u64 }
fn mo(v: f64) -> u64 { (v * (1u64 << 20) as f64) as u64 }

/// `--moteur <fichier> <exclus…>` : lit le vrai disque sans rien modifier, avec et sans index, et note chiffres et durées.
pub fn engine(args: &[String]) -> bool {
    let [mode, out, excluded @ ..] = args else { return false };
    if mode != "--moteur" { return false }
    let (at, ex, stop, mut t, mut w) = (Places::current(), Exclusions::new(excluded), Stop::default(), Instant::now(), String::new());
    let mut say = |s: String| { let _ = writeln!(w, "{:6.1} s  {s}", t.elapsed().as_secs_f64()); fs::write(out, &w).unwrap(); t = Instant::now() };
    let run = |e: &Exclusions| analyze::run(&at, e, at.space(), &|_| {}, &stop).unwrap();
    let text = |a: &Analysis| format!("nettoyer {}, voir {}, garder {}, non lu {}, gros fichiers {}", fmt::size(a.clean_bytes()), fmt::size(a.decide_bytes()), fmt::size(a.keep_bytes()), fmt::size(a.unread_bytes()), a.big.len());
    let file = format!("{out}.bin");
    let index = Arc::new(DiskIndex::new(&at.drive));
    let a = run(&ex.with(index.clone()));
    say(format!("première analyse : {}", text(&a)));
    index.save(&file, &ex);
    say(format!("enregistrement, {}, {} dossiers", fmt::size(now(&file).unwrap().size), index.len()));
    drop(index);
    let index = Arc::new(DiskIndex::open(&at.drive, &file).unwrap());
    say(format!("ouverture, {} dossiers", index.len()));
    let state = index.refresh(&stop);
    let quick = run(&ex.with(index.clone()));
    say(format!("{state:?}, avec index : {}, {} dossiers relus", text(&quick), index.reads()));
    say(format!("sans index : {}", text(&run(&ex))));
    let _ = fs::remove_file(&file);
    for b in &quick.boxes { say(format!("  {:?} {} {}", b.verdict, b.name, fmt::size(b.bytes))) }
    for g in &quick.clean {
        say(format!("  {} {}", g.rule.name(), fmt::size(g.bytes())));
        let mut u: Vec<_> = g.units.iter().collect();
        u.sort_by_key(|u| std::cmp::Reverse(u.bytes()));
        for u in u.iter().take(6) { say(format!("     {} {} [{}]", fmt::size(u.bytes()), u.root, clean::in_use_by(u).unwrap_or_default())) }
    }
    say(format!("exclus lus : {}", quick.clean.iter().flat_map(|g| &g.units).flat_map(|u| &u.files).chain(&quick.big).filter(|f| ex.contains(&f.path)).count()));
    let c = dup::find(&at, &ex.with(index.clone()), true, &|_| {}, &stop).unwrap();
    say(format!("doublons, {} groupes, {}, projets illisibles {}, copies protégées {}", c.groups.len(), fmt::size(c.gain()), c.unreadable, c.groups.iter().flat_map(|g| &g.copies).filter(|c| c.protected.is_some()).count()));
    let p = tidy::plan(&at, &ex, &Settings::default(), &|_| {}, &stop).unwrap();
    for g in &p.groups { say(format!("  {} -> {}", g.label, g.to)) }
    say(format!("à classer {}, protégés {}", p.asks.len(), p.protected));
    true
}

/// `--capture <dossier> <clair|sombre>` : des réglages d'exemple, jamais ceux de l'utilisateur.
pub fn home(args: &[String]) -> Option<(String, Places)> {
    let [mode, dir, theme] = args else { return None };
    if mode != "--capture" { return None }
    let data = join(&normalize(dir), "donnees");
    let _ = fs::remove_dir_all(&data);
    Settings { excluded: vec![format!(r"{ME}\Travail"), r"D:\Photos de famille".into()], welcomed: true, theme: theme.clone(), ..Default::default() }.save(&data);
    let p = |s: &str| format!(r"{ME}\{s}");
    Some((data, Places { profile: ME.into(), downloads: p("Downloads"), desktop: p("Desktop"), music: p("Music"), pictures: p("Pictures"), videos: p("Videos"), documents: p("Documents"), ..Places::current() }))
}

fn entry(path: String, size: u64) -> Entry { Entry { path, size, attributes: 0, written: 0, created: 0 } }

fn sample() -> Analysis {
    let g = |rule, v| Group { rule, units: vec![Unit { root: r"C:\x".into(), files: vec![entry(r"C:\x\y".into(), go(v))], keep_root: true, ..Default::default() }] };
    let b = |name, v, verdict| Block { name, bytes: go(v), verdict };
    Analysis {
        total: go(237.0), free: go(6.9), when: Local::now() - Duration::from_secs(150), fresh: true,
        clean: vec![g(Rule::Caches, 13.4), g(Rule::Dev, 7.1), g(Rule::Renders, 6.9), g(Rule::Temp, 5.8), g(Rule::Installers, 1.8)],
        decide: vec![("Vidéos de plus de 1 Go", go(31.2)), ("Autres vidéos", go(14.8)), ("Archives zip et rar", go(14.3)), ("Images disque ISO", go(12.0)), ("Autres téléchargements", go(11.7))],
        keep: vec![("Applications", go(38.0)), ("Windows", go(30.0)), ("Photos et musique", go(29.1))],
        boxes: vec![b("À nettoyer", 35.0, Verdict::Clean), b("Vidéos", 46.0, Verdict::Decide), b("Téléchargements", 38.0, Verdict::Decide), b("Applications", 38.0, Verdict::Keep), b("Windows", 30.0, Verdict::Keep), b("Photos et musique", 29.1, Verdict::Keep), b("Non analysé", 14.0, Verdict::Unread)],
        big: vec![entry(format!(r"{ME}\Videos\Vacances.mp4"), go(4.2)), entry(format!(r"{ME}\Downloads\systeme.iso"), go(3.1))],
    }
}

fn copies() -> Scan {
    let c = |size, list: &[(&str, bool)]| CopyGroup { size: mo(size), keep: 0, keep_all: false, copies: list.iter().map(|(p, held)| Copy { path: format!(r"{ME}\{p}"), written: 0, protected: held.then(|| "Utilisé par le montage « Clip été ». Il ne sera pas supprimé.".into()) }).collect() };
    Scan { unreadable: 0, groups: vec![
        c(210.0, &[(r"Pictures\Affiches\Affiche concert.psd", false), (r"Downloads\Affiche concert (2).psd", false)]),
        c(152.0, &[(r"Documents\Cours\Java\jdk-17_windows.zip", false), (r"Downloads\jdk-17_windows.zip", false)]),
        c(118.0, &[(r"Videos\Clips\Intro été.mp4", false), (r"Downloads\Intro été.mp4", true), (r"Music\Intro été.mp4", false), (r"Desktop\Intro été (1).mp4", false)]),
        c(63.0, &[(r"Pictures\Logos\Maquette logo.zip", false), (r"Downloads\Maquette logo (2).zip", false), (r"Desktop\Maquette logo.zip", false)]),
        c(49.0, &[(r"Documents\Rapports\Rapport final.pdf", false), (r"Documents\Rapports\Rapport final_1.pdf", false)]),
    ] }
}

fn plan() -> Plan {
    let many = |n, folder: &str, name: &str| (1..=n).map(|i| entry(format!(r"{ME}\{folder}\{name} {i}"), mo(3.0))).collect::<Vec<_>>();
    let g = |label: &str, to: &str, files| TidyGroup { label: label.into(), to: format!(r"{ME}\{to}"), files, on: true };
    let a = |p: &str, size, to: &str| { let to = format!(r"{ME}\{to}"); Ask { file: entry(format!(r"{ME}\{p}"), size), choices: vec![to.clone()], to: Some(to), always: false } };
    Plan { protected: 28, groups: vec![
        g("48 musiques", r"Music\Morceaux", [many(20, "Music", "Titre"), many(28, "Downloads", "Titre")].concat()), g("31 images", r"Pictures\Téléchargées", many(31, "Downloads", "Image")),
        g("19 installateurs", r"Downloads\Installateurs", many(19, "Downloads", "Setup")), g("14 documents", r"Documents\À trier", many(14, "Downloads", "Cours")),
    ], asks: vec![a(r"Desktop\Lettre de motivation.pdf", 120 * 1024, r"Documents\À trier"), a(r"Downloads\Sans titre.png", 640 * 1024, r"Pictures\Téléchargées")] }
}

fn save(u: &Ui, path: &str) {
    let shot = u.app.window().take_snapshot().expect("image");
    let mut e = png::Encoder::new(fs::File::create(path).unwrap(), shot.width(), shot.height());
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(shot.as_bytes()).unwrap();
}

type Step = (&'static str, u64, std::boxed::Box<dyn Fn(&Rc<Ui>)>);

fn play(u: Rc<Ui>, dir: String, mut steps: std::vec::IntoIter<Step>) {
    let Some((name, wait, go)) = steps.next() else { let _ = slint::quit_event_loop(); return };
    go(&u);
    Timer::single_shot(Duration::from_millis(wait), move || { if !name.is_empty() { save(&u, &format!("{dir}/{name}.png")) } play(u, dir, steps) });
}

pub fn run(u: &Rc<Ui>, args: &[String]) -> bool {
    let [mode, dir, _] = args else { return false };
    if mode != "--capture" { return false }
    let dir = normalize(dir);
    u.s.borrow_mut().history.as_mut().unwrap().items = [("a", "doublons", "15:08", "Doublons mis à la Corbeille, 773 Mo", "9 copies. Vous pouvez encore les restaurer.", 0.0), ("b", "nettoyage", "14:52", "Nettoyage, 28,0 Go", "26,2 Go effacés définitivement, 1,8 Go dans la Corbeille.", 26.2), ("c", "analyse", "14:46", "Première analyse", "Rien n’a été modifié. 2 dossiers exclus.", 0.0)]
        .into_iter().map(|(id, kind, at, title, detail, freed)| Item { id: id.into(), kind: kind.into(), when: Local::now().date_naive().and_time(at.parse::<chrono::NaiveTime>().unwrap_or_default()).and_local_timezone(Local).unwrap(), title: title.into(), detail: detail.into(), freed: go(freed), recycled: 0, restored: false }).collect();
    fn st(name: &'static str, wait: u64, f: impl Fn(&Rc<Ui>) + 'static) -> Step { (name, wait, std::boxed::Box::new(f)) }
    fn act(u: &Rc<Ui>, what: &str, i: i32) { u.view().invoke_act(what.into(), i) }
    let ready = |u: &Rc<Ui>| { u.set_analysis(sample()); u.set_copies(copies(), 2); u.s.borrow_mut().plan = Some(plan()) };
    let made = |dir: &str, n: &str| { let p = join(&join(dir, "essai"), n); fs::create_dir_all(parent(&p).unwrap()).unwrap(); fs::write(&p, vec![0u8; 300_000]).unwrap(); p };
    let log = { let d = dir.clone(); move |t: String| { use std::io::Write; let _ = writeln!(fs::File::options().create(true).append(true).open(join(&d, "actions.txt")).unwrap(), "{t}"); } };
    let _ = fs::remove_file(join(&dir, "actions.txt"));
    let _ = fs::remove_dir_all(join(&dir, "essai"));
    fs::create_dir_all(join(&dir, "Comptabilité")).unwrap();
    let (d1, d2, d3, d4, d5) = (dir.clone(), dir.clone(), dir.clone(), dir.clone(), dir.clone());
    let (l1, l2, l3, l4) = (log.clone(), log.clone(), log.clone(), log.clone());
    let steps = vec![
        st("Bienvenue", 900, |u| u.show_welcome()),
        st("film_ajout", 250, move |u| u.add_folders(vec![join(&d1, "Comptabilité")])),
        st("Bienvenue_3", 700, |_| {}),
        st("film_retrait", 130, |u| act(u, "retirer", 0)),
        st("Bienvenue_2", 700, |_| {}),
        st("film_vue_1", 420, move |u| { ready(u); u.show_home() }),
        st("film_vue_2", 200, |_| {}),
        st("Main", 1500, |_| {}),
        st("Gros", 700, |u| u.show_big()),
        st("Nettoyer", 900, |u| u.show_clean()),
        st("Nettoyer_tout", 700, |u| act(u, "tout", 0)),
        st("", 500, |u| { act(u, "tout", 0); act(u, "tout", 0); act(u, "cocher", 2) }),
        st("Confirmation", 700, |u| u.show_confirm()),
        st("Resultat", 1200, |u| { let mut r = Outcome { freed: go(26.2), recycled: go(1.8), files: 9, ..Default::default() }; r.skipped.push(Skipped { path: "x".into(), bytes: mo(120.0), reason: "Discord est en cours d’utilisation".into() }); u.show_result(&r, go(33.1), go(237.0)) }),
        st("Doublons", 900, |u| u.show_copies()),
        st("Doublons_accord", 500, |u| act(u, "copies", 0)),
        st("Doublons_autre", 500, |u| { act(u, "groupe", 3); act(u, "garder", 1) }),
        st("Ranger", 800, |u| u.show_tidy()),
        st("Ranger_ouvert", 600, |u| act(u, "voir", 3)),
        st("Ranger_vide", 600, |u| { u.s.borrow_mut().plan = Some(Plan { protected: 19, ..Default::default() }); u.show_tidy() }),
        st("Historique", 700, |u| u.show_history("")),
        st("Reglages", 800, |u| u.show_settings()),
        st("Reglages_bas", 900, |u| u.app.global::<crate::Wheel>().invoke_push(0, -600.0)),
        st("Attente", 1500, |u| u.message(0, "Analyse de votre ordinateur", "Lecture de tout le disque. Comptez environ une minute…", "Arrêter", false, Default::default(), true)),
        st("Main_autre_theme", 1800, |u| { u.show_home(); let t = u.app.global::<Theme>(); t.invoke_use(!t.get_dark()) }),
        // Vraies actions, sur de petits fichiers créés ici.
        st("Resultat_reel", 1800, move |u| {
            let f = made(&d2, r"cache\a.bin");
            { let mut a = sample(); a.clean = vec![Group { rule: Rule::Caches, units: vec![Unit { root: parent(&f).unwrap().into(), files: vec![now(&f).unwrap()], keep_root: true, ..Default::default() }] }]; u.set_analysis(a); }
            u.show_confirm();
            act(u, "nettoyer", 0);
            let l = l1.clone();
            Timer::single_shot(Duration::from_millis(1500), move || l(format!("cache effacé : {}", !is_file(&f))));
        }),
        st("Doublons_reel", 1800, move |u| {
            let (a, b) = (made(&d3, "Original.pdf"), made(&d3, "Copie.pdf"));
            u.set_copies(Scan { unreadable: 0, groups: vec![CopyGroup { size: 300_000, keep: 0, keep_all: false, copies: [&a, &b].map(|p| Copy { path: p.clone(), written: 0, protected: None }).into() }] }, 0);
            u.remove_copies();
            let l = l2.clone();
            Timer::single_shot(Duration::from_millis(1500), move || l(format!("copie à la Corbeille : {}, original gardé : {}", !is_file(&b), is_file(&a))));
        }),
        st("Historique_reel", 1800, move |u| { u.past(0); let (l, f) = (l3.clone(), join(&d4, r"essai\Copie.pdf")); Timer::single_shot(Duration::from_millis(1500), move || l(format!("copie restaurée : {}", is_file(&f)))) }),
        st("Range_reel", 1800, move |u| {
            let f = made(&d5, "chanson.mp3");
            let to = join(parent(&f).unwrap(), "Morceaux");
            u.s.borrow_mut().plan = Some(Plan { groups: vec![TidyGroup { label: "1 musique".into(), to: to.clone(), files: vec![now(&f).unwrap()], on: true }], ..Default::default() });
            u.run_tidy();
            let l = l4.clone();
            Timer::single_shot(Duration::from_millis(1000), move || l(format!("rangé : {}", !is_file(&f) && is_file(&join(&to, "chanson.mp3")))));
        }),
        st("Annule_reel", 1500, |u| act(u, "second", 0)),
        st("", 10, move |_| log(format!("rangement annulé : {}", is_file(&join(&dir, r"essai\chanson.mp3"))))),
    ];
    let d = normalize(&args[1]);
    play(u.clone(), d, steps.into_iter());
    true
}
