//! Les écrans : ce qu'ils montrent, et ce que fait chaque bouton. Le dessin est dans `ui/*.slint`.
use crate::engine::dit;
use crate::dire;
use crate::{App, Lang, AskRow, Box as Crate, CleanRow, CopyRow, Exemplar, File, Folder, Group, Past, Row, Rule as RuleRow, Theme, TidyRow, View, Wheel, frame, hwnd, shell};
use crate::engine::{Outcome, Progress, Stop, analyze::{self, Analysis, Verdict}, bin, clean::{self, Rule}, disk::{self, Exclusions, Places, name, parent, same}, dup::{self, CopyGroup, Scan}, fmt, index::Keeper, store::{History, Settings, TidyRule}, tidy::{self, Plan}};
use chrono::Local;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, VecModel};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::{Duration, Instant}};

pub const HOME: i32 = 0;
const CLEAN: i32 = 1;
const COPIES: i32 = 2;
const TIDY: i32 = 3;
const HISTORY: i32 = 4;
pub const SETTINGS: i32 = 5;

/// Les écrans, dans l'ordre de `View.screen`.
pub mod screen { pub const HOME: i32 = 0; pub const MESSAGE: i32 = 1; pub const WELCOME: i32 = 2; pub const BIG: i32 = 3; pub const CLEAN: i32 = 4; pub const CONFIRM: i32 = 5; pub const OUTCOME: i32 = 6; pub const COPIES: i32 = 7; pub const TIDY: i32 = 8; pub const HISTORY: i32 = 9; pub const SETTINGS: i32 = 10; }

/// Ce que fait un bouton dont le rôle change d'un écran à l'autre.
#[derive(Clone, Default)]
pub enum Then { #[default] Nothing, Halt(i32), Go(i32), SearchAgain, TidyAgain, Undo(String) }

#[derive(Default)]
pub struct State {
    pub data: String,
    pub places: Places,
    pub settings: Settings,
    pub history: Option<History>,
    pub analysis: Option<Arc<Analysis>>,
    pub copies: Option<Scan>,
    pub plan: Option<Plan>,
    reading: Option<Arc<Stop>>,
    rescan: Option<Arc<Stop>>,
    pub writing: bool,
    checked: Vec<(Rule, bool)>,
    warned: HashMap<&'static str, String>,
    chosen: Vec<clean::Group>,
    seen: Option<*const Analysis>,
    group: usize,
    shown: usize,
    confirm: bool,
    before: Option<(usize, usize, Instant)>,
    open: Vec<bool>,
    button: Then,
    first: Then,
    second: Then,
    slots: Vec<(String, bool)>,
    turn: usize,
}

/// Les listes affichées. Elles restent en place : seules les lignes qui changent sont redessinées.
#[derive(Default)]
struct Lists {
    boxes: Rc<VecModel<Crate>>, groups: Rc<VecModel<Group>>, folders: Rc<VecModel<Folder>>, shelf: Rc<VecModel<Folder>>, files: Rc<VecModel<File>>,
    cleans: Rc<VecModel<CleanRow>>, rest: Rc<VecModel<Crate>>, copies: Rc<VecModel<CopyRow>>, exemplars: Rc<VecModel<Exemplar>>,
    tidies: Rc<VecModel<TidyRow>>, asks: Rc<VecModel<AskRow>>, pasts: Rc<VecModel<Past>>, rules: Rc<VecModel<RuleRow>>, pics: Rc<VecModel<Image>>,
}

pub struct Ui { pub app: App, pub s: RefCell<State>, l: Lists, pub keeper: Arc<Keeper> }

thread_local! { static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) }; }

pub fn ui() -> Option<Rc<Ui>> { UI.with(|u| u.borrow().clone()) }

/// Revient sur le fil de l'interface.
pub fn later(f: impl FnOnce(&Rc<Ui>) + Send + 'static) { let _ = slint::invoke_from_event_loop(move || if let Some(u) = ui() { f(&u) }); }

fn after(ms: u64, f: impl FnOnce(&Rc<Ui>) + 'static) { Timer::single_shot(Duration::from_millis(ms), move || if let Some(u) = ui() { f(&u) }); }

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }

fn sync<T: Clone + PartialEq + 'static>(m: &VecModel<T>, v: Vec<T>) {
    while m.row_count() > v.len() { m.remove(m.row_count() - 1); }
    for (i, x) in v.into_iter().enumerate() {
        match m.row_data(i) { None => m.push(x), Some(old) if old != x => m.set_row_data(i, x), _ => {} }
    }
}

fn lower(s: &str) -> String { let mut c = s.chars(); c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect()) }
fn mega(bytes: u64) -> f32 { (bytes as f64 / 1_048_576.0) as f32 }
fn short(folder: &str) -> &str { match name(folder) { "" => folder, n => n } }
fn many(n: usize, one: &str, more: &str) -> String { fmt::count(n, one, more) }
fn kind(v: Verdict) -> i32 { match v { Verdict::Clean => 0, Verdict::Decide => 1, Verdict::Keep => 2, Verdict::Unread => 3 } }

/// Les raisons d'un refus, sans répétition.
fn reasons(all: &[crate::engine::Skipped]) -> String {
    let mut r: Vec<String> = vec![];
    for s in all { let l = lower(&s.reason); if !r.contains(&l) { r.push(l) } }
    r.truncate(3);
    r.join(", ")
}

impl Ui {
    pub fn start(app: App, data: String, places: Places) -> Rc<Ui> {
        let (settings, history) = (Settings::load(&data), History::new(&data));
        let u = Rc::new(Ui { app, l: Lists::default(), keeper: Arc::new(Keeper::new(&data)), s: RefCell::new(State { data, places, settings, history: Some(history), shown: 100, ..Default::default() }) });
        let (v, l) = (u.view(), &u.l);
        v.set_boxes(l.boxes.clone().into());
        v.set_groups(l.groups.clone().into());
        v.set_folders(l.folders.clone().into());
        v.set_shelf(l.shelf.clone().into());
        v.set_files(l.files.clone().into());
        v.set_cleans(l.cleans.clone().into());
        v.set_rest_boxes(l.rest.clone().into());
        v.set_copies(l.copies.clone().into());
        v.set_exemplars(l.exemplars.clone().into());
        v.set_tidies(l.tidies.clone().into());
        v.set_asks(l.asks.clone().into());
        v.set_pasts(l.pasts.clone().into());
        v.set_rules(l.rules.clone().into());
        v.set_pics(l.pics.clone().into());
        v.on_size(|_, m| fmt::size((m.max(0.0) as f64 * 1_048_576.0) as u64).into());
        // Un bouton peut faire disparaître l'écran qui le porte : l'action part juste après.
        v.on_act(|what, i| after(0, move |u| u.act(&what, i.max(0) as usize)));
        v.on_want(|slot| if let Some(u) = ui() { u.want(slot as usize) });
        UI.with(|c| *c.borrow_mut() = Some(u.clone()));
        u.apply_theme();
        u.apply_language();
        u
    }

    pub fn view(&self) -> View<'_> { self.app.global::<View>() }
    pub fn owner(&self) -> shell::Owner { shell::Owner(hwnd(&self.app).map_or(0, |h| h.0 as isize)) }
    pub fn exclusions(&self) -> Exclusions { Exclusions::new(&self.s.borrow().settings.excluded) }
    fn places(&self) -> Places { self.s.borrow().places.clone() }
    fn save_settings(&self) { let s = self.s.borrow(); s.settings.save(&s.data); }

    pub fn apply_theme(&self) {
        let dark = match self.s.borrow().settings.theme.as_str() { "sombre" => true, "clair" => false, _ => frame::windows_is_dark() };
        self.app.global::<Theme>().invoke_use(dark);
        if let Some(w) = hwnd(&self.app) { frame::dark(w, dark) }
    }

