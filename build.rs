//! Windows 대상일 때 exe에 리소스(아이콘, 버전 정보, manifest)를 넣는다.
//! .rc → .res 는 `llvm-rc`(macOS 크로스 빌드, brew llvm) 또는 `rc.exe`(Windows SDK)로 만들고,
//! .res 파일을 링커(lld-link / link.exe)에 직접 넘긴다.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/wifi_recover.exe.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut nums: Vec<u16> = ver.split(['.', '-']).filter_map(|p| p.parse().ok()).take(4).collect();
    nums.resize(4, 0);
    let commas = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let dotted = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".");
    let esc = |p: PathBuf| p.display().to_string().replace('\\', "\\\\");

    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {commas}
PRODUCTVERSION {commas}
FILEFLAGSMASK 0x3F
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041204B0"
    BEGIN
      VALUE "CompanyName", "hiwattc"
      VALUE "FileDescription", "Wi-Fi 연결 감시 및 자동 복구 (Wi-Fi Recover)"
      VALUE "FileVersion", "{dotted}"
      VALUE "InternalName", "wifi_recover"
      VALUE "LegalCopyright", "Copyright (c) 2026 hiwattc. Open source: github.com/hiwattc/rust_wifi_recover"
      VALUE "OriginalFilename", "wifi_recover.exe"
      VALUE "ProductName", "Wi-Fi Recover"
      VALUE "ProductVersion", "{ver}"
      VALUE "Comments", "Monitors Wi-Fi and reconnects to configured networks. No admin rights required."
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0412, 1200, 0x0409, 1200
  END
END
"#,
        icon = esc(root.join("assets/app.ico")),
        manifest = esc(root.join("assets/wifi_recover.exe.manifest")),
    );
    let rc_path = out.join("app.rc");
    let res_path = out.join("app.res");
    std::fs::write(&rc_path, rc).unwrap();

    let mut tools: Vec<PathBuf> = vec!["llvm-rc".into(), "rc".into()];
    tools.extend(windows_sdk_rc());
    let ok = tools.iter().any(|tool| {
        Command::new(tool)
            // macOS의 llvm-rc는 '/'로 시작하는 인자를 옵션으로 해석하므로
            // 대시 형식 옵션 + OUT_DIR 기준 상대 경로를 쓴다.
            .current_dir(&out)
            .args(["-c", "65001", "-fo", "app.res", "app.rc"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    });
    if !ok {
        panic!("리소스 컴파일러(llvm-rc 또는 rc.exe)를 찾지 못했습니다. macOS: brew install llvm 후 PATH에 $(brew --prefix llvm)/bin 추가");
    }
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

/// Windows에서 개발자 명령 프롬프트 밖이라 PATH에 rc.exe가 없을 때: Windows SDK 설치 폴더에서 찾는다 (최신 버전 우선).
fn windows_sdk_rc() -> Vec<PathBuf> {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let Ok(dir) = std::fs::read_dir(&base) else { return Vec::new() };
    let mut vers: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.join("x64/rc.exe").exists()).collect();
    vers.sort();
    vers.into_iter().rev().map(|p| p.join("x64/rc.exe")).collect()
}
