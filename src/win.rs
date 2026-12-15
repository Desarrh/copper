//! Processus, fenêtres et version des exe : ce que « tout mettre à jour » demande à Windows.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::*;

pub fn large(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Version (a, b, c) écrite dans les ressources de l'exe : la seule qui dise vrai, une appli
/// pouvant se mettre à jour sans Copper.
pub fn version(exe: &Path) -> Option<(u32, u32, u32)> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let p = large(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(p.as_ptr(), std::ptr::null_mut());
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        let (mut info, mut len) = (std::ptr::null_mut(), 0);
        if GetFileVersionInfoW(p.as_ptr(), 0, n, buf.as_mut_ptr().cast()) == 0 || VerQueryValueW(buf.as_ptr().cast(), large("\\").as_ptr(), &mut info, &mut len) == 0 || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let i = (info as *const VS_FIXEDFILEINFO).read_unaligned();
        Some((i.dwFileVersionMS >> 16, i.dwFileVersionMS & 0xffff, i.dwFileVersionLS >> 16))
    }
}

/// Comment une appli était ouverte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vue {
    Cachee,
    Reduite,
    Visible,
}

pub struct Processus {
    pub pid: u32,
    h: isize,
    /// Arguments tels que reçus, sans le nom de l'exe.
    pub args: String,
    pub vue: Vue,
    /// Tourne encore sur un exe déjà remplacé (renommé `.old`, `.copper-old`).
    pub perime: bool,
}

unsafe impl Send for Processus {}

impl Drop for Processus {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.h as HANDLE) };
    }
}

impl Processus {
    /// Attend la fin du processus ; rend son code, ou `None` s'il tourne encore.
    pub fn attendre(&self, d: Duration) -> Option<u32> {
        unsafe {
            if WaitForSingleObject(self.h as HANDLE, d.as_millis() as u32) != WAIT_OBJECT_0 {
                return None;
            }
            let mut c = 0;
            GetExitCodeProcess(self.h as HANDLE, &mut c);
            Some(c)
        }
    }

    pub fn occupe(&self) -> bool {
        let h = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, large(format!(r"Local\Copper.Occupe.{}", self.pid)).as_ptr()) };
        // refusé = il existe, dans une appli lancée en administrateur
        let existe = !h.is_null() || unsafe { windows_sys::Win32::Foundation::GetLastError() } == 5;
        if !h.is_null() {
            unsafe { CloseHandle(h) };
        }
        existe
    }

    /// Demande la fermeture (`demander` faux : regarde seulement si l'appli sait l'entendre).
    pub fn quitter(&self, demander: bool) -> bool {
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, large(format!(r"Local\Copper.Quitter.{}", self.pid)).as_ptr());
            if h.is_null() {
                return false;
            }
            let ok = !demander || SetEvent(h) != 0;
            CloseHandle(h);
            ok
        }
    }
}

/// Processus lancés depuis `exe`, ou depuis une version de cet exe remplacée depuis.
pub fn processus(exe: &Path) -> Vec<Processus> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let cible = exe.to_string_lossy().replace('/', "\\").to_lowercase();
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, e.th32ProcessID);
            if !h.is_null() {
                let chemin = image(h).to_lowercase();
                let reste = chemin.strip_prefix(&cible);
                if reste.is_some_and(|r| r.is_empty() || r.starts_with(".old") || r.starts_with(".copper-old")) && e.th32ProcessID != GetCurrentProcessId() {
                    v.push(Processus { pid: e.th32ProcessID, h: h as isize, args: arguments(h), vue: vue(e.th32ProcessID), perime: reste != Some("") });
                } else {
                    CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    v
}

unsafe fn image(h: HANDLE) -> String {
    let mut b = [0u16; 2048];
    let mut n = b.len() as u32;
    if unsafe { QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&b[..n as usize])
}

/// Ligne de commande du processus, sans l'exe.
unsafe fn arguments(h: HANDLE) -> String {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(h: HANDLE, classe: u32, info: *mut std::ffi::c_void, taille: u32, rendu: *mut u32) -> i32;
    }
    const LIGNE_DE_COMMANDE: u32 = 60;
    // UNICODE_STRING (longueur en octets, puis pointeur dans ce même tampon)
    let mut b = vec![0u64; 8200];
    let mut n = 0;
    if unsafe { NtQueryInformationProcess(h, LIGNE_DE_COMMANDE, b.as_mut_ptr().cast(), (b.len() * 8) as u32, &mut n) } < 0 {
        return String::new();
    }
    let octets = (b[0] & 0xffff) as usize;
    let ligne = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(b[1] as *const u16, octets / 2) });
    sans_exe(&ligne).to_string()
}