    pub fn apply_language(&self) {
        let en = match self.s.borrow().settings.language.as_str() { "fr" => false, "en" => true, _ => !crate::engine::windows_is_french() };
        crate::engine::speak(en);
        self.app.global::<Lang>().set_en(en);
        self.label();
    }

    fn label(&self) {
        let n = self.s.borrow().settings.excluded.len();
        self.view().set_excluded_label(if n == 0 { dit("Dossiers exclus", "Excluded folders").into() } else { many(n, dit("dossier exclu", "excluded folder"), dit("dossiers exclus", "excluded folders")).into() });
    }

    // ---- Changer d'écran ----

    fn show(&self, screen: i32, tab: i32) {
        let v = self.view();
        if v.get_tab() != tab { self.clear_pics() }
        if v.get_screen() != screen || screen == screen::MESSAGE {
            let w = self.app.global::<Wheel>();
            w.invoke_halt();
            w.set_y0(0.0);
            w.set_y1(0.0);
            w.set_split(100_000.0);
            v.set_screen(screen);
            self.app.invoke_refocus();
        }
        v.set_tab(tab);
    }

    fn hero(&self, title: impl Into<SharedString>, sub: impl Into<SharedString>, big: impl Into<SharedString>, label: impl Into<SharedString>) {
        let v = self.view();
        v.set_title(title.into());
        v.set_sub(sub.into());
        v.set_big(big.into());
        v.set_label(label.into());
        v.set_link("".into());
    }

    pub fn message(&self, tab: i32, title: &str, sub: &str, button: &str, primary: bool, then: Then, waiting: bool) {
        let v = self.view();
        self.hero(title, sub, "", "");
        v.set_button(button.into());
        v.set_button_primary(primary);
        v.set_waiting(waiting);
        self.s.borrow_mut().button = then;
        self.show(screen::MESSAGE, tab);
    }

    pub fn go(self: &Rc<Self>, tab: i32) {
        if self.s.borrow().writing { return }
        if let Some(r) = self.s.borrow_mut().reading.take() { r.ask() }
        let (analysis, copies, plan) = { let s = self.s.borrow(); (s.analysis.as_ref().map(|a| a.fresh), s.copies.is_some(), s.plan.is_some()) };
        match tab {
            HOME => match analysis {
                None => self.analyze(HOME),
                Some(fresh) => {
                    self.show_home();
                    // La relecture a pu être arrêtée en passant par un autre écran : elle reprend où elle en était.
                    if !fresh && self.s.borrow().rescan.as_ref().is_none_or(|r| r.asked()) { self.rescan() }
                }
            },
            CLEAN => if analysis == Some(true) { self.show_clean() } else { self.analyze(CLEAN) },
            COPIES => if copies { self.show_copies() } else { self.find_copies() },
            TIDY => if plan { self.show_tidy() } else {
                let (at, ex, set, keeper) = (self.places(), self.exclusions(), self.s.borrow().settings.clone(), self.keeper.clone());
                self.read(TIDY, dit("Recherche des fichiers isolés", "Looking for loose files"), move |p, stop| keeper.read(&ex, |e| tidy::plan(&at, e, &set, p, stop), stop), |u, plan| {
                    { let mut s = u.s.borrow_mut(); s.open = vec![]; s.plan = Some(plan); }
                    u.show_tidy();
                });
            },
            HISTORY => self.show_history(""),
            _ => self.show_settings(),
        }
    }

    /// Les fichiers ont changé : tout sera relu.
    fn forget(&self) {
        let mut s = self.s.borrow_mut();
        if let Some(r) = s.rescan.take() { r.ask() }
        (s.analysis, s.copies, s.plan) = (None, None, None);
    }

    fn act(self: &Rc<Self>, what: &str, i: usize) {
        if self.s.borrow().writing { return }
        let then = match what { "bouton" => self.s.borrow().button.clone(), "premier" => self.s.borrow().first.clone(), "second" => self.s.borrow().second.clone(), _ => Then::Nothing };
        match then {
            Then::Nothing => {}
            Then::Halt(tab) => {
                if let Some(r) = self.s.borrow_mut().reading.take() { r.ask() }
                self.message(tab, dit("Analyse arrêtée", "Scan stopped"), dit("Rien n’a été modifié.", "Nothing was changed."), dit("Reprendre", "Resume"), true, Then::Go(tab), false);
            }
            Then::Go(tab) => self.go(tab),
            Then::SearchAgain => { self.s.borrow_mut().copies = None; self.go(COPIES) }
            Then::TidyAgain => { self.s.borrow_mut().plan = None; self.go(TIDY) }
            Then::Undo(id) => self.undo(&id),
        }
        match what {
            "aller" => self.go(i as i32),
            "lien" => { self.s.borrow_mut().analysis = None; self.go(HOME) }
            "gros" => self.show_big(),
            "ouvrir-gros" => self.open(self.s.borrow().analysis.as_ref().and_then(|a| Some(a.big.get(i)?.path.clone()))),
            "dossier" => if let Some(f) = self.s.borrow().analysis.as_ref().and_then(|a| a.big.get(i)) { shell::reveal(&f.path) },
            "ajouter" => shell::pick(self.owner(), dit("Choisir les dossiers à exclure", "Choose the folders to exclude"), true, |f| later(move |u| u.add_folders(f))),
            "retirer" => self.remove_folder(i),
            "analyser" => { self.s.borrow_mut().settings.welcomed = true; self.save_settings(); self.go(HOME) }
            "cocher" => { if let Some(c) = self.s.borrow_mut().checked.get_mut(i) { c.1 = !c.1 } self.fill_clean() }
            "tout" => { { let mut s = self.s.borrow_mut(); let to = !s.checked.iter().all(|c| c.1); s.checked.iter_mut().for_each(|c| c.1 = to); } self.fill_clean() }
            "verifier" => self.show_confirm(),
            "nettoyer" | "reessayer" => self.run_clean(),
            "groupe" => { { let mut s = self.s.borrow_mut(); s.group = i; s.confirm = false; } self.app.global::<Wheel>().invoke_set(1, 0.0); self.show_copies() }
            "ouvrir-groupe" => self.open(self.s.borrow().copies.as_ref().and_then(|c| c.groups.get(i)).map(|g| g.copies[g.keep].path.clone())),
            "suite" => { self.s.borrow_mut().shown += 100; self.show_copies() }
            "garder" => self.keep(i),
            "ouvrir-exemplaire" => self.open_copy(i),
            "tout-garder" => { { let mut s = self.s.borrow_mut(); let n = s.group; s.confirm = false; if let Some(g) = s.copies.as_mut().and_then(|c| c.groups.get_mut(n)) { g.keep_all = !g.keep_all } } self.show_copies() }
            "copies" => { self.s.borrow_mut().confirm = true; self.show_copies() }
            "copies-non" => { self.s.borrow_mut().confirm = false; self.show_copies() }
            "copies-oui" => self.remove_copies(),
            "groupe-ranger" => { if let Some(g) = self.s.borrow_mut().plan.as_mut().and_then(|p| p.groups.get_mut(i)) { g.on = !g.on } self.show_tidy() }
            "voir" => { if let Some(o) = self.s.borrow_mut().open.get_mut(i) { *o = !*o } self.show_tidy() }
            "ouvrir-ranger" => self.open(self.s.borrow().plan.as_ref().and_then(|p| Some(p.groups.get(i / 1000)?.files.get(i % 1000)?.path.clone()))),
            "ouvrir-ask" => self.open(self.s.borrow().plan.as_ref().and_then(|p| Some(p.asks.get(i)?.file.path.clone()))),
            "choix" => self.choose(i / 100, i % 100),
            "toujours" => { if let Some(a) = self.s.borrow_mut().plan.as_mut().and_then(|p| p.asks.get_mut(i)) { a.always = !a.always } self.show_tidy() }
            "ranger" => self.run_tidy(),
            "passe" => self.past(i),
            "theme" => { self.s.borrow_mut().settings.theme = ["windows", "clair", "sombre"][i.min(2)].into(); self.save_settings(); self.view().set_theme(i as i32); self.apply_theme() }
            "langue" => {
                { let mut s = self.s.borrow_mut(); s.settings.language = ["windows", "fr", "en"][i.min(2)].into(); (s.analysis, s.copies, s.plan) = (None, None, None); }
                self.save_settings();
                self.apply_language();
                self.show_settings();
            }
            "regle" => self.toggle_rule(i),
            "regle-retirer" => { { let mut s = self.s.borrow_mut(); if i < s.settings.tidy_rules.len() { s.settings.tidy_rules.remove(i); } s.plan = None; } self.save_settings(); self.show_settings() }
            "proteger" => { { let mut s = self.s.borrow_mut(); s.settings.protect_projects = !s.settings.protect_projects; (s.copies, s.plan) = (None, None); } self.save_settings(); self.show_settings() }
            "altplus" => shell::site(),
            "index" => {
                self.forget();
                let k = self.keeper.clone();
                std::thread::spawn(move || { k.clear(); later(|u| u.go(HOME)) });
            }
            _ => {}
        }
    }

