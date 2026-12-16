// Embeds the icon and Windows version info, so Task Manager / Explorer show
// "Floppa StreamChat" by KianFloppa with its own icon and version.
fn main() {
    // Only the Windows build gets the icon and version info.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let v = env!("CARGO_PKG_VERSION");
    let mut parts: Vec<u32> = v.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let commas = parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
    let rc = format!(
        r#"#include <winver.h>
1 ICON "assets/icon.ico"
1 24 "assets/app.manifest"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "KianFloppa"
      VALUE "FileDescription", "Floppa StreamChat"
      VALUE "FileVersion", "{v}"
      VALUE "InternalName", "FloppaStreamChat"
      VALUE "OriginalFilename", "FloppaStreamChat.exe"
      VALUE "ProductName", "Floppa StreamChat"
      VALUE "ProductVersion", "{v}"
      VALUE "LegalCopyright", "KianFloppa"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&out, rc).unwrap();
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=Cargo.toml");
    // forward slashes: in a .rc file a backslash path like D:\a\... (GitHub Windows machines) is read as escapes
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    let rc_text = std::fs::read_to_string(&out).unwrap().replace("assets/", &format!("{}/assets/", manifest_dir));
    std::fs::write(&out, rc_text).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
