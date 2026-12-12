//! 감시 루프: 주기적으로 Wi-Fi 상태 + 통신 확인 → 연속 실패 시 목록의 네트워크로 복구 시도.

use crate::config::Config;
use crate::probe::{self, Probe};
use crate::wifi::{self, LinkStatus, WifiBackend};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// 정상
    Ok,
    /// 실패가 감지되었지만 아직 기준 횟수 미만
    Degraded,
    /// 끊김 (복구 대기 중)
    Down,
    Recovering,
    Paused,
    /// 설정·어댑터 오류
    Error,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub health: Health,
    pub link: String,
    pub detail: String,
    pub recoveries: u32,
    pub last_recovery: Option<String>,
}

pub enum Command {
    RecoverNow,
    SetPaused(bool),
    Reload,
}

pub type Notify = Box<dyn Fn(Snapshot) + Send>;

const INITIAL_BACKOFF: Duration = Duration::from_secs(30);

pub struct Monitor {
    cfg: Config,
    probes: Vec<Probe>,
    backend: Option<Box<dyn WifiBackend>>,
    notify: Notify,
    quit: Arc<AtomicBool>,
    paused: bool,
    fails: u32,
    backoff: Duration,
    next_attempt: Option<Instant>,
    recoveries: u32,
    last_recovery: Option<String>,
    last_health: Option<Health>,
    last_link: String,
    /// 마지막으로 정상(통신 확인까지 성공) 연결됐던 네트워크. networks가 비었을 때 복구 대상으로 사용.
    last_good: Option<String>,
    _power: crate::power::KeepAwake,
}

impl Monitor {
    pub fn new(cfg: Config, notify: Notify, quit: Arc<AtomicBool>) -> Self {
        let mut m = Monitor {
            probes: Vec::new(),
            backend: None,
            notify,
            quit,
            paused: false,
            fails: 0,
            backoff: INITIAL_BACKOFF,
            next_attempt: None,
            recoveries: 0,
            last_recovery: None,
            last_health: None,
            last_link: String::new(),
            last_good: load_last_good(),
            _power: crate::power::KeepAwake::none(),
            cfg: Config::default(),
        };
        m.apply_config(cfg);
        m
    }

    fn apply_config(&mut self, cfg: Config) {
        self.probes = cfg.probes.iter().filter_map(|p| Probe::parse(p).ok()).collect();
        self._power = crate::power::KeepAwake::none(); // 기존 해제 후 다시 설정
        if cfg.prevent_sleep {
            self._power = crate::power::KeepAwake::start();
        }
        self.backend = match wifi::backend(&cfg.interface) {
            Ok(mut b) => {
                info!("무선 어댑터: {}", b.describe());
                Some(b)
            }
            Err(e) => {
                error!("Wi-Fi 제어 초기화 실패: {e}");
                None
            }
        };
        if cfg.networks.is_empty() {
            match &self.last_good {
                Some(n) => info!("networks 목록이 비어 있어 마지막 정상 연결 네트워크 '{n}' 을(를) 복구 대상으로 사용합니다"),
                None => info!("networks 목록이 비어 있습니다. 정상 연결되면 그 네트워크를 자동으로 복구 대상으로 기억합니다"),
            }
        } else {
            info!("복구 대상(우선순위 순): {}", cfg.networks.join(", "));
            if let Some(b) = self.backend.as_mut()
                && let Ok(Some(saved)) = b.saved_profiles() {
                    for n in &cfg.networks {
                        if !saved.iter().any(|s| s == n) {
                            warn!("'{n}' 은(는) 이 PC에 저장된 Wi-Fi 프로필이 아닙니다. 한 번 수동으로 연결해 저장해 두세요.");
                        }
                    }
                }
        }
        if !self.probes.is_empty() {
            info!(
                "통신 확인 대상({}): {}",
                if cfg.probe_mode == "all" { "모두 성공" } else { "하나라도 성공" },
                self.probes.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ")
            );
        }
        self.cfg = cfg;
        self.fails = 0;
        self.backoff = INITIAL_BACKOFF;
        self.next_attempt = None;
    }

