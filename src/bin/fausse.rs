//! Fausse appli des tests : suit le contrat de `contrat/copper.rs` selon `<exe>.conf`, et note ses
//! démarrages dans `<exe>.journal`. Sa fenêtre est hors de l'écran, transparente, sans focus.
#![windows_subsystem = "windows"]

#[path = "../../contrat/copper.rs"]
mod contrat;

use std::io::Write;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let base = exe.with_extension("");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        print!("Fausse");
        return;
    }
    // le test lit la taille de l'exe pour reconnaître sa version
    let taille = std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0);
    let noter = |quoi: &str| {
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(base.with_extension("journal")).unwrap();
        // une seule écriture : deux processus partagent le journal
        let _ = f.write_all(format!("{quoi}|{taille}|{}|{}\n", std::process::id(), args.join(" ")).as_bytes());
    };
    let conf = std::fs::read_to_string(base.with_extension("conf")).unwrap_or_default();
    let a = |m: &str| conf.split_whitespace().any(|x| x == m);
    noter("debut");
    if conf.split_whitespace().any(|x| x == format!("plante={taille}")) {
        std::process::exit(101);
    }
    let _occupe = a("occupe").then(contrat::Occupe::nouveau);
    if a("ecoute") {
        let (tetu, fin, conf) = (a("tetu"), base.with_extension("journal"), base.with_extension("reprise-voulue"));
        let reprise = contrat::a_cote(&exe, "reprise");
        contrat::ecouter(move || {
            if tetu {
                return;
            }
            if let Ok(t) = std::fs::read(&conf) {
                let _ = std::fs::write(&reprise, t);
            }
            let mut f = std::fs::OpenOptions::new().append(true).open(&fin).unwrap();
            let _ = f.write_all(format!("quitte|{taille}|{}|\n", std::process::id()).as_bytes());
            std::process::exit(0);
        });
    }
    if !args.iter().any(|x| x.starts_with("--")) {
        let t: Vec<u16> = "fausse\0".encode_utf16().collect();
        let classe: Vec<u16> = "STATIC\0".encode_utf16().collect();
        unsafe {
            let w = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT, classe.as_ptr(), t.as_ptr(), WS_POPUP, -32000, -32000, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            SetLayeredWindowAttributes(w, 0, 0, LWA_ALPHA);
            ShowWindow(w, SW_SHOWNOACTIVATE);
        }
    }
    // jamais plus de 2 minutes, même si le test est interrompu
    std::thread::sleep(std::time::Duration::from_secs(120));
}
