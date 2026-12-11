//! Windows: Native Wifi API (wlanapi.dll) 직접 호출.
//! netsh·PowerShell·관리자 권한 없이 일반 사용자 권한으로 동작한다
//! (저장된 프로필로 연결/해제/검색은 일반 사용자에게 허용된 작업).

use super::{LinkStatus, VisibleNetwork, WifiBackend};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WiFi::*;
use windows_sys::core::GUID;

const ERROR_SUCCESS: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_STATE: u32 = 5023;
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;

pub struct WlanBackend {
    handle: HANDLE,
    want: String,
}

// HANDLE은 raw pointer라 자동으로 Send가 아니지만 WLAN 클라이언트 핸들은 스레드 간 사용이 허용된다.
unsafe impl Send for WlanBackend {}

struct Iface {
    guid: GUID,
    desc: String,
    state: WLAN_INTERFACE_STATE,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn ssid_str(s: &DOT11_SSID) -> String {
    let n = (s.uSSIDLength as usize).min(32);
    String::from_utf8_lossy(&s.ucSSID[..n]).into_owned()
}

fn err_text(code: u32) -> String {
    let what = match code {
        5 => "접근 거부(그룹 정책으로 막혔을 수 있음)",
        6 => "잘못된 핸들",
        87 => "잘못된 매개변수",
        1062 => "WLAN AutoConfig 서비스가 실행 중이 아님",
        1168 => "프로필/인터페이스를 찾을 수 없음",
        1169 => "장치 없음",
        1722 => "WLAN 서비스에 연결할 수 없음",
        5023 => "현재 상태에서 할 수 없는 작업",
        _ => "",
    };
    if what.is_empty() { format!("오류 코드 {code}") } else { format!("{what} (코드 {code})") }
}

impl WlanBackend {
    pub fn new(interface: &str) -> Result<Self, String> {
        let mut me = WlanBackend { handle: null_mut(), want: interface.trim().to_lowercase() };
        me.open()?;
        Ok(me)
    }

    fn open(&mut self) -> Result<(), String> {
        self.close();
        let mut ver = 0u32;
        let mut h: HANDLE = null_mut();
        let rc = unsafe { WlanOpenHandle(2, null(), &mut ver, &mut h) };
        if rc != ERROR_SUCCESS {
            return Err(format!("WlanOpenHandle 실패: {}", err_text(rc)));
        }
        self.handle = h;
        Ok(())
    }

    fn close(&mut self) {
        if !self.handle.is_null() {
            unsafe { WlanCloseHandle(self.handle, null()) };
            self.handle = null_mut();
        }
    }

    /// 핸들 문제(서비스 재시작 등)면 한 번 다시 열고 재시도
    fn check(&mut self, rc: u32, what: &str) -> Result<(), String> {
        if rc == ERROR_SUCCESS {
            return Ok(());
        }
        if rc == ERROR_INVALID_HANDLE || rc == RPC_S_SERVER_UNAVAILABLE {
            let _ = self.open();
        }
        Err(format!("{what} 실패: {}", err_text(rc)))
    }

    fn interfaces(&mut self) -> Result<Vec<Iface>, String> {
        if self.handle.is_null() {
            self.open()?;
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        let rc = unsafe { WlanEnumInterfaces(self.handle, null(), &mut list) };
        self.check(rc, "WlanEnumInterfaces")?;
        let mut out = Vec::new();
        unsafe {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).InterfaceInfo.as_ptr();
            for i in 0..n {
                let info = &*first.add(i);
                out.push(Iface {
                    guid: info.InterfaceGuid,
                    desc: from_wide(&info.strInterfaceDescription),
                    state: info.isState,
                });
            }
            WlanFreeMemory(list as *const c_void);
        }
        Ok(out)
    }

    fn iface(&mut self) -> Result<Option<Iface>, String> {
        let list = self.interfaces()?;
        if self.want.is_empty() {
            return Ok(list.into_iter().next());
        }
        let want = self.want.clone();
        Ok(list.into_iter().find(|i| i.desc.to_lowercase().contains(&want)))
    }

    fn need_iface(&mut self) -> Result<Iface, String> {
        self.iface()?.ok_or_else(|| "무선 어댑터를 찾을 수 없음".to_string())
    }

    /// WlanQueryInterface 결과를 T로 복사해 돌려준다.
    fn query<T: Copy>(&mut self, guid: &GUID, op: WLAN_INTF_OPCODE) -> Result<T, u32> {
        let mut size = 0u32;
        let mut data: *mut c_void = null_mut();
        let rc = unsafe { WlanQueryInterface(self.handle, guid, op, null(), &mut size, &mut data, null_mut()) };
        if rc != ERROR_SUCCESS {
            return Err(rc);
        }
        let v = unsafe {
            let v = if (size as usize) >= std::mem::size_of::<T>() { Some(*(data as *const T)) } else { None };
            WlanFreeMemory(data);
            v
        };
        v.ok_or(87)
    }

