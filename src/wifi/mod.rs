//! OS별 Wi-Fi 제어. Windows는 Native Wifi API(wlanapi.dll)를 직접 호출하고,
//! macOS는 기본 내장 도구(networksetup / ipconfig / ifconfig)를 사용한다.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Debug, Clone, PartialEq)]
pub enum LinkStatus {
    /// 무선 어댑터를 찾지 못함 (꺼져 있거나 장치 관리자에서 사용 안 함)
    NoInterface,
    /// 무선 기능(라디오)이 꺼져 있음
    RadioOff,
    Disconnected,
    /// 연결/인증 진행 중
    Connecting,
    Connected {
        /// macOS 14.4+ 는 위치 권한 없이는 SSID를 알려 주지 않아 None일 수 있음
        ssid: Option<String>,
        profile: Option<String>,
        signal: Option<u32>,
    },
}

impl LinkStatus {
    pub fn is_connected(&self) -> bool {
        matches!(self, LinkStatus::Connected { .. })
    }

    /// 연결된 네트워크가 `name`(프로필 이름 또는 SSID)인지. 알 수 없으면 None.
    pub fn connected_to(&self, name: &str) -> Option<bool> {
        match self {
            LinkStatus::Connected { ssid, profile, .. } => {
                if ssid.is_none() && profile.is_none() {
                    return None;
                }
                Some(ssid.as_deref() == Some(name) || profile.as_deref() == Some(name))
            }
            _ => Some(false),
        }
    }

    pub fn label(&self) -> String {
        match self {
            LinkStatus::NoInterface => "무선 어댑터 없음".into(),
            LinkStatus::RadioOff => "Wi-Fi 꺼짐".into(),
            LinkStatus::Disconnected => "연결 끊김".into(),
            LinkStatus::Connecting => "연결 중".into(),
            LinkStatus::Connected { ssid, profile, signal } => {
                let name = ssid.clone().or_else(|| profile.clone()).unwrap_or_else(|| "(이름 비공개)".into());
                match signal {
                    Some(s) => format!("{name} 연결됨 (신호 {s}%)"),
                    None => format!("{name} 연결됨"),
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct VisibleNetwork {
    pub ssid: String,
    /// 이 네트워크에 연결된 저장 프로필 이름 (Windows)
    pub profile: Option<String>,
    pub signal: u32,
}

pub trait WifiBackend: Send {
    /// 어댑터 설명 (로그용)
    fn describe(&mut self) -> String;
    fn status(&mut self) -> Result<LinkStatus, String>;
    /// 주변 네트워크 검색을 요청 (결과는 몇 초 뒤 visible_networks에 반영)
    fn scan(&mut self) -> Result<(), String>;
    /// 주변 네트워크. 이 OS에서 알 수 없으면 None.
    fn visible_networks(&mut self) -> Result<Option<Vec<VisibleNetwork>>, String>;
    /// 저장된 프로필(또는 선호 네트워크) 이름들. 알 수 없으면 None.
    fn saved_profiles(&mut self) -> Result<Option<Vec<String>>, String>;
    fn connect(&mut self, name: &str) -> Result<(), String>;
    fn disconnect(&mut self) -> Result<(), String>;
    /// 소프트웨어 무선 스위치를 켬 (비행기 모드/Wi-Fi 끔 해제)
    fn radio_on(&mut self) -> Result<(), String>;
}

pub fn backend(interface: &str) -> Result<Box<dyn WifiBackend>, String> {
    #[cfg(windows)]
    return Ok(Box::new(windows::WlanBackend::new(interface)?));
    #[cfg(target_os = "macos")]
    return Ok(Box::new(macos::MacBackend::new(interface)?));
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = interface;
        Err("이 OS는 지원하지 않습니다 (Windows / macOS 전용)".into())
    }
}
