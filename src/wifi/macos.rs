//! macOS: 기본 내장 명령(networksetup / ipconfig / ifconfig) 사용.
//! macOS 14.4+ 는 위치 권한 없이 SSID를 숨기므로(<redacted>), 연결 여부는 링크 상태와 IPv4 주소로 판단한다.

use super::{LinkStatus, VisibleNetwork, WifiBackend};
use std::process::Command;

pub struct MacBackend {
    dev: String,
}

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| format!("{cmd} 실행 실패: {e}"))?;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(s)
}

fn detect_wifi_device() -> Result<String, String> {
    let out = run("/usr/sbin/networksetup", &["-listallhardwareports"])?;
    let mut lines = out.lines();
    while let Some(l) = lines.next() {
        if (l.trim() == "Hardware Port: Wi-Fi" || l.trim() == "Hardware Port: AirPort")
            && let Some(d) = lines.next().and_then(|d| d.trim().strip_prefix("Device:")) {
                return Ok(d.trim().to_string());
            }
    }
    Err("Wi-Fi 장치를 찾을 수 없음".into())
}

impl MacBackend {
    pub fn new(interface: &str) -> Result<Self, String> {
        let dev = if interface.trim().is_empty() { detect_wifi_device()? } else { interface.trim().to_string() };
        Ok(Self { dev })
    }

    fn ssid(&self) -> Option<String> {
        if let Ok(o) = run("/usr/sbin/networksetup", &["-getairportnetwork", &self.dev])
            && let Some(s) = o.lines().find_map(|l| l.strip_prefix("Current Wi-Fi Network: ")) {
                return Some(s.trim().to_string());
            }
        let o = run("/usr/sbin/ipconfig", &["getsummary", &self.dev]).ok()?;
        o.lines()
            .find_map(|l| l.trim().strip_prefix("SSID : "))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "<redacted>")
    }
}

impl WifiBackend for MacBackend {
    fn describe(&mut self) -> String {
        format!("Wi-Fi ({})", self.dev)
    }

    fn status(&mut self) -> Result<LinkStatus, String> {
        let power = run("/usr/sbin/networksetup", &["-getairportpower", &self.dev])?;
        if power.contains("is not a Wi-Fi interface") || power.contains("Error") {
            return Ok(LinkStatus::NoInterface);
        }
        if power.trim_end().ends_with("Off") {
            return Ok(LinkStatus::RadioOff);
        }
        let ifc = run("/sbin/ifconfig", &[&self.dev])?;
        let active = ifc.contains("status: active");
        let has_ip = ifc.lines().any(|l| {
            let l = l.trim();
            l.starts_with("inet ") && !l.starts_with("inet 169.254.")
        });
        Ok(match (active, has_ip) {
            (true, true) => LinkStatus::Connected { ssid: self.ssid(), profile: None, signal: None },
            (true, false) => LinkStatus::Connecting,
            _ => LinkStatus::Disconnected,
        })
    }

    fn scan(&mut self) -> Result<(), String> {
        Ok(()) // macOS 14.4+ 에서는 airport 명령이 없어 검색 불가: 목록 순서대로 바로 시도
    }

    fn visible_networks(&mut self) -> Result<Option<Vec<VisibleNetwork>>, String> {
        Ok(None)
    }

    fn saved_profiles(&mut self) -> Result<Option<Vec<String>>, String> {
        let o = run("/usr/sbin/networksetup", &["-listpreferredwirelessnetworks", &self.dev])?;
        Ok(Some(o.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()))
    }

    fn connect(&mut self, name: &str) -> Result<(), String> {
        // 키체인에 저장된 암호를 사용. 성공 시 출력 없음.
        let o = run("/usr/sbin/networksetup", &["-setairportnetwork", &self.dev, name])?;
        let o = o.trim();
        if o.is_empty() { Ok(()) } else { Err(o.to_string()) }
    }

    fn disconnect(&mut self) -> Result<(), String> {
        // 연결만 끊는 공개 명령이 없어 무선을 껐다 켠다.
        run("/usr/sbin/networksetup", &["-setairportpower", &self.dev, "off"])?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        run("/usr/sbin/networksetup", &["-setairportpower", &self.dev, "on"])?;
        Ok(())
    }

    fn radio_on(&mut self) -> Result<(), String> {
        let o = run("/usr/sbin/networksetup", &["-setairportpower", &self.dev, "on"])?;
        if o.trim().is_empty() { Ok(()) } else { Err(o.trim().to_string()) }
    }
}
