// Icône, nom et manifeste de l'exe. Le manifeste `asInvoker` compte : sans lui, Windows voit
// « setup » dans le nom et demande les droits admin (détection des installateurs).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("FileDescription", "Copper")
            .set("ProductName", "Copper")
            .set("InternalName", "copper")
            .set("OriginalFilename", "Copper-setup.exe")
            .set("CompanyName", "Desarrh")
            .set("LegalCopyright", "")
            // lu par les applis : commandes prises en charge (contrat/copper.rs)
            .set("CopperCli", "update-all check")
            .set_manifest(
                r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="asInvoker" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
<supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
</application></compatibility>
</assembly>"#,
            );
        if let Err(e) = res.compile() {
            println!("cargo:warning=ressources non intégrées : {e}");
        }
    }
}