    /// 복구할 때 시도할 네트워크: 설정의 networks, 비어 있으면 마지막 정상 연결 네트워크
    fn targets(&self) -> Vec<String> {
        if !self.cfg.networks.is_empty() {
            return self.cfg.networks.clone();
        }
        self.last_good.iter().cloned().collect()
    }

    /// 정상 연결된 네트워크 이름을 기억 (Windows는 WlanConnect에 쓰는 프로필 이름 우선)
    fn remember(&mut self, st: &LinkStatus) {
        let LinkStatus::Connected { ssid, profile, .. } = st else { return };
        let Some(name) = profile.clone().or_else(|| ssid.clone()).filter(|n| !n.is_empty()) else { return };
        if self.last_good.as_deref() == Some(name.as_str()) {
            return;
        }
        if self.cfg.networks.is_empty() {
            info!("'{name}' 을(를) 마지막 정상 연결 네트워크로 기억합니다 (networks가 비어 있을 때 복구 대상)");
        }
        if let Err(e) = std::fs::write(last_good_path(), &name) {
            warn!("마지막 정상 연결 네트워크 저장 실패: {e}");
        }
        self.last_good = Some(name);
    }

    fn publish(&mut self, health: Health, link: String, detail: String) {
        if self.last_health != Some(health) || self.last_link != link {
            let msg = if detail.is_empty() { link.clone() } else { format!("{link} - {detail}") };
            match health {
                Health::Ok => info!("상태: 정상 / {msg}"),
                Health::Paused => info!("상태: 일시정지"),
                Health::Recovering => {}
                _ => warn!("상태: {msg}"),
            }
        }
        self.last_health = Some(health);
        self.last_link = link.clone();
        (self.notify)(Snapshot {
            health,
            link,
            detail,
            recoveries: self.recoveries,
            last_recovery: self.last_recovery.clone(),
        });
    }

    fn quitting(&self) -> bool {
        self.quit.load(Ordering::SeqCst)
    }

