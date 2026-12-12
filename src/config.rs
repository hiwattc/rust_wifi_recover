//! 설정 파일(TOML) 읽기/쓰기. 위치: Windows `%APPDATA%\wifi_recover\config.toml`,
//! macOS `~/Library/Application Support/wifi_recover/config.toml`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 복구할 때 위에서부터 순서대로 시도할 네트워크.
    /// Windows: 저장된 Wi-Fi 프로필 이름(대개 SSID와 같음), macOS: SSID.
    pub networks: Vec<String>,
    /// 상태 확인 주기(초).
    pub check_interval_secs: u64,
    /// 연속으로 이 횟수만큼 실패하면 복구를 시작.
    pub fail_threshold: u32,
    /// 연결 명령 후 연결·통신 확인까지 기다리는 최대 시간(초).
    pub connect_timeout_secs: u64,
    /// 복구가 모두 실패했을 때 다음 시도까지 대기 시간의 상한(초). 30초부터 두 배씩 늘어남.
    pub retry_backoff_max_secs: u64,
    /// 사용할 무선 어댑터. 비우면 자동(Windows: 첫 무선 어댑터 / 이름 일부로 지정 가능, macOS: en0 같은 장치명).
    pub interface: String,
    /// 통신 확인 대상. "tcp:호스트:포트" 또는 "ping:IPv4". 비우면 Wi-Fi 연결 여부만 확인.
    pub probes: Vec<String>,
    /// probes 중 하나라도 성공하면 정상("any") / 모두 성공해야 정상("all").
    pub probe_mode: String,
    /// 각 probe의 제한 시간(밀리초).
    pub probe_timeout_ms: u64,
    /// true면 networks 목록에 없는 네트워크에 붙어 있어도 비정상으로 보고 목록의 네트워크로 옮김.
    pub only_listed_networks: bool,
    /// 이 도구가 실행 중인 동안 절전(시스템 대기) 진입을 막음.
    pub prevent_sleep: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            networks: Vec::new(),
            check_interval_secs: 10,
            fail_threshold: 3,
            connect_timeout_secs: 25,
            retry_backoff_max_secs: 300,
            interface: String::new(),
            probes: Vec::new(),
            probe_mode: "any".into(),
            probe_timeout_ms: 2000,
            only_listed_networks: false,
            prevent_sleep: true,
        }
    }
}

pub const TEMPLATE: &str = r#"# wifi_recover 설정
# 바꾼 뒤 트레이 메뉴의 "설정 다시 읽기"를 누르면 바로 반영됩니다.

# 연결이 끊기면 위에서부터 순서대로 연결을 시도할 Wi-Fi 목록.
# Windows: 이 PC에 저장된 Wi-Fi 프로필 이름(보통 SSID와 같음).
#          한 번이라도 수동으로 연결해 저장된 네트워크여야 합니다(회사 인증서/802.1X 포함).
#          `wifi_recover --list` 로 저장된 프로필과 주변 네트워크를 볼 수 있습니다.
# macOS:   SSID (키체인에 암호가 저장된 네트워크)
# 비워 두면 마지막으로 정상 연결됐던 네트워크(자동으로 기억)로 복구를 시도합니다.
networks = [
  # "CORP-WIFI",
  # "CORP-WIFI-5G",
]

# 상태 확인 주기(초)
check_interval_secs = 10
# 연속 실패 몇 번이면 복구를 시작할지 (10초 x 3 = 약 30초 끊김 후 복구)
fail_threshold = 3
# 연결 명령 후 연결·통신 확인까지 기다리는 최대 시간(초)
connect_timeout_secs = 25
# 복구가 전부 실패하면 30초 -> 60초 -> ... 이 값(초)까지 간격을 늘려 재시도
retry_backoff_max_secs = 300

# 무선 어댑터. 비우면 자동 선택. (Windows: 어댑터 설명 일부, 예 "Intel")
interface = ""

# Wi-Fi에 붙어 있어도 실제 통신이 안 되는 경우(DHCP 실패, AP 먹통)를 잡기 위한 확인 대상.
# "tcp:호스트:포트" 또는 "ping:IPv4주소". 사내 게이트웨이나 원격접속 서버를 넣는 것을 권장합니다.
# 비워 두면 Wi-Fi 연결 여부만 봅니다.
probes = [
  # "ping:10.0.0.1",
  # "tcp:intranet.example.com:443",
]
probe_mode = "any"      # "any": 하나라도 성공하면 정상, "all": 모두 성공해야 정상
probe_timeout_ms = 2000

# true면 목록에 없는 네트워크(예: 게스트망)에 붙어 있어도 목록의 네트워크로 옮깁니다.
only_listed_networks = false

# 실행 중 PC가 절전 모드로 들어가지 않게 막기 (원격 접속용 PC라면 true 권장)
prevent_sleep = true
"#;

pub fn app_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support"))
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".config"))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wifi_recover")
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.toml")
}

/// 설정을 읽는다. 파일이 없으면 주석 달린 기본 파일을 만든다.
pub fn load() -> Result<Config, String> {
    let path = config_path();
    if !path.exists() {
        std::fs::create_dir_all(app_dir()).map_err(|e| format!("설정 폴더 생성 실패: {e}"))?;
        std::fs::write(&path, TEMPLATE).map_err(|e| format!("기본 설정 파일 생성 실패: {e}"))?;
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("설정 파일 읽기 실패 ({}): {e}", path.display()))?;
    let mut cfg: Config = toml::from_str(&text).map_err(|e| format!("설정 파일 형식 오류: {e}"))?;
    cfg.networks.retain(|n| !n.trim().is_empty());
    cfg.check_interval_secs = cfg.check_interval_secs.max(2);
    cfg.fail_threshold = cfg.fail_threshold.max(1);
    cfg.connect_timeout_secs = cfg.connect_timeout_secs.clamp(5, 300);
    cfg.retry_backoff_max_secs = cfg.retry_backoff_max_secs.max(30);
    cfg.probe_timeout_ms = cfg.probe_timeout_ms.clamp(200, 30_000);
    for p in &cfg.probes {
        crate::probe::Probe::parse(p).map_err(|e| format!("probes 항목 '{p}' 오류: {e}"))?;
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_to_defaults() {
        let cfg: Config = toml::from_str(TEMPLATE).unwrap();
        assert!(cfg.networks.is_empty());
        assert_eq!(cfg.check_interval_secs, 10);
        assert!(cfg.prevent_sleep);
    }

    #[test]
    fn partial_config_uses_defaults() {
        let cfg: Config = toml::from_str("networks = [\"A\", \"B\"]").unwrap();
        assert_eq!(cfg.networks, vec!["A", "B"]);
        assert_eq!(cfg.fail_threshold, 3);
    }
}
