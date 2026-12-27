#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
slint::include_modules!();
mod engine;
#[cfg(feature = "essai")]
mod essai;
mod frame;
mod shell;
mod ui;

use engine::disk::Places;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{CloseRequestResponse, RenderingState, Timer, TimerMode};
use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};
use ui::Ui;
use windows::Win32::{Foundation::HWND, System::Threading::{GetCurrentProcess, TerminateProcess}, UI::WindowsAndMessaging::*};

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 760.0;
const STEP: f32 = 132.0; // un cran de molette, en points

/// Le défilement suit la molette comme un ressort sans rebond : un nouveau cran déplace l'arrivée, la vitesse est gardée.
#[derive(Default, Clone, Copy)]
struct Spring { at: f32, target: f32, speed: f32, stiff: f32, last: Option<Instant>, moving: bool }

impl Spring {
    fn push(&mut self, now: f32, by: f32, room: f32, stiff: f32) {
        if !self.moving { *self = Spring { at: now, target: now, moving: true, ..Default::default() } }
        self.stiff = stiff;
        self.target = (self.target + by).clamp(0.0, room);
    }
    /// Solution exacte du ressort critique : même mouvement à 60 ou à 144 images par seconde.
    fn step(&mut self, room: f32) {
        let now = Instant::now();
        let dt = self.last.map_or(1.0 / 60.0, |l| (now - l).as_secs_f32().min(0.05));
        self.last = Some(now);
        self.target = self.target.min(room);
        let gap = self.at - self.target;
        let pull = self.speed + self.stiff * gap;
        let fade = (-self.stiff * dt).exp();
        self.at = self.target + (gap + pull * dt) * fade;
        self.speed = (self.speed - self.stiff * pull * dt) * fade;
        if (self.at - self.target).abs() < 0.4 && self.speed.abs() < 15.0 { self.at = self.target; self.moving = false }
    }
}

