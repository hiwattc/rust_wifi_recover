# wifi_recover

Wi-Fi 연결을 감시하다가 끊기면 **지정한 Wi-Fi 목록에서 순서대로 다시 연결**하는 트레이 도구 (Windows / macOS).
회사 노트북에 원격 접속하려는데 Wi-Fi가 끊겨 있는 상황을 막기 위한 용도.

- **PowerShell·netsh·관리자 권한 불필요** — Windows Native Wifi API(`wlanapi.dll`)를 Rust에서 직접 호출
- 단일 exe (약 750 KB, VC++ 런타임 불필요, 설치 없음)
- exe에 버전 정보·아이콘·manifest(`asInvoker`: 관리자 권한 요청 안 함) 포함, 코드 서명(현재 자체서명 → [docs/SIGNING.md](docs/SIGNING.md))
- 작업 표시줄 오른쪽 아래 트레이 아이콘으로 상태 표시, 메뉴에서 최근 기록·로그 확인

## 트레이 아이콘

| 색 | 의미 |
|---|---|
| 초록 | 정상 |
| 주황 | 실패 감지 (아직 기준 횟수 미만) |
| 빨강 + 사선 | 끊김 (복구 대기/재시도 대기) |
| 파랑 | 복구 중 |
| 회색 | 감시 일시정지 |
| 보라 + 사선 | 어댑터/초기화 오류 |

메뉴: 현재 상태 · 자동 복구 횟수 · 최근 기록(15줄) · 지금 복구 시도 · 감시 일시정지 · 로그 파일 열기 · 설정 파일 열기 · 설정 다시 읽기 · 로그인 시 자동 실행 · 종료

## 사용법 (Windows)