fn sans_exe(ligne: &str) -> &str {
    let l = ligne.trim_start();
    match l.strip_prefix('"') {
        Some(r) => r.split_once('"').map_or("", |(_, r)| r),
        None => l.split_once(char::is_whitespace).map_or("", |(_, r)| r),
    }
    .trim()
}

/// Fenêtre principale du processus : visible, réduite, ou aucune (zone de notification).
fn vue(pid: u32) -> Vue {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    struct Recherche {
        pid: u32,
        vue: Vue,
    }
    unsafe extern "system" fn voir(w: HWND, l: LPARAM) -> i32 {
        unsafe {
            let r = &mut *(l as *mut Recherche);
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
            // widgets, voyants et HUD ne comptent pas (les fausses applis des tests, si)
            let annexe = ex & WS_EX_TOOLWINDOW != 0 || (ex & WS_EX_NOACTIVATE != 0 && std::env::var_os("COPPER_SANDBOX").is_none());
            if pid != r.pid || annexe || IsWindowVisible(w) == 0 || !GetWindow(w, GW_OWNER).is_null() || GetWindowTextLengthW(w) == 0 {
                return 1;
            }
            let mut masquee = 0u32;
            windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(w, windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED as u32, (&raw mut masquee).cast(), 4);
            // masquée par Windows lui-même (2) : sur un autre bureau virtuel, donc ouverte
            if masquee & 1 != 0 {
                return 1;
            }
            if IsIconic(w) == 0 {
                r.vue = Vue::Visible;
                return 0;
            }
            r.vue = Vue::Reduite;
            1
        }
    }
    let mut r = Recherche { pid, vue: Vue::Cachee };
    unsafe { EnumWindows(Some(voir), &raw mut r as LPARAM) };
    r.vue
}

/// Lance `exe` sans lui donner le focus.
pub fn lancer(exe: &Path, args: &str, vue: Vue) -> Result<Processus, String> {
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE};
    let (f, a, d) = (large(exe), large(args), large(exe.parent().unwrap_or(exe)));
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC;
        i.lpFile = f.as_ptr();
        i.lpParameters = a.as_ptr();
        i.lpDirectory = d.as_ptr();
        i.nShow = if vue == Vue::Reduite { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE };
        if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Processus { pid: GetProcessId(i.hProcess), h: i.hProcess as isize, args: args.into(), vue, perime: false })
    }
}

/// Renomme, en réessayant 3 s : l'exe d'une appli qui vient de se fermer, ou qu'un antivirus lit.
pub fn renommer(de: &Path, vers: &Path) -> std::io::Result<()> {
    let fin = Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::rename(de, vers) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) && Instant::now() < fin => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
}

/// Premier nom libre `<exe>.copper-old`, `.copper-old1`… Pas `.old` : l'appli efface les siens dès
/// son démarrage, alors que celui-ci sert encore à revenir en arrière.
pub fn mis_de_cote(exe: &Path) -> PathBuf {
    let mut p = crate::contrat::a_cote(exe, "copper-old");
    for n in 1..100 {
        let _ = std::fs::remove_file(&p);
        if !p.exists() {
            break;
        }
        p = crate::contrat::a_cote(exe, &format!("copper-old{n}"));
    }
    p
}

#[cfg(test)]
mod tests {
    #[test]
    fn ligne_de_commande() {
        assert_eq!(super::sans_exe(r#""C:\a b\x.exe" --fond "d e""#), r#"--fond "d e""#);
        assert_eq!(super::sans_exe(r"C:\x.exe --fond"), "--fond");
        assert_eq!(super::sans_exe(r#""C:\x.exe""#), "");
    }
}