pub fn hwnd(app: &App) -> Option<HWND> {
    match app.window().window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn place(app: &App) {
    let ((x, y), (w, h)) = frame::fit(WIDTH, HEIGHT);
    app.window().set_size(slint::PhysicalSize::new(w, h));
    app.window().set_position(slint::PhysicalPosition::new(x, y));
}

/// Pose notre cadre dès que Windows a créé la fenêtre, ce qui peut demander plusieurs essais.
fn dress() {
    Timer::single_shot(Duration::from_millis(1), || {
        let Some(u) = ui::ui() else { return };
        let Some(w) = hwnd(&u.app) else { return dress() };
        frame::install(&u.app, w, frame::fit(WIDTH, HEIGHT));
        u.apply_theme();
    });
}

/// La molette et le clavier font défiler la page ; chaque image avance le mouvement.
fn wheel(app: &App) -> Rc<RefCell<[Spring; 2]>> {
    let springs = Rc::new(RefCell::new([Spring::default(); 2]));
    let w = app.global::<Wheel>();
    let (a, s) = (app.as_weak(), springs.clone());
    w.on_push(move |id, d| {
        let Some(a) = a.upgrade() else { return };
        let w = a.global::<Wheel>();
        let (y, room) = if id == 0 { (w.get_y0(), w.get_room0()) } else { (w.get_y1(), w.get_room1()) };
        if room <= 0.0 { return }
        // Slint compte 60 points par cran. Un pavé tactile envoie de petits pas déjà doux : on le suit de plus près.
        let by = -d / 60.0 * STEP;
        if !frame::animations_on() { return w.invoke_set(id, (y + by).clamp(0.0, room)) }
        s.borrow_mut()[id as usize].push(y.min(room), by, room, if d.abs() < 60.0 { 32.0 } else { 16.0 });
        a.window().request_redraw();
    });
    let s = springs.clone();
    w.on_halt(move || if let Ok(mut s) = s.try_borrow_mut() { s.iter_mut().for_each(|s| s.moving = false) });
    springs
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "essai")]
    if essai::engine(&args) { return }
    engine::speak(!engine::windows_is_french()); // au cas où la fenêtre ne s’ouvrirait pas ; les réglages décident ensuite
    let app = App::new().unwrap_or_else(|e| shell::fatal(&e));
    app.global::<View>().set_version(env!("CARGO_PKG_VERSION").into());
    let springs = wheel(&app);
    let a = app.as_weak();
    app.on_minimize(move || if let Some(w) = a.upgrade().and_then(|a| hwnd(&a)) { unsafe { let _ = ShowWindow(w, SW_MINIMIZE); } });
    let a = app.as_weak();
    app.on_maximize(move || if let Some(w) = a.upgrade().and_then(|a| hwnd(&a)) { frame::toggle(w) });
    let leave = || {
        if let Some(u) = ui::ui().filter(|u| u.close()) { finish(&u) }
        CloseRequestResponse::KeepWindowShown
    };
    app.on_leave(move || { leave(); });
    app.window().on_close_requested(leave);

    #[cfg(feature = "essai")]
    let (data, places) = essai::home(&args).unwrap_or_else(|| (ui::data_folder(), Places::current()));
    #[cfg(not(feature = "essai"))]
    let (data, places) = { let _ = &args; (ui::data_folder(), Places::current()) };
    let ui = Ui::start(app.clone_strong(), data, places);

    let mut first = true;
    let a = app.as_weak();
    app.window().set_rendering_notifier(move |state, _| {
        let Some(a) = a.upgrade() else { return };
        match state {
            RenderingState::BeforeRendering => {
                let k = a.window().scale_factor();
                let p = |v: f32| (v * k) as i32;
                frame::zones([(p(a.get_nav_from()), p(a.get_nav_to())), (p(a.get_ex_from()), p(a.get_ex_to()))]);
                let w = a.global::<Wheel>();
                let mut s = springs.borrow_mut();
                if s[0].moving { s[0].step(w.get_room0()); w.set_y0(s[0].at) }
                if s[1].moving { s[1].step(w.get_room1()); w.set_y1(s[1].at) }
            }
            RenderingState::AfterRendering => {
                if springs.borrow().iter().any(|s| s.moving) { a.window().request_redraw() }
                if first {
                    first = false;
                    let args = args.clone();
                    Timer::single_shot(Duration::ZERO, move || {
                        let Some(u) = ui::ui() else { return };
                        u.app.global::<Theme>().set_still(!frame::animations_on());
                        u.view().set_glide(true);
                        #[cfg(feature = "essai")]
                        if essai::run(&u, &args) { return }
                        let _ = &args;
                        if u.s.borrow().settings.welcomed { u.go(ui::HOME) }
                    });
                }
            }
            _ => {}
        }
    }).unwrap_or_else(|e| shell::fatal(&e));

    if !ui.s.borrow().settings.welcomed { ui.show_welcome() }
    place(&app);
    app.show().unwrap_or_else(|e| shell::fatal(&e));
    dress();
    // Le journal de Windows oublie vite sur un PC actif : on le suit tant que Rango est ouvert.
    let follow = Timer::default();
    follow.start(TimerMode::Repeated, Duration::from_secs(180), || {
        let Some(u) = ui::ui().filter(|u| !u.s.borrow().writing) else { return };
        let k = u.keeper.clone();
        std::thread::spawn(move || k.follow());
    });

    slint::run_event_loop_until_quit().unwrap_or_else(|e| shell::fatal(&e));
    finish(&ui);
}

/// La fenêtre disparaît, l'index se met à jour une dernière fois, puis le programme s'arrête net.
/// Pas de fin ordinaire : détruire la fenêtre peut attendre sans fin le service d'accessibilité de Windows, et le pilote graphique ses propres fils.
fn finish(u: &Ui) {
    unsafe { if let Some(w) = hwnd(&u.app) { let _ = ShowWindow(w, SW_HIDE); } }
    u.keeper.follow();
    u.keeper.save(&u.exclusions());
    unsafe { let _ = TerminateProcess(GetCurrentProcess(), 0); }
}
