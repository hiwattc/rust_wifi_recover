//! 실행 중 시스템 절전 방지.
//! Windows: SetThreadExecutionState (이 값을 설정한 스레드가 살아 있는 동안 유효 → 감시 스레드에서 호출)
//! macOS: `caffeinate -i -w <pid>` 보조 프로세스

pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
    #[cfg(windows)]
    active: bool,
}

impl KeepAwake {
    pub fn none() -> Self {
        KeepAwake {
            #[cfg(target_os = "macos")]
            child: None,
            #[cfg(windows)]
            active: false,
        }
    }

    pub fn start() -> Self {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
            let prev = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            if prev == 0 {
                crate::warn!("절전 방지 설정 실패");
            } else {
                crate::info!("절전 방지 켜짐 (화면은 꺼질 수 있지만 시스템은 대기 모드로 가지 않음)");
            }
            KeepAwake { active: prev != 0 }
        }
        #[cfg(target_os = "macos")]
        {
            let child = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn();
            match child {
                Ok(c) => {
                    crate::info!("절전 방지 켜짐 (caffeinate)");
                    KeepAwake { child: Some(c) }
                }
                Err(e) => {
                    crate::warn!("절전 방지 실패: {e}");
                    KeepAwake { child: None }
                }
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        KeepAwake {}
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.active {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
        #[cfg(target_os = "macos")]
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