    fn radio_is_off(&mut self, guid: &GUID) -> bool {
        // WLAN_RADIO_STATE는 크기가 가변이라 앞부분만 직접 읽는다.
        let mut size = 0u32;
        let mut data: *mut c_void = null_mut();
        let rc = unsafe {
            WlanQueryInterface(self.handle, guid, wlan_intf_opcode_radio_state, null(), &mut size, &mut data, null_mut())
        };
        if rc != ERROR_SUCCESS || data.is_null() {
            return false;
        }
        unsafe {
            let n = *(data as *const u32) as usize;
            let phys = (data as *const u8).add(4) as *const WLAN_PHY_RADIO_STATE;
            let max = (size as usize).saturating_sub(4) / std::mem::size_of::<WLAN_PHY_RADIO_STATE>();
            let n = n.min(max);
            let off = n > 0
                && (0..n).all(|i| {
                    let p = &*phys.add(i);
                    p.dot11SoftwareRadioState == dot11_radio_state_off || p.dot11HardwareRadioState == dot11_radio_state_off
                });
            WlanFreeMemory(data);
            off
        }
    }
}

impl Drop for WlanBackend {
    fn drop(&mut self) {
        self.close();
    }
}

impl WifiBackend for WlanBackend {
    fn describe(&mut self) -> String {
        match self.iface() {
            Ok(Some(i)) => i.desc,
            Ok(None) => "무선 어댑터 없음".into(),
            Err(e) => e,
        }
    }

    fn status(&mut self) -> Result<LinkStatus, String> {
        let Some(iface) = self.iface()? else { return Ok(LinkStatus::NoInterface) };
        if self.radio_is_off(&iface.guid) {
            return Ok(LinkStatus::RadioOff);
        }
        #[allow(non_upper_case_globals)]
        Ok(match iface.state {
            wlan_interface_state_connected => {
                match self.query::<WLAN_CONNECTION_ATTRIBUTES>(&iface.guid, wlan_intf_opcode_current_connection) {
                    Ok(a) => LinkStatus::Connected {
                        ssid: Some(ssid_str(&a.wlanAssociationAttributes.dot11Ssid)),
                        profile: Some(from_wide(&a.strProfileName)).filter(|p| !p.is_empty()),
                        signal: Some(a.wlanAssociationAttributes.wlanSignalQuality),
                    },
                    Err(ERROR_INVALID_STATE) => LinkStatus::Disconnected,
                    Err(rc) => return Err(format!("현재 연결 조회 실패: {}", err_text(rc))),
                }
            }
            wlan_interface_state_associating | wlan_interface_state_discovering | wlan_interface_state_authenticating => {
                LinkStatus::Connecting
            }
            _ => LinkStatus::Disconnected,
        })
    }

    fn scan(&mut self) -> Result<(), String> {
        let iface = self.need_iface()?;
        let rc = unsafe { WlanScan(self.handle, &iface.guid, null(), null(), null()) };
        self.check(rc, "WlanScan")
    }

    fn visible_networks(&mut self) -> Result<Option<Vec<VisibleNetwork>>, String> {
        let iface = self.need_iface()?;
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        let rc = unsafe { WlanGetAvailableNetworkList(self.handle, &iface.guid, 0, null(), &mut list) };
        self.check(rc, "WlanGetAvailableNetworkList")?;
        let mut out: Vec<VisibleNetwork> = Vec::new();
        unsafe {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).Network.as_ptr();
            for i in 0..n {
                let net = &*first.add(i);
                if net.dot11BssType != dot11_BSS_type_infrastructure {
                    continue;
                }
                let profile = Some(from_wide(&net.strProfileName)).filter(|p| !p.is_empty());
                out.push(VisibleNetwork { ssid: ssid_str(&net.dot11Ssid), profile, signal: net.wlanSignalQuality });
            }
            WlanFreeMemory(list as *const c_void);
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.signal));
        Ok(Some(out))
    }

    fn saved_profiles(&mut self) -> Result<Option<Vec<String>>, String> {
        let iface = self.need_iface()?;
        let mut list: *mut WLAN_PROFILE_INFO_LIST = null_mut();
        let rc = unsafe { WlanGetProfileList(self.handle, &iface.guid, null(), &mut list) };
        self.check(rc, "WlanGetProfileList")?;
        let mut out = Vec::new();
        unsafe {
            let n = (*list).dwNumberOfItems as usize;
            let first = (*list).ProfileInfo.as_ptr();
            for i in 0..n {
                out.push(from_wide(&(*first.add(i)).strProfileName));
            }
            WlanFreeMemory(list as *const c_void);
        }
        Ok(Some(out))
    }

    fn connect(&mut self, name: &str) -> Result<(), String> {
        let iface = self.need_iface()?;
        let profile = wide(name);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: profile.as_ptr(),
            pDot11Ssid: null_mut(),
            pDesiredBssidList: null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        let rc = unsafe { WlanConnect(self.handle, &iface.guid, &params, null()) };
        self.check(rc, "WlanConnect")
    }

    fn disconnect(&mut self) -> Result<(), String> {
        let iface = self.need_iface()?;
        let rc = unsafe { WlanDisconnect(self.handle, &iface.guid, null()) };
        self.check(rc, "WlanDisconnect")
    }

    fn radio_on(&mut self) -> Result<(), String> {
        let iface = self.need_iface()?;
        let mut last = Ok(());
        // PHY마다 소프트웨어 라디오를 켠다 (하드웨어 스위치는 소프트웨어로 못 켬)
        for phy in 0..4u32 {
            let st = WLAN_PHY_RADIO_STATE {
                dwPhyIndex: phy,
                dot11SoftwareRadioState: dot11_radio_state_on,
                dot11HardwareRadioState: dot11_radio_state_on,
            };
            let rc = unsafe {
                WlanSetInterface(
                    self.handle,
                    &iface.guid,
                    wlan_intf_opcode_radio_state,
                    std::mem::size_of::<WLAN_PHY_RADIO_STATE>() as u32,
                    &st as *const _ as *const c_void,
                    null(),
                )
            };
            if rc == ERROR_SUCCESS {
                return Ok(());
            }
            last = Err(format!("무선 켜기 실패: {}", err_text(rc)));
        }
        last
    }
}
