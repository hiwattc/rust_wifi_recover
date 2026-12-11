//! 로그인 시 자동 실행.
//! Windows: HKCU\Software\Microsoft\Windows\CurrentVersion\Run (현재 사용자, 관리자 권한 불필요)
//! macOS: ~/Library/LaunchAgents/com.wifi-recover.agent.plist

#[cfg_attr(not(windows), allow(dead_code))]
const NAME: &str = "wifi_recover";

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.display().to_string()).map_err(|e| format!("실행 파일 경로 확인 실패: {e}"))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::*;

    const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(write: bool) -> Result<HKEY, String> {
        let mut h: HKEY = null_mut();
        let access = if write { KEY_SET_VALUE | KEY_QUERY_VALUE } else { KEY_QUERY_VALUE };
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w(KEY).as_ptr(), 0, access, &mut h) };
        if rc != 0 { Err(format!("레지스트리 열기 실패 (코드 {rc})")) } else { Ok(h) }
    }

    pub fn is_enabled() -> bool {
        let Ok(h) = open(false) else { return false };
        let rc = unsafe { RegQueryValueExW(h, w(NAME).as_ptr(), null(), null_mut(), null_mut(), null_mut()) };
        unsafe { RegCloseKey(h) };
        rc == 0
    }

    pub fn set(enable: bool) -> Result<(), String> {
        let h = open(true)?;
        let rc = if enable {
            let val = w(&format!("\"{}\"", exe()?));
            unsafe { RegSetValueExW(h, w(NAME).as_ptr(), 0, REG_SZ, val.as_ptr().cast(), (val.len() * 2) as u32) }
        } else {
            unsafe { RegDeleteValueW(h, w(NAME).as_ptr()) }
        };
        unsafe { RegCloseKey(h) };
        if rc != 0 && !(rc == 2 && !enable) { Err(format!("레지스트리 쓰기 실패 (코드 {rc})")) } else { Ok(()) }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::path::PathBuf;

    fn plist() -> PathBuf {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/LaunchAgents/com.wifi-recover.agent.plist")
    }

    pub fn is_enabled() -> bool {
        plist().exists()
    }

    pub fn set(enable: bool) -> Result<(), String> {
        let p = plist();
        if !enable {
            return match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let exe = exe()?.replace('&', "&amp;").replace('<', "&lt;");
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.wifi-recover.agent</string>
  <key>ProgramArguments</key><array><string>{exe}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
        );
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, body).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn is_enabled() -> bool {
        false
    }
    pub fn set(_: bool) -> Result<(), String> {
        Err("지원하지 않는 OS".into())
    }
}

pub use imp::{is_enabled, set};
