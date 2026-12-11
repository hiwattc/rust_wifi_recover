//! 실제 통신 확인: TCP 연결 또는 ICMP ping.
//! Windows의 ping은 iphlpapi `IcmpSendEcho`를 직접 호출하므로 관리자 권한·ping.exe·PowerShell이 필요 없다.

use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Probe {
    Tcp { host: String, port: u16 },
    Ping(Ipv4Addr),
}

impl Probe {
    pub fn parse(s: &str) -> Result<Probe, String> {
        let s = s.trim();
        if let Some(rest) = s.strip_prefix("tcp:") {
            let (host, port) = rest.rsplit_once(':').ok_or("형식은 tcp:호스트:포트")?;
            let port: u16 = port.parse().map_err(|_| "포트 번호가 올바르지 않음")?;
            if host.is_empty() {
                return Err("호스트가 비어 있음".into());
            }
            Ok(Probe::Tcp { host: host.trim_matches(['[', ']']).to_string(), port })
        } else if let Some(rest) = s.strip_prefix("ping:") {
            let ip: Ipv4Addr = rest.parse().map_err(|_| "ping은 IPv4 주소만 지원 (예: ping:10.0.0.1)")?;
            Ok(Probe::Ping(ip))
        } else {
            Err("tcp: 또는 ping: 으로 시작해야 함".into())
        }
    }

    pub fn run(&self, timeout: Duration) -> Result<(), String> {
        match self {
            Probe::Tcp { host, port } => {
                let addrs: Vec<SocketAddr> = (host.as_str(), *port)
                    .to_socket_addrs()
                    .map_err(|e| format!("이름 해석 실패: {e}"))?
                    .collect();
                let mut last = String::from("주소 없음");
                for a in addrs {
                    match TcpStream::connect_timeout(&a, timeout) {
                        Ok(_) => return Ok(()),
                        Err(e) => last = e.to_string(),
                    }
                }
                Err(last)
            }
            Probe::Ping(ip) => ping(*ip, timeout),
        }
    }
}

impl std::fmt::Display for Probe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Probe::Tcp { host, port } => write!(f, "tcp:{host}:{port}"),
            Probe::Ping(ip) => write!(f, "ping:{ip}"),
        }
    }
}

/// 설정의 모든 probe를 돌려 정상 여부를 판단. probe가 없으면 항상 정상.
pub fn check_all(probes: &[Probe], mode_all: bool, timeout: Duration) -> Result<(), String> {
    if probes.is_empty() {
        return Ok(());
    }
    let mut errors = Vec::new();
    for p in probes {
        match p.run(timeout) {
            Ok(()) if !mode_all => return Ok(()),
            Ok(()) => {}
            Err(e) => errors.push(format!("{p} 실패({e})")),
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join(", ")) }
}

#[cfg(windows)]
fn ping(ip: Ipv4Addr, timeout: Duration) -> Result<(), String> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    };
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return Err("IcmpCreateFile 실패".into());
        }
        let data = *b"wifi_recover";
        let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 8 + 64];
        // IcmpSendEcho는 네트워크 바이트 순서의 IPv4 주소를 받는다.
        let addr = u32::from_ne_bytes(ip.octets());
        let n = IcmpSendEcho(
            h,
            addr,
            data.as_ptr().cast(),
            data.len() as u16,
            std::ptr::null(),
            reply.as_mut_ptr().cast(),
            reply.len() as u32,
            timeout.as_millis().min(u32::MAX as u128) as u32,
        );
        IcmpCloseHandle(h);
        if n == 0 {
            return Err("응답 없음".into());
        }
        let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        if r.Status == 0 { Ok(()) } else { Err(format!("ICMP 상태 {}", r.Status)) }
    }
}

#[cfg(not(windows))]
fn ping(ip: Ipv4Addr, timeout: Duration) -> Result<(), String> {
    // macOS ping: -W 는 밀리초 단위 대기
    let out = std::process::Command::new("/sbin/ping")
        .args(["-n", "-c", "1", "-W", &timeout.as_millis().max(100).to_string(), &ip.to_string()])
        .output()
        .map_err(|e| format!("ping 실행 실패: {e}"))?;
    if out.status.success() { Ok(()) } else { Err("응답 없음".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_probes() {
        assert_eq!(Probe::parse("tcp:host.local:3389").unwrap(), Probe::Tcp { host: "host.local".into(), port: 3389 });
        assert_eq!(Probe::parse("tcp:[::1]:22").unwrap(), Probe::Tcp { host: "::1".into(), port: 22 });
        assert_eq!(Probe::parse(" ping:10.0.0.1 ").unwrap(), Probe::Ping(Ipv4Addr::new(10, 0, 0, 1)));
        assert!(Probe::parse("ping:gateway").is_err());
        assert!(Probe::parse("http://x").is_err());
        assert!(Probe::parse("tcp:host").is_err());
    }

    #[test]
    fn empty_probes_ok() {
        assert!(check_all(&[], true, Duration::from_millis(10)).is_ok());
    }
}
