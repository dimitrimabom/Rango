//! Ce que Rango demande à Windows : boîtes de dialogue, ouverture d'un fichier, aperçus.
//! Tout se passe hors du fil de l'interface, qui continue de se dessiner.
use crate::dire;
use crate::engine::{disk::{is_file, is_online_only, name, now, parent}, tidy::sort_of};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::{sync::{Condvar, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::{Com::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}, core::{HSTRING, PCWSTR, w}};

/// Une fenêtre désignée par son numéro, pour passer d'un fil à l'autre.
#[derive(Clone, Copy)]
pub struct Owner(pub isize);
impl Owner { fn get(self) -> Option<HWND> { Some(HWND(self.0 as _)) } }

/// Lance un travail sur un fil du type qu'attendent la Corbeille et l'Explorateur (STA).
pub fn sta(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        work();
        CoUninitialize();
    });
}

/// Un travail bloque la fermeture de la boîte : une seule à la fois.
static ASKING: AtomicBool = AtomicBool::new(false);

/// Demande un ou plusieurs dossiers.
pub fn pick(owner: Owner, title: &str, many: bool, then: impl FnOnce(Vec<String>) + Send + 'static) {
    if ASKING.swap(true, Ordering::SeqCst) { return }
    let title = HSTRING::from(title);
    sta(move || {
        let ask = || -> windows::core::Result<Vec<String>> { unsafe {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | if many { FOS_ALLOWMULTISELECT } else { Default::default() })?;
            d.SetTitle(&title)?;
            d.Show(owner.get())?;
            let r = d.GetResults()?;
            (0..r.GetCount()?).map(|i| { let p = r.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?; let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); Ok(s) }).collect()
        } };
        let picked = ask().unwrap_or_default();
        ASKING.store(false, Ordering::SeqCst);
        if !picked.is_empty() { then(picked) }
    });
}

fn say(owner: Owner, text: &str, style: MESSAGEBOX_STYLE) -> bool { unsafe { MessageBoxW(owner.get(), &HSTRING::from(text), w!("Rango"), style) == IDYES } }

/// Le site d'altplus, dans le navigateur.
pub fn site() { std::thread::spawn(|| unsafe { ShellExecuteW(None, w!("open"), w!("https://www.altplus.dev/"), None, None, SW_SHOWNORMAL); }); }

/// La fenêtre ne peut pas s'ouvrir : le dire, plutôt que de disparaître sans un mot.
pub fn fatal(why: &dyn std::fmt::Display) -> ! {
    say(Owner(0), &dire!("Rango n’a pas pu ouvrir sa fenêtre. Mettez à jour le pilote de votre carte graphique, puis réessayez.\n\nDétail : {why}", "Rango could not open its window. Update your graphics driver, then try again.\n\nDetails: {why}"), MB_OK | MB_ICONERROR);
    std::process::exit(1)
}

pub fn tell(owner: Owner, text: String) { std::thread::spawn(move || say(owner, &text, MB_OK)); }

const RUNNABLE: &str = " exe msi msix msixbundle appx appxbundle bat cmd com scr ps1 vbs js wsf hta jar reg lnk url ";