1. [Releases](https://github.com/hiwattc/rust_wifi_recover/releases)에서 `wifi_recover.exe` 를 받아 원하는 폴더에 두고 실행 → 트레이에 아이콘이 생기고 설정 파일이 만들어짐
2. (선택) 트레이 메뉴 **설정 파일 열기** → `networks` 에 복구할 Wi-Fi 이름을 우선순위대로 입력 → 저장 → **설정 다시 읽기**
   - 비워 두면 **마지막으로 정상 연결됐던 네트워크**를 자동으로 기억해 복구 대상으로 씁니다 (`last_network.txt`에 저장, 재시작해도 유지).
     여러 네트워크를 순서대로 시도하게 하려면 `networks`를 채우세요.
3. 트레이 메뉴 **로그인 시 자동 실행** 체크

`networks` 에 넣는 이름은 **이 PC에 저장된 Wi-Fi 프로필 이름**입니다(보통 SSID와 동일). 사내 802.1X/인증서 Wi-Fi도
한 번 수동으로 연결해 프로필이 저장돼 있으면 그대로 사용됩니다. 저장된 프로필과 주변 네트워크는 명령 프롬프트(cmd)에서 확인:

```
wifi_recover.exe --list
```

- 설정: `%APPDATA%\wifi_recover\config.toml`
- 로그: `%APPDATA%\wifi_recover\wifi_recover.log` (1 MB 넘으면 `.log.1`로 교체)
- 콘솔에서 로그를 보며 실행: `wifi_recover.exe --console`

## 설정 예

```toml
networks = ["CORP-WIFI", "CORP-WIFI-5G", "CORP-GUEST"]
check_interval_secs = 10      # 10초마다 확인
fail_threshold = 3            # 연속 3회(약 30초) 실패하면 복구 시작
connect_timeout_secs = 25     # 네트워크 하나당 연결·통신 확인 대기 시간
retry_backoff_max_secs = 300  # 전부 실패 시 30→60→…→300초 간격으로 계속 재시도

# Wi-Fi에 붙어 있는데 통신이 안 되는 경우(DHCP 실패, AP 먹통)도 잡으려면:
probes = ["ping:10.10.0.1", "tcp:rdp-gw.corp.local:443"]
probe_mode = "any"

only_listed_networks = false  # true면 게스트망 등 목록 외 네트워크에 붙어 있을 때도 목록으로 옮김
prevent_sleep = true          # 실행 중 시스템 절전 방지 (원격 접속 PC에 권장)
```

## 복구 동작

1. `check_interval_secs` 마다 Wi-Fi 연결 상태(+ `probes`가 있으면 통신)를 확인
2. 연속 `fail_threshold` 회 실패 시 복구:
   - Wi-Fi가 꺼져 있으면(소프트웨어 무선 스위치) 켬
   - 연결돼 있는데 통신만 안 되면 먼저 연결 해제
   - 주변 검색(`WlanScan`) → 목록 순서대로, 주변에 보이는 네트워크 먼저 / 안 보이는(숨김 SSID일 수 있는) 것은 나중에 `WlanConnect`
   - 연결 후 `probes`까지 성공해야 복구 성공으로 판단
3. 모두 실패하면 30초부터 두 배씩(최대 `retry_backoff_max_secs`) 늘려 계속 재시도

## 한계 / 주의

- 무선 어댑터 자체가 사용 안 함(장치 관리자) 상태이거나 하드웨어 Wi-Fi 스위치가 꺼진 경우는 소프트웨어로 복구할 수 없습니다 (로그에 기록됨).
- 덮개 닫기·전원 버튼 절전은 `prevent_sleep`으로 막을 수 없습니다(전원 옵션 정책). 유휴 절전만 막습니다.
- 회사 그룹 정책이 Wi-Fi 연결 변경을 막으면 `접근 거부(코드 5)`가 로그에 남습니다.
- AppLocker 등으로 서명 없는 exe 실행이 막혀 있다면 허용된 폴더에서 실행해야 할 수 있습니다.
- macOS 14.4+ 는 위치 권한 없이 SSID를 숨기고 주변 검색 명령도 없어, 연결 여부는 링크 상태·IP 주소로 판단하고 목록 순서대로 `networksetup -setairportnetwork` 로 연결합니다. 같은 이유로 macOS에서는 마지막 정상 연결 네트워크를 기억할 수 없으니 `networks`를 직접 채워야 합니다.

## 빌드

```sh
cargo test                                   # 단위 테스트
cargo build --release                        # macOS
# Windows (macOS에서 크로스 컴파일, rust_ssh_term과 같은 방식)
export PATH="$(brew --prefix llvm)/bin:$PATH"
cargo xwin build --release --target x86_64-pc-windows-msvc
# → target/x86_64-pc-windows-msvc/release/wifi_recover.exe
```

Windows 빌드는 `build.rs`가 `assets/app.ico`, `assets/wifi_recover.exe.manifest`, 버전 정보(Cargo.toml의 version)로
리소스를 만들어 넣습니다. 리소스 컴파일러로 `llvm-rc`(brew llvm) 또는 Windows SDK의 `rc.exe`가 PATH에 있어야 합니다.
아이콘을 바꾸려면 `src/icons.rs` 를 고친 뒤 `ICON_DUMP_DIR=<폴더> cargo test dump_icons -- --ignored` 로 원본을 뽑아 ico를 다시 만듭니다.

구성: `src/wifi/windows.rs`(wlanapi), `src/wifi/macos.rs`, `src/monitor.rs`(감시·복구), `src/probe.rs`(TCP/ICMP — Windows ping은 `IcmpSendEcho`),
`src/tray.rs`(tray-icon + tao), `src/icons.rs`(아이콘을 코드로 그림), `src/power.rs`(절전 방지), `src/autostart.rs`(HKCU Run / LaunchAgent).

## 자동 빌드 / 릴리스 (GitHub Actions)

- `.github/workflows/ci.yml`: `main` 푸시·PR마다 Windows / macOS에서 `clippy -D warnings` + `cargo test`
- `.github/workflows/release.yml`: 태그를 푸시하면 Windows exe(Windows 러너에서 직접 빌드) + macOS 유니버설 바이너리를 빌드해 릴리스 생성

```sh
# Cargo.toml 의 version 을 올린 뒤 (태그와 다르면 빌드가 실패함)
git commit -am "v0.1.2" && git push
git tag v0.1.2 && git push origin v0.1.2
```

코드 서명 설정(자체서명 / SignPath)은 [docs/SIGNING.md](docs/SIGNING.md) 참고.
Actions 탭에서 Release 워크플로를 수동 실행하면 릴리스 없이 빌드 결과물(artifact)만 받을 수 있습니다.

## 라이선스

MIT — [LICENSE](LICENSE)

---

## About (English)

**Wi-Fi Recover** is a small tray utility for Windows and macOS that monitors the Wi-Fi connection and, when it drops,
reconnects to networks from a user-configured list (in priority order). It is meant for PCs that must stay reachable for
remote access. On Windows it uses the Native Wifi API (`wlanapi.dll`) directly and needs no administrator rights,
PowerShell or netsh.

**What it changes on the system** (all documented above, all reversible, all limited to the current user):
- Connects / disconnects Wi-Fi using profiles **already saved** on the PC, and turns the software Wi-Fi radio back on if it was switched off — only for networks listed in its config file.
- Keeps the system from entering idle sleep while running (`prevent_sleep`, can be turned off).
- Optional "start at login" toggle in the tray menu: adds/removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\wifi_recover` (macOS: `~/Library/LaunchAgents/com.wifi-recover.agent.plist`).
- Writes its config and log to `%APPDATA%\wifi_recover` (macOS: `~/Library/Application Support/wifi_recover`).

**Uninstall:** untick "start at login" in the tray menu (or delete the registry value above), quit the app, then delete the
exe and the `%APPDATA%\wifi_recover` folder. Nothing else is installed.

## Code signing policy

Windows releases are built from source by [GitHub Actions](.github/workflows/release.yml) on GitHub-hosted runners and
signed in that workflow. Details: [docs/SIGNING.md](docs/SIGNING.md).

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).
*(Applied for; until approved, releases are signed with a self-signed certificate.)*

Team roles:
- Committers and reviewers: [hiwattc](https://github.com/hiwattc)
- Approvers: [hiwattc](https://github.com/hiwattc)

Every signing request for a release is approved manually. Contributions from non-members are reviewed before merging.
All team members use multi-factor authentication for GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or
the person installing or operating it.

The only network traffic it generates on its own is the connectivity checks the user configures in `probes`
(ICMP ping or a TCP connection to the hosts the user lists). No telemetry, analytics or update checks. Config and logs stay
on the local disk.