    /// 지정 시간 동안 기다리되 종료 요청이 오면 바로 빠져나옴
    fn sleep(&self, d: Duration) {
        let end = Instant::now() + d;
        while !self.quitting() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(200).min(end - Instant::now()));
        }
    }

    fn probe_timeout(&self) -> Duration {
        Duration::from_millis(self.cfg.probe_timeout_ms)
    }

    /// 현재 상태 점검: (정상 여부, 링크 표시, 상세)
    fn check(&mut self) -> (bool, LinkStatus, String) {
        let Some(b) = self.backend.as_mut() else {
            return (false, LinkStatus::NoInterface, "Wi-Fi 제어 초기화 실패".into());
        };
        let st = match b.status() {
            Ok(s) => s,
            Err(e) => return (false, LinkStatus::Disconnected, e),
        };
        if !st.is_connected() {
            return (false, st, String::new());
        }
        if self.cfg.only_listed_networks && !self.cfg.networks.is_empty() {
            let listed = self.cfg.networks.iter().any(|n| st.connected_to(n) != Some(false));
            if !listed {
                return (false, st, "목록에 없는 네트워크에 연결됨".into());
            }
        }
        match probe::check_all(&self.probes, self.cfg.probe_mode == "all", self.probe_timeout()) {
            Ok(()) => (true, st, String::new()),
            Err(e) => (false, st, format!("통신 확인 실패: {e}")),
        }
    }

    pub fn run(mut self, rx: Receiver<Command>) {
        info!("감시 시작 (확인 주기 {}초, 연속 {}회 실패 시 복구)", self.cfg.check_interval_secs, self.cfg.fail_threshold);
        let mut force = false;
        loop {
            if self.quitting() {
                break;
            }
            if self.paused {
                self.publish(Health::Paused, "일시정지됨".into(), String::new());
            } else {
                let (ok, st, detail) = self.check();
                if ok {
                    if self.fails >= self.cfg.fail_threshold {
                        info!("연결이 회복되었습니다: {}", st.label());
                    }
                    self.remember(&st);
                    self.fails = 0;
                    self.backoff = INITIAL_BACKOFF;
                    self.next_attempt = None;
                    self.publish(Health::Ok, st.label(), String::new());
                } else {
                    self.fails = self.fails.saturating_add(1);
                    let due = self.next_attempt.is_none_or(|t| Instant::now() >= t);
                    if force || (self.fails >= self.cfg.fail_threshold && due) {
                        if self.backend.is_none() {
                            // 어댑터 초기화 실패: 다시 시도해 본다
                            self.backend = wifi::backend(&self.cfg.interface).ok();
                        }
                        let reason = if detail.is_empty() { st.label() } else { format!("{} / {detail}", st.label()) };
                        let ok = self.recover(&st, &reason);
                        if ok {
                            self.fails = 0;
                            self.backoff = INITIAL_BACKOFF;
                            self.next_attempt = None;
                        } else {
                            self.next_attempt = Some(Instant::now() + self.backoff);
                            warn!("복구 실패. {}초 후 다시 시도합니다.", self.backoff.as_secs());
                            self.backoff = (self.backoff * 2).min(Duration::from_secs(self.cfg.retry_backoff_max_secs));
                        }
                        force = false;
                        continue; // 바로 다시 점검
                    }
                    let health = if self.backend.is_none() {
                        Health::Error
                    } else if self.fails >= self.cfg.fail_threshold {
                        Health::Down
                    } else {
                        Health::Degraded
                    };
                    let mut d = detail;
                    if let Some(t) = self.next_attempt {
                        let left = t.saturating_duration_since(Instant::now()).as_secs();
                        d = format!("{d}{}다음 복구 시도 {left}초 후", if d.is_empty() { "" } else { " / " });
                    } else if self.fails < self.cfg.fail_threshold {
                        d = format!("{d}{}실패 {}/{}", if d.is_empty() { "" } else { " / " }, self.fails, self.cfg.fail_threshold);
                    }
                    self.publish(health, st.label(), d);
                }
            }

            match rx.recv_timeout(Duration::from_secs(self.cfg.check_interval_secs)) {
                Ok(Command::RecoverNow) => {
                    info!("사용자 요청: 지금 복구 시도");
                    self.paused = false;
                    force = true;
                }
                Ok(Command::SetPaused(p)) => {
                    self.paused = p;
                    self.fails = 0;
                    self.next_attempt = None;
                    if !p {
                        info!("감시 재개");
                    }
                }
                Ok(Command::Reload) => match crate::config::load() {
                    Ok(cfg) => {
                        info!("설정을 다시 읽었습니다");
                        self.apply_config(cfg);
                    }
                    Err(e) => error!("설정 다시 읽기 실패 (기존 설정 유지): {e}"),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        info!("감시 종료");
    }

    /// 복구 시도. 성공하면 true.
    fn recover(&mut self, before: &LinkStatus, reason: &str) -> bool {
        warn!("복구 시작 (원인: {reason})");
        self.publish(Health::Recovering, "복구 중...".into(), reason.to_string());
        let Some(mut b) = self.backend.take() else {
            error!("무선 어댑터를 사용할 수 없어 복구할 수 없습니다");
            return false;
        };
        let ok = self.recover_with(b.as_mut(), before);
        self.backend = Some(b);
        if ok {
            self.recoveries += 1;
            self.last_recovery = Some(chrono::Local::now().format("%m-%d %H:%M:%S").to_string());
        }
        ok
    }

    fn recover_with(&mut self, b: &mut dyn WifiBackend, before: &LinkStatus) -> bool {
        match before {
            LinkStatus::NoInterface => {
                error!("무선 어댑터가 보이지 않습니다 (장치 사용 안 함/드라이버 문제). 소프트웨어로 복구할 수 없습니다.");
                return false;
            }
            LinkStatus::RadioOff => {
                info!("Wi-Fi가 꺼져 있어 켭니다");
                match b.radio_on() {
                    Ok(()) => self.sleep(Duration::from_secs(4)),
                    Err(e) => warn!("{e}"),
                }
            }
            _ => {}
        }

        if self.targets().is_empty() {
            warn!("복구 대상이 없습니다 (networks 비어 있고 정상 연결 기록도 없음). 주변 검색만 요청합니다 (OS 자동 연결에 맡김)");
            let _ = b.scan();
            return false;
        }

        // 연결은 되어 있는데 통신이 안 되는 경우: 끊고 다시 붙는다
        if before.is_connected() {
            info!("현재 연결을 끊고 다시 연결합니다");
            if let Err(e) = b.disconnect() {
                warn!("연결 해제 실패: {e}");
            }
            self.sleep(Duration::from_secs(2));
        }

        if let Err(e) = b.scan() {
            warn!("주변 네트워크 검색 실패: {e}");
        } else {
            self.sleep(Duration::from_secs(4));
        }
        let order = self.candidate_order(b);

        for name in order {
            if self.quitting() {
                return false;
            }
            info!("'{name}' 연결 시도");
            self.publish(Health::Recovering, format!("'{name}' 연결 중..."), String::new());
            if let Err(e) = b.connect(&name) {
                warn!("'{name}' 연결 요청 실패: {e}");
                continue;
            }
            if self.wait_connected(b, &name) {
                info!("복구 성공: '{name}'");
                return true;
            }
        }
        false
    }

    /// 목록 순서를 유지하되, 검색 결과에 보이는 네트워크를 먼저, 안 보이는 것(숨김 SSID일 수 있음)은 뒤에.
    fn candidate_order(&self, b: &mut dyn WifiBackend) -> Vec<String> {
        let visible = match b.visible_networks() {
            Ok(v) => v,
            Err(e) => {
                warn!("주변 네트워크 목록 조회 실패: {e}");
                None
            }
        };
        let Some(visible) = visible.filter(|v| !v.is_empty()) else {
            return self.targets();
        };
        let mut seen = Vec::new();
        let mut unseen = Vec::new();
        for n in &self.targets() {
            match visible.iter().find(|v| v.profile.as_deref() == Some(n) || v.ssid == *n) {
                Some(v) => seen.push((n.clone(), v.signal)),
                None => unseen.push(n.clone()),
            }
        }
        if !seen.is_empty() {
            info!(
                "주변에서 보이는 대상: {}",
                seen.iter().map(|(n, s)| format!("{n}({s}%)")).collect::<Vec<_>>().join(", ")
            );
        }
        if !unseen.is_empty() {
            info!("주변에서 보이지 않는 대상(마지막에 시도): {}", unseen.join(", "));
        }
        seen.into_iter().map(|(n, _)| n).chain(unseen).collect()
    }

    fn wait_connected(&mut self, b: &mut dyn WifiBackend, name: &str) -> bool {
        let deadline = Instant::now() + Duration::from_secs(self.cfg.connect_timeout_secs);
        let mut associated = false;
        while Instant::now() < deadline && !self.quitting() {
            self.sleep(Duration::from_secs(1));
            let st = match b.status() {
                Ok(s) => s,
                Err(_) => continue,
            };
            if !st.is_connected() {
                continue;
            }
            if st.connected_to(name) == Some(false) {
                // OS가 다른 네트워크에 붙였다: 그 네트워크로도 통신이 되면 성공으로 본다
                if self.cfg.only_listed_networks && !self.cfg.networks.iter().any(|n| st.connected_to(n) != Some(false)) {
                    continue;
                }
            }
            if !associated {
                info!("연결됨: {} - 통신 확인 중", st.label());
                associated = true;
            }
            match probe::check_all(&self.probes, self.cfg.probe_mode == "all", self.probe_timeout()) {
                Ok(()) => return true,
                Err(_) => self.sleep(Duration::from_secs(1)), // DHCP 대기
            }
        }
        warn!(
            "'{name}' {}초 안에 {}",
            self.cfg.connect_timeout_secs,
            if associated { "통신 확인 실패" } else { "연결되지 않음" }
        );
        false
    }
}

fn last_good_path() -> std::path::PathBuf {
    crate::config::app_dir().join("last_network.txt")
}

fn load_last_good() -> Option<String> {
    std::fs::read_to_string(last_good_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
