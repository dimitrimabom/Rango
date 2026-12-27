//! La Corbeille de Windows.
use crate::engine::dit;
use super::disk::{self, name as file_name_of, fold, is_file, join, normalize, parent, root};
use std::{collections::HashMap, fs};
use windows::{Win32::{Foundation::*, Security::{Authorization::ConvertSidToStringSidW, *}, System::Threading::*, UI::Shell::*}, core::{Owned, PCWSTR, PWSTR}};

pub trait Recycler {
    /// Met un fichier à la Corbeille. Ne rend rien si c'est fait, sinon la raison du refus.
    fn send(&self, path: &str) -> Option<String>;
}

pub struct RecycleBin;

impl Recycler for RecycleBin {
    fn send(&self, path: &str) -> Option<String> {
        if path.encode_utf16().count() >= 260 { return Some(dit("Chemin trop long pour la Corbeille", "Path too long for the Recycle Bin").into()) }
        let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
        // Corbeille, sans fenêtre. Le dernier drapeau oblige Windows à demander avant d'effacer
        // pour de bon un fichier trop gros pour la Corbeille.
        let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: 0x0040 | 0x0010 | 0x0004 | 0x0400 | 0x4000, ..Default::default() };
        let code = unsafe { SHFileOperationW(&mut op) };
        if is_file(path) { return Some(if op.fAnyOperationsAborted.as_bool() { dit("Annulé", "Cancelled") } else { dit("Windows a refusé l’accès", "Windows denied access") }.into()) }
        (code != 0).then(|| dit("Windows a refusé l’accès", "Windows denied access").into())
    }
}

fn sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        let (mut b, mut n) = ([0u64; 32], 0);
        GetTokenInformation(*token, TokenUser, Some(b.as_mut_ptr() as _), 256, &mut n).ok()?;
        let mut s = PWSTR::null();
        ConvertSidToStringSidW((*(b.as_ptr() as *const TOKEN_USER)).User.Sid, &mut s).ok()?;
        let text = s.to_string().ok();
        LocalFree(Some(HLOCAL(s.0 as _)));
        text
    }
}

/// Remet des fichiers à leur place d'origine. N'écrase jamais un fichier existant. Rend le nombre remis et ceux qui manquent.
pub fn restore(paths: &[String]) -> (usize, Vec<String>) {
    let mut wanted: HashMap<String, String> = HashMap::new();
    for p in paths { let p = normalize(p); wanted.entry(fold(&p)).or_insert(p); }
    let mut drives: Vec<String> = wanted.values().map(|p| fold(root(p))).collect();
    drives.sort();
    drives.dedup();
    let mut found: HashMap<String, (String, i64)> = HashMap::new();
    if let Some(sid) = sid() {
        for d in drives {
            let folder = join(&join(&d, "$Recycle.Bin"), &sid);
            for i in fs::read_dir(&folder).into_iter().flatten().flatten() {
                let info = join(&folder, &i.file_name().to_string_lossy());
                if !file_name_of(&info).starts_with("$I") { continue }
                let Some((path, when)) = fs::read(&info).ok().and_then(|b| read_info(&b)) else { continue };
                let key = fold(&path);
                if wanted.contains_key(&key) && found.get(&key).is_none_or(|o| o.1 < when) { found.insert(key, (info, when)); }
            }
        }
    }
    let (mut done, mut missing) = (0, vec![]);
    for (key, path) in wanted {
        let ok = !is_file(&path) && found.get(&key).is_some_and(|(info, _)| {
            let data = join(parent(info).unwrap(), &format!("$R{}", &file_name_of(info)[2..]));
            let _ = fs::create_dir_all(parent(&path).unwrap_or(&path));
            disk::move_file(&data, &path) && { let _ = fs::remove_file(info); true }
        });
        if ok { done += 1 } else { missing.push(path) }
    }
    (done, missing)
}

/// Une fiche « $I » : version, taille, date, puis le chemin d'origine.
fn read_info(b: &[u8]) -> Option<(String, i64)> {
    let int = |at: usize| Some(i64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?));
    let (version, when) = (int(0)?, int(16)?);
    let text = b.get(if version == 2 { 28 } else { 24 }..)?;
    let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some((String::from_utf16(&units).ok()?, when))
}
