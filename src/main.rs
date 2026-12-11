// 배포(release) 빌드에서는 콘솔 창 없이 트레이로만 실행
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod config;
mod icons;
#[macro_use]
mod logger;
mod monitor;
mod power;
mod probe;
mod tray;
mod wifi;

use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use std::time::Duration;

const HELP: &str = "wifi_recover - Wi-Fi 연결 감시 / 자동 복구

사용법:
  wifi_recover            트레이 아이콘으로 실행 (기본)
  wifi_recover --console  트레이 없이 콘솔에서 실행 (로그를 화면에도 출력, Ctrl+C로 종료)
  wifi_recover --list     무선 어댑터, 현재 연결, 저장된 프로필, 주변 네트워크 출력
  wifi_recover --help

설정 파일: ";

#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
#[cfg(not(windows))]
fn attach_console() {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);

    if flag("--help") || flag("-h") || flag("/?") {
        attach_console();
        println!("{HELP}{}", config::config_path().display());
        return;
    }
    if flag("--list") {
        attach_console();
        list();
        return;
    }
    let console = flag("--console");
    if console {
        attach_console();
    }

    logger::init(console);

    // 중복 실행 방지: 잠금 파일을 프로세스가 끝날 때까지 쥐고 있는다
    let lock_path = config::app_dir().join("instance.lock");
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path);
    let _lock = match lock {
        Ok(f) => match f.try_lock() {
            Ok(()) => f,
            Err(_) => {
                println!("이미 실행 중입니다.");
                return;
            }
        },
        Err(e) => {
            error!("잠금 파일 열기 실패: {e}");
            return;
        }
    };

    info!("==== wifi_recover {} 시작 ====", env!("CARGO_PKG_VERSION"));
    let cfg = match config::load() {
        Ok(c) => c,
        Err(e) => {
            error!("{e} → 기본값으로 실행합니다");
            config::Config::default()
        }
    };
    info!("설정 파일: {}", config::config_path().display());
    info!("로그 파일: {}", logger::log_path().display());

    let quit = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<monitor::Command>();

    if console {
        let notify: monitor::Notify = Box::new(|_| {});
        // tx를 살려 두어야 감시 루프가 끝나지 않는다
        let _keep = tx;
        monitor::Monitor::new(cfg, notify, quit).run(rx);
        return;
    }

    let q = quit.clone();
    tray::run(tx, quit, move |proxy| {
        std::thread::Builder::new()
            .name("monitor".into())
            .spawn(move || {
                let notify: monitor::Notify = Box::new(move |s| {
                    let _ = proxy.send_event(tray::UserEvent::State(s));
                });
                monitor::Monitor::new(cfg, notify, q).run(rx);
            })
            .expect("감시 스레드 시작");
    });
}

fn list() {
    let cfg = config::load().unwrap_or_else(|e| {
        println!("(설정 파일 오류: {e})");
        config::Config::default()
    });
    println!("설정 파일: {}", config::config_path().display());
    println!("로그 파일: {}", logger::log_path().display());
    let mut b = match wifi::backend(&cfg.interface) {
        Ok(b) => b,
        Err(e) => {
            println!("Wi-Fi 제어 초기화 실패: {e}");
            return;
        }
    };
    println!("\n무선 어댑터: {}", b.describe());
    match b.status() {
        Ok(s) => println!("현재 상태: {}", s.label()),
        Err(e) => println!("현재 상태 조회 실패: {e}"),
    }
    match b.saved_profiles() {
        Ok(Some(p)) => {
            println!("\n저장된 프로필 ({}개):", p.len());
            for n in p {
                let mark = if cfg.networks.contains(&n) { "  [복구 대상]" } else { "" };
                println!("  {n}{mark}");
            }
        }
        Ok(None) => {}
        Err(e) => println!("저장된 프로필 조회 실패: {e}"),
    }
    if b.scan().is_ok() {
        println!("\n주변 네트워크 검색 중...");
        std::thread::sleep(Duration::from_secs(4));
    }
    match b.visible_networks() {
        Ok(Some(v)) => {
            println!("주변 네트워크 ({}개):", v.len());
            for n in v {
                let prof = n.profile.map(|p| format!("  (저장된 프로필: {p})")).unwrap_or_default();
                println!("  {:3}%  {}{prof}", n.signal, n.ssid);
            }
        }
        Ok(None) => println!("(이 OS에서는 주변 네트워크 목록을 제공하지 않습니다)"),
        Err(e) => println!("주변 네트워크 조회 실패: {e}"),
    }
    if !cfg.networks.is_empty() {
        println!("\n설정된 복구 대상: {}", cfg.networks.join(", "));
    }
}
