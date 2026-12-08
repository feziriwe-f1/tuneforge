use std::env;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=AR");

    #[cfg(windows)]
    {
        // GNU toolchain needs windres; try a local binutils install when PATH lacks it.
        if env::var_os("WINDRES").is_none() {
            if let Ok(home) = env::var("USERPROFILE") {
                let p = format!("{home}\\tools\\binutils\\ucrt64\\bin\\windres.exe");
                if std::path::Path::new(&p).exists() {
                    env::set_var("WINDRES", &p);
                }
            }
        }

        let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "TuneForge — PC Optimizer");
        res.set("ProductName", "TuneForge");
        res.set("ProductVersion", &version);
        res.set("FileVersion", &version);
        res.set("CompanyName", "feziriwe-f1");
        res.set("LegalCopyright", "© 2026 feziriwe-f1. MIT License.");
        res.set("OriginalFilename", "tuneforge.exe");
        res.set("InternalName", "tuneforge");
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">permonitorv2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#,
        );
        if let Err(e) = res.compile() {
            println!("cargo:warning=resource embedding skipped: {e}");
        }
    }
}
