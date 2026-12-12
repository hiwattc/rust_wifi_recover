# 코드 서명

릴리스 워크플로(`.github/workflows/release.yml`)는 설정된 것에 따라 Windows exe를 다음 순서로 서명합니다.

| 우선순위 | 방식                                     | 켜지는 조건                                                            |
| ---- | -------------------------------------- | ----------------------------------------------------------------- |
| 1    | **SignPath Foundation** (공인, 무료 오픈소스용) | secret `SIGNPATH_API_TOKEN` + variable `SIGNPATH_ORGANIZATION_ID` |
| 2    | **자체서명**                               | secret `SELF_SIGN_PFX_BASE64` + `SELF_SIGN_PFX_PASSWORD`          |
| 3    | 서명 없음                                  | 위 설정이 없을 때                                                        |

macOS 바이너리는 서명하지 않습니다 (Apple Developer Program 연 99달러 필요).

## 자체서명 (현재 사용 중)

- 인증서: `CN=hiwattc (self-signed) - Wi-Fi Recover`, RSA 3072 / SHA-256, 2031-12까지 유효
- 공개키: [`signing/wifi_recover_selfsigned.cer`](../signing/wifi_recover_selfsigned.cer) (릴리스에도 첨부)
- 개인키(PFX)는 저장소에 넣지 않습니다. GitHub secret과 작성자 PC에만 보관합니다.
- 타임스탬프를 함께 찍어서, 인증서가 만료된 뒤에도 서명 시점의 서명은 유효하게 남습니다.

**효과와 한계:** 파일 속성의 "디지털 서명" 탭에 서명자가 표시되고, 다운로드 뒤 파일이 바뀌지 않았음을 확인할 수 있습니다.
하지만 Windows가 신뢰하는 인증 기관이 발급한 인증서가 아니어서 **SmartScreen 경고와 백신 판정에는 거의 영향이 없습니다.**

(선택) 내 PC에서만 신뢰하게 하려면 `.cer`을 더블클릭 → 인증서 설치 → 현재 사용자 → "신뢰할 수 있는 루트 인증 기관"과
"신뢰할 수 있는 게시자"에 각각 설치합니다. 회사 PC에서는 보안 정책 위반이 될 수 있으니 하지 마세요.

## SignPath Foundation으로 전환하기 (공인 서명, 무료)

1. https://signpath.org 에서 오픈소스 프로젝트로 신청합니다 (저장소: `hiwattc/rust_wifi_recover`, 라이선스: MIT).
   심사에 며칠~몇 주가 걸립니다. 릴리스가 GitHub Actions(GitHub 호스팅 러너)에서 빌드된다는 조건은 이미 충족합니다.
2. 승인되면 SignPath에서:
   - Trusted Build System **GitHub.com** 을 조직에 추가하고 프로젝트에 연결
   - 프로젝트 slug(예: `rust_wifi_recover`)와 서명 정책 slug(예: `release-signing`) 확인
   - Artifact configuration (GitHub artifact는 zip으로 전달되므로 루트가 `zip-file`):
     ```xml
     <?xml version="1.0" encoding="utf-8"?>
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file path="wifi_recover.exe">
           <authenticode-sign/>
         </pe-file>
       </zip-file>
     </artifact-configuration>
     ```
   - API 토큰 발급 (CI 사용자, 해당 프로젝트에 submitter 권한)
3. GitHub 저장소 Settings → Secrets and variables → Actions:
   - Secret `SIGNPATH_API_TOKEN`
   - Variable `SIGNPATH_ORGANIZATION_ID`
   - (slug가 기본값과 다르면) Variable `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`
4. 다음 태그 릴리스부터 자동으로 SignPath 서명이 사용됩니다. 이후 자체서명 secret은 지워도 됩니다.