    fn open(&self, path: Option<String>) { if let Some(p) = path { shell::open(self.owner(), p) } }

    // ---- Travail en arrière-plan ----

    /// Lecture, avec un écran d'attente et un bouton pour arrêter.
    fn read<T: Send + 'static>(self: &Rc<Self>, tab: i32, title: &str, work: impl FnOnce(Progress, &Stop) -> Option<T> + Send + 'static, done: impl FnOnce(&Rc<Ui>, T) + Send + 'static) {
        let stop = Arc::new(Stop::default());
        if let Some(r) = self.s.borrow_mut().reading.replace(stop.clone()) { r.ask() }
        self.message(tab, title, "", dit("Arrêter", "Stop"), false, Then::Halt(tab), true);
        std::thread::spawn(move || {
            let tell = |t: &str| { let (t, stop) = (format!("{t}…"), stop.clone()); later(move |u| if !stop.asked() { u.view().set_sub(t.into()) }) };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&tell, &stop)));
            later(move |u| {
                if stop.asked() { return }
                match r { Ok(Some(r)) => done(u, r), Ok(None) => {} Err(_) => u.trouble(tab) }
            });
        });
    }

    /// Action qui touche aux fichiers : la fenêtre ne peut pas se fermer au milieu.
    fn write<T: Send + 'static>(self: &Rc<Self>, tab: i32, title: &str, work: impl FnOnce(Progress) -> T + Send + 'static, done: impl FnOnce(&Rc<Ui>, T) + Send + 'static) {
        self.s.borrow_mut().writing = true;
        self.clear_pics();
        self.message(tab, title, "", "", false, Then::Nothing, true);
        shell::sta(move || {
            shell::release_thumbs();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&|t: &str| { let t = format!("{t}…"); later(move |u| u.view().set_sub(t.into())) })));
            later(move |u| {
                u.s.borrow_mut().writing = false;
                u.forget();
                match r { Ok(r) => done(u, r), Err(_) => u.trouble(tab) }
            });
        });
    }

    fn trouble(&self, tab: i32) {
        // L'historique sur le disque fait foi : il a été écrit au fur et à mesure.
        { let mut s = self.s.borrow_mut(); s.history = Some(History::new(&s.data)); }
        self.message(tab, dit("Rango a rencontré un problème", "Rango ran into a problem"), dit("L’action en cours s’est arrêtée. Ce qui était déjà fait est noté.", "The current action stopped. What was already done is recorded."), dit("Revenir à la vue d’ensemble", "Back to overview"), true, Then::Go(HOME), false);
    }

    /// Relit ce qui a changé. Si trop de temps a passé, la vue d'ensemble montre d'abord les derniers chiffres connus
    /// pendant que le disque est relu ; Nettoyer, lui, attend toujours des chiffres à jour.
    fn analyze(self: &Rc<Self>, tab: i32) {
        let (at, ex, keeper) = (self.places(), self.exclusions(), self.keeper.clone());
        if let Some(r) = self.s.borrow_mut().rescan.take() { r.ask() }
        let ex2 = ex.clone();
        self.read(tab, dit("Analyse de votre ordinateur", "Scanning your computer"), move |p, stop| {
            let r = keeper.analyze(&at.drive, &ex, tab == HOME, |e, all| {
                p(if all { dit("Lecture de tout le disque. Comptez environ une minute", "Reading the whole disk. This takes about a minute") } else { dit("Mise à jour depuis la dernière fois", "Catching up since last time") });
                analyze::run(&at, e, at.space(), &|_| {}, stop)
            }, stop)?;
            Some(Analysis { fresh: r.fresh, when: r.when, ..r.result })
        }, move |u, a| {
            let fresh = a.fresh;
            u.set_analysis(a);
            let n = u.s.borrow().settings.excluded.len();
            let mut s = u.s.borrow_mut();
            let h = s.history.as_mut().unwrap();
            if h.items.is_empty() { h.note("analyse", dit("Première analyse", "First scan"), &dire!("Rien n’a été modifié. {}", "Nothing was changed. {}", if n == 0 { dit("Aucun dossier exclu.", "No excluded folder.").into() } else { many(n, dit("dossier exclu.", "excluded folder."), dit("dossiers exclus.", "excluded folders.")) })) }
            drop(s);
            if fresh { u.save_index(ex2) }
            u.go(tab);
        });
    }

    fn save_index(&self, ex: Exclusions) { let k = self.keeper.clone(); std::thread::spawn(move || k.save(&ex)); }

    pub fn set_analysis(&self, a: Analysis) {
        let mut s = self.s.borrow_mut();
        s.checked = a.clean.iter().filter(|g| g.bytes() > 0).map(|g| (g.rule, g.rule.checked())).collect();
        s.warned.clear();
        s.analysis = Some(Arc::new(a));
    }

    fn rescan(self: &Rc<Self>) {
        let (at, ex, keeper, stop) = (self.places(), self.exclusions(), self.keeper.clone(), Arc::new(Stop::default()));
        self.s.borrow_mut().rescan = Some(stop.clone());
        std::thread::spawn(move || {
            let r = keeper.rebuild(&at.drive, &ex, |e| analyze::run(&at, e, at.space(), &|_| {}, &stop), &stop);
            later(move |u| {
                let Some(a) = r.filter(|_| !stop.asked()) else { return };
                u.set_analysis(a);
                u.save_index(ex);
                let mut s = u.s.borrow_mut();
                s.rescan = None;
                // Les chiffres se mettent à jour sur place, sans rejouer l'arrivée des boîtes.
                s.seen = s.analysis.as_ref().map(Arc::as_ptr);
                drop(s);
                if u.view().get_screen() == screen::HOME { u.show_home() }
            });
        });
    }

    // ---- Dossiers exclus ----

    pub fn dropped(self: &Rc<Self>, paths: Vec<String>) { if matches!(self.view().get_screen(), screen::WELCOME | screen::SETTINGS) { self.add_folders(paths) } }

    pub fn add_folders(self: &Rc<Self>, paths: Vec<String>) {
        if self.s.borrow().writing { return }
        let mut added = vec![];
        for p in paths.iter().filter(|p| std::path::Path::new(p).is_dir()).map(|p| disk::normalize(p)) {
            let mut s = self.s.borrow_mut();
            if !s.settings.excluded.iter().any(|e| same(e, &p)) { s.settings.excluded.push(p.clone()); added.push(p) }
        }
        if added.is_empty() { return }
        self.save_settings();
        // Ce qui a été lu avant ne vaut plus rien.
        self.forget();
        self.fill_folders(&added);
    }

    fn remove_folder(self: &Rc<Self>, i: usize) {
        let Some(f) = self.l.folders.row_data(i).filter(|f| !f.gone) else { return };
        // Retiré tout de suite dans les réglages ; l'écran suit après le mouvement.
        self.s.borrow_mut().settings.excluded.retain(|e| e != f.path.as_str());
        self.save_settings();
        self.forget();
        self.label();
        for m in [&self.l.folders, &self.l.shelf] {
            for j in 0..m.row_count() { if let Some(r) = m.row_data(j).filter(|r| r.path == f.path) { m.set_row_data(j, Folder { gone: true, ..r }) } }
        }
        after(if frame::animations_on() { 290 } else { 0 }, |u| u.fill_folders(&[]));
    }

    fn fill_folders(&self, added: &[String]) {
        let all = self.s.borrow().settings.excluded.clone();
        // Trois places sur l'étagère : au-delà, la dernière boîte compte les autres.
        let shelf = if all.len() <= 3 { all.clone() } else { vec![all[all.len() - 1].clone(), all[all.len() - 2].clone(), dire!("et {} autres", "and {} more", all.len() - 2)] };
        for (m, want) in [(&self.l.folders, all), (&self.l.shelf, shelf)] {
            for j in (0..m.row_count()).rev() { if m.row_data(j).is_some_and(|r| r.gone || !want.iter().any(|w| w == r.path.as_str())) { m.remove(j); } }
            for (i, w) in want.iter().enumerate() {
                let find = |i| m.row_data(i).is_some_and(|r| r.path == w.as_str());
                if find(i) { continue }
                let row = match (i..m.row_count()).find(|&j| find(j)) { Some(j) => m.remove(j), None => Folder { name: short(w).into(), path: w.into(), fresh: added.contains(w), gone: false } };
                m.insert(i, row);
            }
        }
        self.label();
    }

    pub fn show_welcome(&self) { self.fill_folders(&[]); self.show(screen::WELCOME, HOME) }

    // ---- Aperçus ----

    fn file(&self, path: &str, name: impl Into<SharedString>, note: impl Into<SharedString>, size: impl Into<SharedString>) -> File {
        let mut s = self.s.borrow_mut();
        let slot = s.slots.iter().position(|p| p.0 == path).unwrap_or_else(|| { s.slots.push((path.into(), false)); self.l.pics.push(Image::default()); s.slots.len() - 1 });
        let sort = match tidy::sort_of(path) { "musiques" => 1, "images" => 2, "videos" => 3, "installateurs" => 4, "archives" => 5, _ => 0 };
        File { name: name.into(), note: note.into(), size: size.into(), slot: slot as i32, sort }
    }

    fn want(&self, slot: usize) {
        let mut s = self.s.borrow_mut();
        let turn = s.turn;
        let Some(f) = s.slots.get_mut(slot).filter(|f| !f.1) else { return };
        f.1 = true;
        shell::thumb(f.0.clone(), move |p| later(move |u| if u.s.borrow().turn == turn && slot < u.l.pics.row_count() { u.l.pics.set_row_data(slot, Image::from_rgba8_premultiplied(p)) }));
    }

    fn clear_pics(&self) {
        let mut s = self.s.borrow_mut();
        s.turn += 1;
        s.slots.clear();
        self.l.pics.set_vec(vec![]);
        shell::forget_thumbs();
    }

    // ---- Vue d'ensemble ----

    pub fn show_home(self: &Rc<Self>) {
        let Some(a) = self.s.borrow().analysis.clone() else { return };
        let v = self.view();
        let sub = if !a.fresh { dire!("Chiffres de la dernière analyse ({}). Mise à jour en cours…", "Figures from the last scan ({}). Updating…", lower(&fmt::when(a.when))) } else {
            let ago = (Local::now() - a.when).num_minutes().max(0) as usize;
            dire!("Analyse terminée {}. L’analyse ne modifie rien.", "Scan finished {}. Scanning changes nothing.", if ago < 1 { dit("à l’instant", "just now").into() } else { dire!("il y a {}", "{} ago", many(ago, dit("minute", "minute"), dit("minutes", "minutes"))) })
        };
        let title = if a.clean_bytes() > 0 { dire!("{} peuvent partir sans toucher à vos fichiers", "{} can go without touching your files", fmt::size(a.clean_bytes())) } else { dit("Rien à nettoyer pour l’instant", "Nothing to clean for now").into() };
        self.hero(title, sub, fmt::size(a.free), dire!("libres sur {}", "free of {}", fmt::size(a.total)));
        if a.fresh { v.set_link(dit("Analyser à nouveau", "Scan again").into()) }

        let all = (a.boxes.iter().map(|b| b.bytes).sum::<u64>() + a.free).max(1) as f64;
        sync(&self.l.boxes, crates(&a.boxes.iter().collect::<Vec<_>>(), all));
        let rows = |r: Vec<(&str, u64)>| model(r.into_iter().map(|(n, b)| Row { name: n.into(), size: fmt::size(b).into() }).collect());
        let group = |name: &str, total, about: &str, kind, r| Group { name: name.into(), size: fmt::size(total).into(), about: about.into(), kind, rows: rows(r) };
        let clean: Vec<_> = a.clean.iter().filter(|g| g.bytes() > 0).map(|g| (g.rule.name(), g.bytes())).collect();
        v.set_most(clean.len().max(a.decide.len()).max(a.keep.len()).max(3) as i32);
        sync(&self.l.groups, vec![
            group(dit("À nettoyer", "To clean"), a.clean_bytes(), dit("Se recrée tout seul ou ne sert plus.", "Rebuilds itself or is no longer used."), 0, clean),
            group(dit("À vous de voir", "Up to you"), a.decide_bytes(), dit("Vos fichiers les plus lourds. Rango ne les coche jamais à votre place.", "Your largest files. Rango never ticks them for you."), 1, a.decide.clone()),
            group(dit("À garder", "To keep"), a.keep_bytes(), dit("Utilisé par Windows, vos applications ou vos souvenirs.", "Used by Windows, your apps or your memories."), 2, a.keep.clone()),
        ]);
        v.set_unread(dire!("{} n’ont pas été analysés\u{a0}: vos dossiers exclus et les fichiers protégés par Windows.", "{} not read: your excluded folders and the files Windows protects.", fmt::size(a.unread_bytes())).into());
        // Après une analyse, les boîtes arrivent une à une sur l'étagère.
        let new = self.s.borrow_mut().seen.replace(Arc::as_ptr(&a)) != Some(Arc::as_ptr(&a));
        if new { v.set_up(false); after(60, |u| u.view().set_up(true)) }
        self.show(screen::HOME, HOME);
    }

    pub fn show_big(&self) {
        let Some(a) = self.s.borrow().analysis.clone() else { return };
        let n = a.big.len();
        self.hero(if n == 0 { dit("Aucun fichier de plus de 100 Mo", "No file over 100 MB") } else { dit("Vos fichiers les plus lourds", "Your largest files") }, dit("Double-cliquez pour ouvrir un fichier. Rango ne les supprime pas\u{a0}: à vous de voir.", "Double-click a file to open it. Rango does not delete these: it is up to you."), fmt::size(a.big.iter().map(|f| f.size).sum()), many(n, dit("fichier", "file"), dit("fichiers", "files")));
        sync(&self.l.files, a.big.iter().map(|f| self.file(&f.path, name(&f.path), parent(&f.path).unwrap_or(""), fmt::size(f.size))).collect());
        self.show(screen::BIG, HOME);
    }

    // ---- Nettoyer ----

    pub fn show_clean(self: &Rc<Self>) {
        let Some(a) = self.s.borrow().analysis.clone() else { return };
        self.hero(dit("Choisissez ce qui part", "Choose what goes"), dit("L’étagère montre la place que vous aurez après.", "The shelf shows the room you will have afterwards."), "", dit("libres après nettoyage", "free after cleaning"));
        self.fill_clean();
        self.show(screen::CLEAN, CLEAN);
        // Qui se sert de ces fichiers en ce moment ? Vérifié à part, pour ne pas retenir l'écran.
        std::thread::spawn(move || {
            let mut warned = HashMap::new();
            for g in a.clean.iter().filter(|g| g.rule != Rule::Temp) {
                let mut apps: Vec<String> = vec![];
                for u in &g.units { if let Some(x) = clean::in_use_by(u) && !apps.contains(&x) { apps.push(x) } }
                if !apps.is_empty() { warned.insert(g.rule.name(), dire!("Fermez {}{} avant de nettoyer", "Close {}{} before cleaning", apps[..apps.len().min(3)].join(", "), if apps.len() > 3 { "…" } else { "" })); }
            }
            later(move |u| {
                if u.s.borrow().analysis.as_ref().is_none_or(|b| !Arc::ptr_eq(&a, b)) { return }
                u.s.borrow_mut().warned = warned;
                if u.view().get_screen() == screen::CLEAN { u.fill_clean() }
            });
        });
    }

    fn fill_clean(&self) {
        let s = self.s.borrow();
        let Some(a) = &s.analysis else { return };
        let v = self.view();
        let rows: Vec<_> = s.checked.iter().filter_map(|c| Some((a.clean.iter().find(|g| g.rule == c.0)?, c.1))).collect();
        let chosen: u64 = rows.iter().filter(|r| r.1).map(|r| r.0.bytes()).sum();
        sync(&self.l.cleans, rows.iter().map(|(g, on)| clean_row(g, *on, s.warned.get(g.rule.name()).map_or("", |w| w))).collect());
        let boxes: Vec<_> = a.boxes.iter().filter(|b| b.verdict != Verdict::Clean).collect();
        let all = (boxes.iter().map(|b| b.bytes).sum::<u64>() + a.clean_bytes() + a.free).max(1) as f64;
        sync(&self.l.rest, crates(&boxes, all));
        v.set_stay(((a.clean_bytes() - chosen) as f64 / all) as f32);
        v.set_room(((a.free + chosen) as f64 / all) as f32);
        v.set_free_after(mega(a.free + chosen));
        v.set_go_text(if chosen > 0 { dire!("Vérifier avant de nettoyer {}", "Review before cleaning {}", fmt::size(chosen)).into() } else { dit("Rien n’est coché", "Nothing is ticked").into() });
        v.set_go_on(chosen > 0);
        v.set_all_text(if s.checked.iter().all(|c| c.1) { dit("Tout décocher", "Untick all") } else { dit("Tout cocher", "Tick all") }.into());
        v.set_foot(dit("Les caches, rendus et fichiers temporaires sont effacés directement. Les restes d’installation passent par la Corbeille.", "Caches, renders and temporary files are erased directly. Installer leftovers go to the Recycle Bin.").into());
    }

    pub fn show_confirm(&self) {
        let (chosen, free) = {
            let s = self.s.borrow();
            let Some(a) = &s.analysis else { return };
            (a.clean.iter().filter(|g| s.checked.iter().any(|c| c.0 == g.rule && c.1)).cloned().collect::<Vec<_>>(), a.free)
        };
        let total: u64 = chosen.iter().map(|g| g.bytes()).sum();
        let binned: u64 = chosen.iter().filter(|g| !g.rule.permanent()).map(|g| g.bytes()).sum();
        if total == 0 { return }
        let v = self.view();
        self.hero(dire!("Nettoyer {}\u{a0}?", "Clean {}?", fmt::size(total)), dit("Vérifiez une dernière fois. Vos dossiers exclus ne sont pas concernés.", "Check one last time. Your excluded folders are not affected."), fmt::size(free + total), dit("libres après", "free afterwards"));
        sync(&self.l.cleans, chosen.iter().map(|g| clean_row(g, true, "")).collect());
        v.set_note(if binned > 0 { dire!("Les {} mis à la Corbeille ne seront libérés qu’une fois celle-ci vidée.", "The {} sent to the Recycle Bin will only be freed once you empty it.", fmt::size(binned)).into() } else { "".into() });
        v.set_first(dire!("Nettoyer {}", "Clean {}", fmt::size(total)).into());
        self.s.borrow_mut().chosen = chosen;
        self.show(screen::CONFIRM, CLEAN);
    }

    pub fn run_clean(self: &Rc<Self>) {
        let (chosen, ex, mut history) = { let s = self.s.borrow(); (s.chosen.clone(), self.exclusions(), s.history.clone().unwrap()) };
        if chosen.is_empty() { return }
        self.write(CLEAN, dit("Nettoyage en cours", "Cleaning"), move |p| { let r = clean::clean(&chosen, &ex, &mut history, p, &bin::RecycleBin); (r, history) }, |u, (r, history)| {
            u.s.borrow_mut().history = Some(history);
            let (total, free) = u.places().space();
            u.show_result(&r, free, total);
        });
    }

    pub fn show_result(&self, r: &Outcome, free: u64, total: u64) {
        let v = self.view();
        let left = !r.skipped.is_empty();
        let count = r.freed > 0;
        self.hero(if r.files > 0 { dire!("{} récupérés", "{} freed", fmt::size(r.freed)) } else { dit("Rien de plus à récupérer", "Nothing more to free").into() }, if left { dit("Une partie est restée en place, le reste est nettoyé.", "Some items stayed in place, the rest is clean.") } else { dit("Tout est nettoyé.", "Everything is clean.") },
            if count { String::new() } else { fmt::size(free) }, dire!("libres sur {}", "free of {}", fmt::size(total)));
        v.set_count_from(if count { mega(free.saturating_sub(r.freed)) } else { 0.0 });
        v.set_count_to(if count { mega(free) } else { 0.0 });
        let mut why: Vec<(&str, u64)> = vec![];
        for s in &r.skipped { match why.iter_mut().find(|w| w.0 == s.reason) { Some(w) => w.1 += s.bytes, None => why.push((&s.reason, s.bytes)) } }
        why.sort_by_key(|w| std::cmp::Reverse(w.1));
        let why: Vec<String> = why.iter().take(3).map(|w| format!("{}.", w.0)).collect();
        v.set_warn_title(if left { dire!("{} sont restés en place", "{} stayed in place", fmt::size(r.skipped_bytes())).into() } else { "".into() });
        v.set_warn(dire!("{} Fermez vos applications, puis réessayez.", "{} Close your apps, then try again.", why.join(" ")).into());
        self.end(if r.recycled > 0 { dire!("{} attendent dans la Corbeille. Videz-la pour les récupérer aussi.", "{} are waiting in the Recycle Bin. Empty it to free them too.", fmt::size(r.recycled)) } else { String::new() }, (dit("Passer aux doublons", "Go to duplicates"), Then::Go(COPIES)), (dit("Voir le détail", "See details"), Then::Go(HISTORY)));
        self.show(screen::OUTCOME, CLEAN);
    }

    /// La phrase et les deux boutons d'un bilan.
    fn end(&self, note: String, first: (&str, Then), second: (&str, Then)) {
        let v = self.view();
        v.set_note(note.into());
        v.set_first(first.0.into());
        v.set_second(second.0.into());
        let mut s = self.s.borrow_mut();
        (s.first, s.second) = (first.1, second.1);
    }

    // ---- Doublons ----

    fn find_copies(self: &Rc<Self>) {
        let (at, ex, protect, keeper) = (self.places(), self.exclusions(), self.s.borrow().settings.protect_projects, self.keeper.clone());
        self.read(COPIES, dit("Recherche des doublons", "Looking for duplicates"), move |p, stop| keeper.read(&ex, |e| dup::find(&at, e, protect, p, stop), stop), |u, c| { u.set_copies(c, 0); u.show_copies() });
    }

    pub fn set_copies(&self, c: Scan, group: usize) { let mut s = self.s.borrow_mut(); s.copies = Some(c); (s.group, s.shown, s.confirm, s.before) = (group, 100, false, None); }

    pub fn show_copies(&self) {
        let empty = self.s.borrow().copies.as_ref().is_none_or(|c| c.groups.is_empty());
        if empty { return self.message(COPIES, dit("Aucun doublon à supprimer", "No duplicate to remove"), dit("Vos dossiers personnels ne contiennent pas de copie identique de plus de 100 Ko.", "Your personal folders hold no identical copy over 100 KB."), dit("Chercher à nouveau", "Search again"), false, Then::SearchAgain, false) }
        if self.view().get_tab() != COPIES { self.clear_pics() }
        let (groups, current, at, shown, all, confirm, unreadable, protect) = {
            let mut s = self.s.borrow_mut();
            let c = s.copies.as_ref().unwrap();
            let groups: Vec<CopyGroup> = c.groups.iter().take(s.shown).cloned().collect();
            let (all, unreadable) = (c.groups.len(), c.unreadable);
            s.group = s.group.min(groups.len() - 1);
            (groups, s.group, s.places.clone(), s.shown, all, s.confirm, unreadable, s.settings.protect_projects)
        };
        let v = self.view();
        let copies: usize = groups.iter().map(|g| g.leaving().count()).sum();
        let gain: u64 = groups.iter().map(CopyGroup::gain).sum();
        self.hero(dit("Gardez un exemplaire, libérez le reste", "Keep one copy, free the rest"), dit("Ces copies sont strictement identiques, comparées octet par octet.", "These copies are strictly identical, compared byte by byte."), fmt::size(gain), dit("à récupérer", "to free"));
        sync(&self.l.copies, groups.iter().enumerate().map(|(i, g)| CopyRow {
            file: self.file(&g.copies[g.keep].path, g.name(), many(g.copies.len(), dit("exemplaire", "copy"), dit("exemplaires", "copies")), if g.keep_all { dit("Tout gardé", "All kept").into() } else { fmt::size(g.gain()) }), on: i == current,
        }).collect());
        v.set_more(if all > shown { dire!("Afficher la suite ({})", "Show more ({})", all - shown).into() } else { "".into() });
        let g = &groups[current];
        sync(&self.l.exemplars, g.copies.iter().enumerate().map(|(i, c)| Exemplar { file: self.file(&c.path, at.label(&c.path), c.protected.clone().unwrap_or_default(), ""), on: i == g.keep, stays: i == g.keep || c.protected.is_some() || g.keep_all }).collect());
        v.set_copy_name(g.name().into());
        v.set_keep_all(g.keep_all);
        v.set_confirm(confirm);
        v.set_go_text(if copies > 0 { dit("Mettre les copies à la Corbeille", "Move the copies to the Recycle Bin") } else { dit("Rien ne part", "Nothing goes") }.into());
        v.set_go_on(copies > 0);
        v.set_foot(if confirm { dire!("{} à la Corbeille, soit {}. Un exemplaire de chaque fichier reste.", "{} to the Recycle Bin, {} in all. One copy of each file stays.", many(copies, dit("copie va", "copy goes"), dit("copies vont", "copies go")), fmt::size(gain)) }
            else if !protect { dit("La protection des montages est coupée dans les réglages.", "Video project protection is turned off in the settings.").into() }
            else if unreadable > 0 { dire!("{}\u{a0}: vérifiez leurs fichiers avant de continuer.", "{}: check their files before you go on.", many(unreadable, dit("projet vidéo n’a pas pu être lu", "video project could not be read"), dit("projets vidéo n’ont pas pu être lus", "video projects could not be read"))) }
            else { dit("Les copies liées à un montage ou à votre fond d’écran restent en place.", "Copies used by a video project or as your wallpaper stay in place.").into() }.into());
        self.show(screen::COPIES, COPIES);
    }

    fn keep(&self, i: usize) {
        {
            let mut s = self.s.borrow_mut();
            let n = s.group;
            let Some(g) = s.copies.as_mut().and_then(|c| c.groups.get_mut(n)).filter(|g| i < g.copies.len() && g.keep != i) else { return };
            let old = std::mem::replace(&mut g.keep, i);
            s.before = Some((n, old, Instant::now()));
            s.confirm = false;
        }
        self.show_copies();
    }

    /// Un double-clic ouvre le fichier : son premier clic ne doit pas changer l'exemplaire gardé.
    fn open_copy(&self, i: usize) {
        let path = {
            let mut s = self.s.borrow_mut();
            let (n, before) = (s.group, s.before.take());
            let Some(g) = s.copies.as_mut().and_then(|c| c.groups.get_mut(n)) else { return };
            if let Some((b, old, t)) = before && b == n && t.elapsed() < Duration::from_secs(1) { g.keep = old }
            g.copies.get(i).map(|c| c.path.clone())
        };
        self.show_copies();
        self.open(path);
    }

    pub fn remove_copies(self: &Rc<Self>) {
        let (groups, ex, mut history) = {
            let s = self.s.borrow();
            let Some(c) = &s.copies else { return };
            (c.groups.iter().take(s.shown).cloned().collect::<Vec<_>>(), self.exclusions(), s.history.clone().unwrap())
        };
        self.write(COPIES, dit("Les copies partent à la Corbeille", "Moving the copies to the Recycle Bin"), move |p| { let r = dup::remove(&groups, &ex, &mut history, p, &bin::RecycleBin); (r, history) }, |u, (r, history)| {
            u.s.borrow_mut().history = Some(history);
            u.hero(if r.files > 0 { dire!("{} à la Corbeille", "{} in the Recycle Bin", many(r.files, dit("copie", "copy"), dit("copies", "copies"))) } else { dit("Rien n’a bougé", "Nothing moved").into() }, dit("Vous pouvez tout restaurer depuis l’historique, tant que la Corbeille n’est pas vidée.", "You can restore everything from the history, as long as the Recycle Bin is not emptied."), fmt::size(r.recycled), dit("à récupérer en la vidant", "to free by emptying it"));
            u.plain_end();
            let n = r.skipped.len();
            u.end(if n > 0 { dire!("{} en place\u{a0}: {}.", "{} in place: {}.", many(n, dit("copie est restée", "copy stayed"), dit("copies sont restées", "copies stayed")), reasons(&r.skipped)) } else { String::new() }, (dit("Voir l’historique", "See history"), Then::Go(HISTORY)), (dit("Revenir à la vue d’ensemble", "Back to overview"), Then::Go(HOME)));
            u.show(screen::OUTCOME, COPIES);
        });
    }

    fn plain_end(&self) { let v = self.view(); v.set_count_from(0.0); v.set_count_to(0.0); v.set_warn_title("".into()) }

    // ---- Ranger ----

    pub fn show_tidy(&self) {
        let Some(p) = self.s.borrow().plan.clone() else { return };
        let at = self.places();
        if p.groups.is_empty() && p.asks.is_empty() {
            let sub = if p.protected > 0 { dire!("{} en place.", "{} in place.", many(p.protected, dit("fichier isolé sert à vos montages ou de fond d’écran\u{a0}: il reste", "loose file is used by your video projects or as wallpaper: it stays"), dit("fichiers isolés servent à vos montages ou de fond d’écran\u{a0}: ils restent", "loose files are used by your video projects or as wallpaper: they stay"))) } else { dit("Aucun fichier isolé dans Téléchargements ni sur le Bureau.", "No loose file in Downloads or on the Desktop.").into() };
            return self.message(TIDY, dit("Tout est à sa place", "Everything is in its place"), &sub, dit("Vérifier à nouveau", "Check again"), false, Then::TidyAgain, false);
        }
        if self.view().get_tab() != TIDY { self.clear_pics() }
        let open = { let mut s = self.s.borrow_mut(); s.open.resize(p.groups.len(), false); s.open.clone() };
        let v = self.view();
        let n = p.groups.iter().filter(|g| g.on).map(|g| g.files.len()).sum::<usize>() + p.asks.iter().filter(|a| a.to.is_some()).count();
        self.hero(match n { 0 => dit("Aucun fichier choisi", "No file selected").into(), 1 => dit("1 fichier à remettre à sa place", "1 file to put back in its place").into(), _ => dire!("{} à remettre à leur place", "{} to put back in their place", many(n, dit("fichier", "file"), dit("fichiers", "files"))) },
            dit("Voici l’aperçu. Rien ne bouge avant votre accord, et tout peut être annulé.", "Here is the preview. Nothing moves until you agree, and everything can be undone."), if p.asks.is_empty() { String::new() } else { p.asks.len().to_string() }, if p.asks.len() > 1 { dit("fichiers à classer vous-même", "files to sort yourself") } else { dit("fichier à classer vous-même", "file to sort yourself") });
        sync(&self.l.tidies, p.groups.iter().zip(&open).map(|(g, &open)| {
            let mut from: Vec<String> = vec![];
            for f in &g.files { let l = at.label(parent(&f.path).unwrap_or("")); if !from.contains(&l) { from.push(l) } }
            TidyRow {
                name: g.label.as_str().into(), from: from.join(dit(" et ", " and ")).into(), to: at.label(&g.to).into(), on: g.on, open,
                files: model(if open { g.files.iter().take(200).map(|f| self.file(&f.path, format!("{}, {}", name(&f.path), fmt::size(f.size)), "", "")).collect() } else { vec![] }),
                more: if g.files.len() > 200 { dire!("et {} autres", "and {} more", g.files.len() - 200).into() } else { "".into() },
            }
        }).collect());
        sync(&self.l.asks, p.asks.iter().map(|a| AskRow {
            file: self.file(&a.file.path, name(&a.file.path), format!("{}, {}", at.label(parent(&a.file.path).unwrap_or("")), fmt::size(a.file.size)), ""),
            choices: model(a.choices.iter().map(|c| at.label(c).into()).chain([dit("Laisser en place", "Leave in place").into(), dit("Choisir un dossier…", "Choose a folder…").into()]).collect()),
            index: a.to.as_ref().and_then(|t| a.choices.iter().position(|c| c == t)).unwrap_or(a.choices.len()) as i32,
            always: a.always, hint: dire!("Pour les prochains fichiers .{} trouvés au même endroit", "For the next .{} files found in the same place", disk::ext(&a.file.path)).into(),
        }).collect());
        v.set_ask_title(if p.asks.len() == 1 { dit("Où ranger ce fichier\u{a0}?", "Where should this file go?").into() } else { dire!("Où ranger ces {} fichiers\u{a0}?", "Where should these {} files go?", p.asks.len()).into() });
        v.set_foot(if p.protected > 0 { format!("{}.", many(p.protected, dit("fichier utilisé par vos montages ou votre fond d’écran reste où il est", "file used by your video projects or wallpaper stays where it is"), dit("fichiers utilisés par vos montages ou votre fond d’écran restent où ils sont", "files used by your video projects or wallpaper stay where they are"))).into() } else { dit("Les fichiers déjà rangés dans un sous-dossier ne bougent jamais.", "Files already sorted into a subfolder never move.").into() });
        v.set_go_on(n > 0);
        self.show(screen::TIDY, TIDY);
    }

    fn choose(self: &Rc<Self>, i: usize, n: usize) {
        let file = {
            let mut s = self.s.borrow_mut();
            let Some(a) = s.plan.as_mut().and_then(|p| p.asks.get_mut(i)) else { return };
            if n <= a.choices.len() { a.to = a.choices.get(n).cloned(); None } else { Some(a.file.path.clone()) }
        };
        let Some(file) = file else { return self.show_tidy() };
        shell::pick(self.owner(), &dire!("Où ranger {} ?", "Where should {} go?", name(&file)), false, move |f| later(move |u| {
            let folder = disk::normalize(&f[0]);
            if u.exclusions().contains(&folder) { return shell::tell(u.owner(), dit("Ce dossier est exclu : Rango n’y touche pas.", "This folder is excluded: Rango does not touch it.").into()) }
            if !tidy::same_drive(&folder, &file) { return shell::tell(u.owner(), dit("Choisissez un dossier du même disque que le fichier.", "Choose a folder on the same disk as the file.").into()) }
            if let Some(a) = u.s.borrow_mut().plan.as_mut().and_then(|p| p.asks.iter_mut().find(|a| a.file.path == file)) {
                if !a.choices.iter().any(|c| same(c, &folder)) { a.choices.insert(0, folder.clone()) }
                a.to = a.choices.iter().find(|c| same(c, &folder)).cloned();
            }
            if u.view().get_screen() == screen::TIDY { u.show_tidy() }
        }));
    }

    pub fn run_tidy(self: &Rc<Self>) {
        let (plan, ex, mut history) = {
            let mut s = self.s.borrow_mut();
            let Some(plan) = s.plan.clone() else { return };
            for a in plan.asks.iter().filter(|a| a.always) {
                let (ext, from) = (format!(".{}", disk::ext(&a.file.path)), parent(&a.file.path).unwrap_or("").to_string());
                s.settings.tidy_rules.retain(|r| r.extension != ext || !same(&r.from, &from));
                s.settings.tidy_rules.push(TidyRule { extension: ext, from, to: a.to.clone(), on: true });
            }
            (plan, Exclusions::new(&s.settings.excluded), s.history.clone().unwrap())
        };
        self.save_settings();
        self.write(TIDY, dit("Rangement en cours", "Tidying"), move |p| { let r = tidy::apply(&plan, &ex, &mut history, p); (r, history) }, |u, (r, history)| {
            u.s.borrow_mut().history = Some(history);
            u.hero(if r.moved == 0 { dit("Rien n’a bougé", "Nothing moved").into() } else { many(r.moved, dit("fichier rangé", "file tidied"), dit("fichiers rangés", "files tidied")) }, dit("Aucun fichier n’a été remplacé ni supprimé.", "No file was overwritten or deleted."), "", "");
            u.plain_end();
            let n = r.skipped.len();
            let second = r.history.map_or(("", Then::Nothing), |id| (dit("Annuler ce rangement", "Undo this tidying"), Then::Undo(id)));
            u.end(if n > 0 { dire!("{} en place\u{a0}: {}.", "{} in place: {}.", many(n, dit("fichier est resté", "file stayed"), dit("fichiers sont restés", "files stayed")), reasons(&r.skipped)) } else { String::new() }, (dit("Voir l’historique", "See history"), Then::Go(HISTORY)), second);
            u.show(screen::OUTCOME, TIDY);
        });
    }

    fn undo(self: &Rc<Self>, id: &str) {
        let (moves, id) = (self.s.borrow().history.as_ref().unwrap().moves(id), id.to_string());
        self.write(HISTORY, dit("Annulation en cours", "Undoing"), move |_| tidy::undo(&moves), move |u, (back, missing)| {
            let gone = missing.len();
            u.change(&id, |i| {
                if gone == 0 {
                    (i.restored, i.title) = (true, dit("Rangement annulé", "Tidying undone").into());
                    i.detail = if back == 1 { dit("Le fichier a retrouvé sa place d’origine.", "The file is back in its original place.").into() } else { dire!("Les {back} fichiers ont retrouvé leur place d’origine.", "The {back} files are back in their original place.") };
                } else { i.detail = dire!("{back} remis en place, {gone} introuvables ou déjà remplacés.", "{back} put back, {gone} not found or already replaced.") }
            });
            u.show_history(&if gone == 0 { String::new() } else { dire!("{} pu revenir\u{a0}: déplacé ou supprimé depuis, ou un fichier du même nom est déjà là.", "{} go back: moved or deleted since, or a file with the same name is already there.", many(gone, dit("fichier n’a pas", "file could not"), dit("fichiers n’ont pas", "files could not"))) });
        });
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut crate::engine::store::Item)) {
        let mut s = self.s.borrow_mut();
        let h = s.history.as_mut().unwrap();
        if let Some(i) = h.items.iter_mut().find(|i| i.id == id) { f(i) }
        h.save();
    }

    // ---- Historique ----

    pub fn show_history(&self, message: &str) {
        let s = self.s.borrow();
        let h = s.history.as_ref().unwrap();
        self.hero(dit("Tout ce que Rango a fait", "Everything Rango has done"), dit("Chaque action est notée, avec la liste complète des fichiers.", "Every action is recorded, with the full list of files."), fmt::size(h.total_freed()), dit("récupérés depuis le début", "freed since the start"));
        self.view().set_message(message.into());
        sync(&self.l.pasts, h.items.iter().map(|i| Past {
            when: fmt::when(i.when).into(), title: i.title.as_str().into(), detail: i.detail.as_str().into(),
            action: match i.kind.as_str() {
                "doublons" if !i.restored => dit("Restaurer", "Restore"),
                "rangement" => if i.restored { dit("Ranger à nouveau", "Tidy again") } else { dit("Annuler ce rangement", "Undo this tidying") },
                _ => if h.has_list(&i.id) { dit("Voir la liste", "See the list") } else { "" },
            }.into(),
        }).collect());
        drop(s);
        self.show(screen::HISTORY, HISTORY);
    }

    pub fn past(self: &Rc<Self>, n: usize) {
        let Some(i) = self.s.borrow().history.as_ref().and_then(|h| h.items.get(n).cloned()) else { return };
        match i.kind.as_str() {
            "doublons" if !i.restored => {
                let files = self.s.borrow().history.as_ref().unwrap().recycled_files(&i.id);
                self.write(HISTORY, dit("Restauration en cours", "Restoring"), move |_| bin::restore(&files), move |u, (back, missing)| {
                    let gone = missing.len();
                    if back > 0 {
                        u.change(&i.id, |i| {
                            i.restored = gone == 0;
                            i.detail = if gone == 0 { dire!("{} à sa place d’origine.", "{} in the original place.", many(back, dit("copie remise", "copy put back"), dit("copies remises", "copies put back"))) } else { dire!("{back} remises en place, {gone} introuvables dans la Corbeille.", "{back} put back, {gone} not found in the Recycle Bin.") };
                        });
                    }
                    u.show_history(&if gone == 0 { String::new() } else { dire!("{} pu revenir\u{a0}: la Corbeille a été vidée, ou un fichier du même nom est déjà là.", "{} go back: the Recycle Bin was emptied, or a file with the same name is already there.", many(gone, dit("fichier n’a pas", "file could not"), dit("fichiers n’ont pas", "files could not"))) });
                });
            }
            "rangement" => if i.restored { self.go(TIDY) } else { self.undo(&i.id) },
            _ => shell::notepad(&self.s.borrow().history.as_ref().unwrap().list_path(&i.id)),
        }
    }

    // ---- Réglages ----

    pub fn show_settings(&self) {
        self.fill_folders(&[]);
        let size = self.keeper.size();
        let v = self.view();
        let s = self.s.borrow();
        v.set_language(match s.settings.language.as_str() { "fr" => 1, "en" => 2, _ => 0 });
        v.set_theme(match s.settings.theme.as_str() { "clair" => 1, "sombre" => 2, _ => 0 });
        v.set_protect(s.settings.protect_projects);
        v.set_index_note(dire!("{} sur ce PC uniquement. Il évite de tout relire à chaque fois.", "{} on this PC only. It saves reading everything again each time.", if size > 0 { dire!("{}, gardé", "{}, kept", fmt::size(size)) } else { dit("Créé à la première analyse et gardé", "Created at the first scan and kept").into() }).into());
        let own = s.settings.tidy_rules.iter().map(|r| RuleRow { name: dire!("Les {} de {}", "{} files from {}", r.extension, s.places.label(&r.from)).into(), to: r.to.as_ref().map_or(dit("restent en place", "stay in place").into(), |t| dire!("vont dans {}", "go to {}", s.places.label(t))).into(), on: r.on, own: true });
        let usual = tidy::KINDS.iter().filter_map(|k| Some(RuleRow { name: k.rule().into(), to: dire!("vont dans {}", "go to {}", s.places.label(&k.destination(&s.places)?)).into(), on: !s.settings.tidy_off.iter().any(|o| o == k.id), own: false }));
        sync(&self.l.rules, own.chain(usual).collect());
        drop(s);
        self.show(screen::SETTINGS, SETTINGS);
    }

    fn toggle_rule(&self, i: usize) {
        {
            let mut s = self.s.borrow_mut();
            let own = s.settings.tidy_rules.len();
            let places = s.places.clone();
            if i < own { let r = &mut s.settings.tidy_rules[i]; r.on = !r.on }
            else if let Some(k) = tidy::KINDS.iter().filter(|k| k.destination(&places).is_some()).nth(i - own) {
                let off = &mut s.settings.tidy_off;
                match off.iter().position(|o| o == k.id) { Some(n) => { off.remove(n); } None => off.push(k.id.into()) }
            }
            s.plan = None;
        }
        self.save_settings();
        self.show_settings();
    }

    // ---- Fermeture ----

    /// Faux si une action touche aux fichiers : la fenêtre reste alors ouverte.
    pub fn close(&self) -> bool {
        let mut s = self.s.borrow_mut();
        if s.writing { return false }
        for r in [s.reading.take(), s.rescan.take()].into_iter().flatten() { r.ask() }
        true
    }
}

fn crates(boxes: &[&analyze::Block], all: f64) -> Vec<Crate> {
    let mut before = 0.0;
    boxes.iter().map(|b| {
        let part = b.bytes as f64 / all;
        before += part;
        Crate { name: b.name.into(), size: fmt::size(b.bytes).into(), kind: kind(b.verdict), before: (before - part) as f32, part: part as f32 }
    }).collect()
}

fn clean_row(g: &clean::Group, on: bool, warn: &str) -> CleanRow {
    CleanRow { name: g.rule.name().into(), after: g.rule.after().into(), how: if g.rule.permanent() { dit("Effacé définitivement", "Erased for good") } else { dit("Mis à la Corbeille", "Moved to Recycle Bin") }.into(), size: fmt::size(g.bytes()).into(), warn: warn.into(), on }
}

/// Le dossier où Rango garde ses réglages, sans barre finale.
pub fn data_folder() -> String { let f = crate::engine::store::folder(); f.trim_end_matches('\\').to_string() }
