//! La fenêtre garde le cadre de Windows (ombre, coins, ancrage), mais sa barre de titre laisse la place à la nôtre.
use crate::App;
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use windows::{core::{PCWSTR, w}, Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::ScreenToClient},
    System::{LibraryLoader::GetModuleHandleW, Ole::RevokeDragDrop, Registry::*},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Shell::*, WindowsAndMessaging::*},
}};

/// Zones du haut qui répondent au clic, en points de l'écran : (début, fin).
pub type Zones = [(i32, i32); 2];

thread_local! {
    static APP: RefCell<Option<slint::Weak<App>>> = const { RefCell::new(None) };
    static ZONES: Cell<Zones> = const { Cell::new([(0, 0); 2]) };
}

pub fn zones(z: Zones) { ZONES.set(z) }

pub fn animations_on() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()); }
    on.as_bool()
}

/// Taille et place du contenu, en points de l'écran : au milieu, sans jamais dépasser la zone libre.
pub fn fit(width: f32, height: f32) -> ((i32, i32), (u32, u32)) {
    unsafe {
        let dpi = GetDpiForSystem();
        let edge = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        let mut area = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as *mut _), Default::default());
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let (w, h) = (((width * dpi as f32 / 96.0) as i32).min(aw), ((height * dpi as f32 / 96.0) as i32).min(ah));
        ((area.left + (aw - w) / 2 - edge, area.top + (ah - h) / 2), (w as u32, h as u32))
    }
}

pub fn install(app: &App, w: HWND, ((x, y), (width, height)): ((i32, i32), (u32, u32))) {
    APP.set(Some(app.as_weak()));
    unsafe {
        let _ = SetWindowSubclass(w, Some(hook), 1, 0);
        // Les dossiers glissés depuis l'Explorateur arrivent par le message classique, lu plus bas.
        let _ = RevokeDragDrop(w);
        DragAcceptFiles(w, true);
        // Le R du programme, dans la barre des tâches et la liste des fenêtres.
        if let Ok(me) = GetModuleHandleW(None) {
            for (kind, size) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                let n = GetSystemMetricsForDpi(size, GetDpiForWindow(w));
                if let Ok(i) = LoadImageW(Some(me.into()), PCWSTR(1 as _), IMAGE_ICON, n, n, LR_SHARED) { SendMessageW(w, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(i.0 as isize))); }
            }
        }
        let _ = SetWindowPos(w, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
        // Le contenu vient de gagner la hauteur de la barre de titre. Windows reçoit la taille voulue et prévient Slint lui-même :
        // demandée à Slint, elle lui paraîtrait déjà bonne et le haut serait coupé.
        let (mut all, mut inner) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(w, &mut all);
        let _ = GetClientRect(w, &mut inner);
        let _ = SetWindowPos(w, None, x, y, all.right - all.left - inner.right + width as i32, all.bottom - all.top - inner.bottom + height as i32, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Le fin contour de la fenêtre, dessiné par Windows, suit le thème.
pub fn dark(w: HWND, on: bool) { let on = windows::core::BOOL(on as i32); unsafe { let _ = DwmSetWindowAttribute(w, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4); } }

/// Vrai si Windows est réglé en sombre pour les applis.
pub fn windows_is_dark() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).is_ok() && v == 0 }
}

pub fn toggle(w: HWND) { unsafe { let _ = ShowWindow(w, if IsZoomed(w).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); } }

fn over(on: bool) {
    let app = APP.with_borrow(|a| a.as_ref().and_then(|a| a.upgrade()));
    if let Some(a) = app { a.set_max_over(on) }
}

unsafe extern "system" fn hook(w: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    const MAX: usize = HTMAXBUTTON as usize;
    unsafe {
        let dpi = GetDpiForWindow(w);
        let px = |v: i32| v * dpi as i32 / 96;
        let edge = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        match m {
            WM_NCCALCSIZE if wp.0 != 0 => {
                let r = &mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                let top = r.top;
                let done = DefSubclassProc(w, m, wp, lp);
                // Une fenêtre agrandie déborde de l'écran de l'épaisseur de son cadre.
                r.top = top + if IsZoomed(w).as_bool() { edge } else { 0 };
                return done;
            }
            WM_NCHITTEST => {
                let hit = DefSubclassProc(w, m, wp, lp);
                if hit.0 != HTCLIENT as isize { return hit }
                let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(w, &mut p);
                let mut r = RECT::default();
                let _ = GetClientRect(w, &mut r);
                let caps = r.right - px(138);
                let button = p.y < px(36) && p.x >= caps;
                let hit = if button && p.x >= caps + px(46) && p.x < caps + px(92) { HTMAXBUTTON }
                    else if button { HTCLIENT }
                    else if p.y < px(6) && !IsZoomed(w).as_bool() { HTTOP }
                    else if p.y < px(64) && !(p.y >= px(13) && p.y < px(51) && ZONES.get().iter().any(|z| p.x >= z.0 && p.x < z.1)) { HTCAPTION }
                    else { HTCLIENT };
                over(hit == HTMAXBUTTON);
                return LRESULT(hit as isize);
            }
            WM_SETTINGCHANGE => crate::ui::later(|u| u.apply_theme()),
            WM_DROPFILES => {
                let drop = HDROP(wp.0 as *mut _);
                let mut b = vec![0u16; 32768];
                let paths: Vec<String> = (0..DragQueryFileW(drop, u32::MAX, None)).map(|i| { let n = DragQueryFileW(drop, i, Some(&mut b)) as usize; String::from_utf16_lossy(&b[..n]) }).collect();
                DragFinish(drop);
                crate::ui::later(move |u| u.dropped(paths));
                return LRESULT(0);
            }
            WM_NCMOUSELEAVE | WM_MOUSELEAVE => over(false),
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wp.0 == MAX => return LRESULT(0),
            WM_NCLBUTTONUP if wp.0 == MAX => { toggle(w); return LRESULT(0) }
            _ => {}
        }
        let done = DefSubclassProc(w, m, wp, lp);
        if m == WM_SIZE { if let Some(a) = APP.with_borrow(|a| a.as_ref().and_then(|a| a.upgrade())) { a.set_zoomed(IsZoomed(w).as_bool()) } }
        done
    }
}