/// Ouvre avec l'appli choisie dans Windows. Un programme n'est jamais lancé sans confirmation.
pub fn open(owner: Owner, path: String) {
    sta(move || {
        let n = name(&path);
        if !is_file(&path) { say(owner, &dire!("{n} n’est plus à cet endroit.", "{n} is no longer there."), MB_OK); return }
        if crate::engine::analyze::among(RUNNABLE, &crate::engine::disk::ext(&path))
            && !say(owner, &dire!("{n} est un programme. Le lancer peut installer ou modifier quelque chose sur votre ordinateur.\n\nLe lancer\u{a0}?", "{n} is a program. Running it may install or change something on your computer.\n\nRun it?"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) { return }
        let (file, folder) = (HSTRING::from(&path), HSTRING::from(parent(&path).unwrap_or("")));
        let run = |verb: PCWSTR| unsafe {
            let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, lpVerb: verb, lpFile: PCWSTR(file.as_ptr()), lpDirectory: PCWSTR(folder.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
            ShellExecuteExW(&mut i).map_err(|e| WIN32_ERROR::from_error(&e).unwrap_or(ERROR_GEN_FAILURE))
        };
        match run(PCWSTR::null()) {
            Ok(()) | Err(ERROR_CANCELLED) => {}
            // Aucune appli pour ce type : Windows propose d'en choisir une.
            Err(ERROR_NO_ASSOCIATION) => if !matches!(run(w!("openas")), Ok(()) | Err(ERROR_CANCELLED)) { say(owner, &dire!("Windows n’a pas d’appli pour ouvrir {n}.", "Windows has no app to open {n}."), MB_OK); },
            Err(_) => { say(owner, &dire!("Windows n’a pas pu ouvrir {n}.", "Windows could not open {n}."), MB_OK); }
        }
    });
}

/// Montre un fichier dans l'Explorateur.
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

pub fn notepad(path: &str) { let _ = std::process::Command::new("notepad.exe").arg(path).spawn(); }

// ---- Aperçus : la dernière demande passe d'abord, car c'est celle qu'on regarde ----

type Pixels = SharedPixelBuffer<Rgba8Pixel>;
type Job = (String, std::boxed::Box<dyn FnOnce(Pixels) + Send>);
struct Queue { jobs: Vec<Job>, busy: usize, workers: usize }
static QUEUE: Mutex<Queue> = Mutex::new(Queue { jobs: vec![], busy: 0, workers: 0 });
static BELL: Condvar = Condvar::new();

pub fn thumb(path: String, done: impl FnOnce(Pixels) + Send + 'static) {
    let mut q = QUEUE.lock().unwrap();
    q.jobs.push((path, std::boxed::Box::new(done)));
    BELL.notify_one();
    if q.workers == 2 { return }
    q.workers += 1;
    drop(q);
    sta(|| {
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
        loop {
            let mut q = QUEUE.lock().unwrap();
            let (path, done) = loop { match q.jobs.pop() { Some(j) => break j, None => q = BELL.wait(q).unwrap() } };
            q.busy += 1;
            drop(q);
            // Un fichier abîmé garde simplement le dessin de son type.
            let image = std::panic::catch_unwind(|| load(&path)).ok().flatten();
            QUEUE.lock().unwrap().busy -= 1;
            if let Some(i) = image { done(i) }
        }
    });
}

pub fn forget_thumbs() { QUEUE.lock().unwrap().jobs.clear() }

/// Avant de déplacer ou supprimer : plus aucun aperçu ne tient un fichier ouvert.
pub fn release_thumbs() {
    forget_thumbs();
    for _ in 0..60 {
        if QUEUE.lock().unwrap().busy == 0 { return }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// La miniature de Windows, la même que dans l'Explorateur.
fn load(path: &str) -> Option<Pixels> {
    let f = now(path)?;
    // Un fichier resté en ligne serait téléchargé juste pour son aperçu.
    if is_online_only(f.attributes) { return None }
    // Un installateur montre sa propre icône ; les autres, leur contenu ou leur pochette.
    let app = match sort_of(path) {
        "archives" => return None,
        "installateurs" if path.to_lowercase().ends_with(".exe") => true,
        "installateurs" => return None,
        _ => false,
    };
    let (w, h, data) = unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: 128, cy: 128 }, if app { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY }).ok()?;
        let got = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        got?
    };
    let opaque = data.chunks_exact(4).all(|p| p[3] == 0);
    // Le carré du milieu, coins arrondis ; une icône garde sa forme.
    let side = if app { w.max(h) } else { w.min(h) };
    let mut out = Pixels::new(side as u32, side as u32);
    let (dx, dy) = ((w as i32 - side as i32) / 2, (h as i32 - side as i32) / 2);
    let r = if app { 0.0 } else { side as f32 / 7.0 };
    for (i, p) in out.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i % side) as i32, (i / side) as i32);
        let (sx, sy) = (x + dx, y + dy);
        if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 { continue }
        let at = (sy as usize * w + sx as usize) * 4;
        let edge = |v: i32| (r - v as f32 - 0.5).max(v as f32 + 0.5 - (side as f32 - r)).max(0.0);
        let soft = (r + 0.5 - (edge(x).powi(2) + edge(y).powi(2)).sqrt()).clamp(0.0, 1.0).max(if r == 0.0 { 1.0 } else { 0.0 });
        let c = |v: u8| (v as f32 * soft) as u8;
        *p = Rgba8Pixel { r: c(data[at + 2]), g: c(data[at + 1]), b: c(data[at]), a: c(if opaque { 255 } else { data[at + 3] }) };
    }
    Some(out)
}

/// Les couleurs d'une image de Windows, transparence comprise.
unsafe fn pixels(bitmap: HBITMAP) -> Option<(usize, usize, Vec<u8>)> { unsafe {
    let mut b = BITMAP::default();
    if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _)) == 0 || b.bmWidth <= 0 || b.bmHeight == 0 { return None }
    let (w, h) = (b.bmWidth, b.bmHeight.abs());
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut data = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let n = GetDIBits(dc, bitmap, 0, h as u32, Some(data.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    (n != 0).then_some((w as usize, h as usize, data))
} }
