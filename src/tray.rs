//! 트레이 아이콘 + 메뉴 (Windows 작업 표시줄 오른쪽 아래 알림 영역 / macOS 메뉴 막대).
//! 감시 스레드가 보낸 상태를 받아 아이콘 색, 툴팁, 메뉴 문구를 바꾼다.

use crate::monitor::{Command, Health, Snapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder};

pub enum UserEvent {
    State(Snapshot),
    Menu(MenuEvent),
}

const RECENT_ROWS: usize = 15;

struct Ui {
    tray: TrayIcon,
    status: MenuItem,
    detail: MenuItem,
    stats: MenuItem,
    recent: Vec<MenuItem>,
    recover: MenuItem,
    pause: CheckMenuItem,
    open_log: MenuItem,
    open_cfg: MenuItem,
    reload: MenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    health: Option<Health>,
}

fn health_word(h: Health) -> &'static str {
    match h {
        Health::Ok => "정상",
        Health::Degraded => "불안정",
        Health::Down => "끊김",
        Health::Recovering => "복구 중",
        Health::Paused => "일시정지",
        Health::Error => "오류",
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

fn open_in_editor(path: &std::path::Path) {
    #[cfg(windows)]
    let r = std::process::Command::new("notepad.exe").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("/usr/bin/open").arg("-t").arg(path).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(path).spawn();
    if let Err(e) = r {
        error!("파일 열기 실패 ({}): {e}", path.display());
    }
}

impl Ui {
    fn build() -> Result<Ui, String> {
        let status = MenuItem::new("상태: 시작 중...", false, None);
        let detail = MenuItem::new(" ", false, None);
        let stats = MenuItem::new("자동 복구 0회", false, None);
        let recent_menu = Submenu::new("최근 기록", true);
        let recent: Vec<MenuItem> = (0..RECENT_ROWS).map(|_| MenuItem::new(" ", false, None)).collect();
        for r in &recent {
            recent_menu.append(r).map_err(|e| e.to_string())?;
        }
        let recover = MenuItem::new("지금 복구 시도", true, None);
        let pause = CheckMenuItem::new("감시 일시정지", true, false, None);
        let open_log = MenuItem::new("로그 파일 열기", true, None);
        let open_cfg = MenuItem::new("설정 파일 열기 (네트워크 목록)", true, None);
        let reload = MenuItem::new("설정 다시 읽기", true, None);
        let autostart = CheckMenuItem::new("로그인 시 자동 실행", true, crate::autostart::is_enabled(), None);
        let quit = MenuItem::new("종료", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &detail,
            &stats,
            &recent_menu,
            &PredefinedMenuItem::separator(),
            &recover,
            &pause,
            &PredefinedMenuItem::separator(),
            &open_log,
            &open_cfg,
            &reload,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Wi-Fi 복구 도우미")
            .with_icon(crate::icons::icon(Health::Paused))
            .build()
            .map_err(|e| format!("트레이 아이콘 생성 실패: {e}"))?;

        Ok(Ui {
            tray,
            status,
            detail,
            stats,
            recent,
            recover,
            pause,
            open_log,
            open_cfg,
            reload,
            autostart,
            quit,
            health: None,
        })
    }

    fn update(&mut self, s: &Snapshot) {
        if self.health != Some(s.health) {
            let _ = self.tray.set_icon(Some(crate::icons::icon(s.health)));
            self.health = Some(s.health);
        }
        self.status.set_text(truncate(&format!("상태: {} - {}", health_word(s.health), s.link), 60));
        self.detail.set_text(if s.detail.is_empty() { " ".to_string() } else { truncate(&s.detail, 70) });
        self.stats.set_text(match &s.last_recovery {
            Some(t) => format!("자동 복구 {}회 (마지막 {t})", s.recoveries),
            None => format!("자동 복구 {}회", s.recoveries),
        });
        // Windows 툴팁은 127자 제한
        let tip = format!("Wi-Fi 복구 도우미\n{}: {}", health_word(s.health), s.link);
        let _ = self.tray.set_tooltip(Some(truncate(&tip, 120)));

        let lines = crate::logger::recent();
        for (i, row) in self.recent.iter().enumerate() {
            // 최신이 위로
            let text = lines.iter().rev().nth(i).map(|l| truncate(l, 90)).unwrap_or_else(|| " ".into());
            row.set_text(text);
        }
    }
}

pub fn run(tx: Sender<Command>, quit: Arc<AtomicBool>, start_monitor: impl FnOnce(tao::event_loop::EventLoopProxy<UserEvent>)) {
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory); // Dock 아이콘 없이 메뉴 막대만
    }

    let proxy = std::sync::Mutex::new(event_loop.create_proxy());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::Menu(e));
        }
    })));
    start_monitor(event_loop.create_proxy());

    let mut ui: Option<Ui> = None;
    let mut pending: Option<Snapshot> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => match Ui::build() {
                Ok(mut u) => {
                    if let Some(s) = pending.take() {
                        u.update(&s);
                    }
                    ui = Some(u);
                }
                Err(e) => {
                    error!("{e}");
                    quit.store(true, Ordering::SeqCst);
                    *control_flow = ControlFlow::Exit;
                }
            },
            Event::UserEvent(UserEvent::State(s)) => match ui.as_mut() {
                Some(u) => u.update(&s),
                None => pending = Some(s),
            },
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(u) = ui.as_ref() else { return };
                let id = e.id();
                if id == u.recover.id() {
                    u.pause.set_checked(false);
                    let _ = tx.send(Command::RecoverNow);
                } else if id == u.pause.id() {
                    let p = u.pause.is_checked();
                    if p {
                        info!("사용자 요청: 감시 일시정지");
                    }
                    let _ = tx.send(Command::SetPaused(p));
                } else if id == u.open_log.id() {
                    open_in_editor(&crate::logger::log_path());
                } else if id == u.open_cfg.id() {
                    open_in_editor(&crate::config::config_path());
                } else if id == u.reload.id() {
                    let _ = tx.send(Command::Reload);
                } else if id == u.autostart.id() {
                    let want = u.autostart.is_checked();
                    match crate::autostart::set(want) {
                        Ok(()) => info!("로그인 시 자동 실행 {}", if want { "켜짐" } else { "꺼짐" }),
                        Err(e) => {
                            error!("자동 실행 설정 실패: {e}");
                            u.autostart.set_checked(!want);
                        }
                    }
                } else if id == u.quit.id() {
                    info!("사용자 요청: 종료");
                    quit.store(true, Ordering::SeqCst);
                    ui = None; // 트레이 아이콘 제거
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}
