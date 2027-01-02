// SETUP_EXE: the signed setup file of the release. HELPER_ICON: icon.ico made by `tauri icon`.
fn main() {
    println!("cargo:rerun-if-env-changed=SETUP_EXE");
    println!("cargo:rerun-if-env-changed=HELPER_ICON");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut r = tauri_winres::WindowsResource::new();
        r.set_icon(&std::env::var("HELPER_ICON").expect("HELPER_ICON"));
        r.set("FileDescription", "Alphavito Academy");
        r.set("ProductName", "Alphavito Academy");
        r.set("CompanyName", "Alphavito");
        r.set("LegalCopyright", "Alphavito");
        // asInvoker: it must open without any question, so that it can be seen.
        r.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware></windowsSettings></application>
</assembly>"#,
        );
        r.compile().expect("resources");
    }
}
