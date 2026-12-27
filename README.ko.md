# 음핵 YinKernel — 임베딩 가능한 음악 커널 SDK (MusicFree / 뤄쉐 LX Music 호환 · Rust)

[简体中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · **한국어**

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-blue.svg)](#빠른-시작)
[![MusicFree 호환](https://img.shields.io/badge/MusicFree-호환-purple.svg)](docs/SOURCE-FORMATS.md)
[![뤄쉐 LX 호환](https://img.shields.io/badge/뤄쉐%20LX-호환-teal.svg)](docs/SOURCE-FORMATS.md)

**음핵 YinKernel은 임베딩 가능한 음악 커널 SDK입니다**: Rust 커널이 음원, 통합 검색, 재생 큐, 플레이리스트 가져오기, 가사, 자동 음원 전환을 담당하며 MusicFree 플러그인, 뤄쉐(LX Music) 음원 스크립트, Baka, Ceru, MyGO 등 여러 생태계 형식과 호환됩니다. 개발자는 커널을 자기 앱에 넣고 프론트엔드만 작성하거나 교체해 외형을 바꿀 수 있습니다. 또 하나의 플레이어가 아니라 플레이어의 기반입니다.

전형적인 시나리오: 선술집형/소셜형 앱이 음악 모듈을 따로 열어 사용자가 곡을 듣고, 이후에는 친구나 AI와 함께 들을 수 있게 하고 싶을 때——음핵을 넣으면 각 플랫폼을 직접 연동할 필요도, 재생 큐와 가사 파싱을 직접 짤 필요도 없으며, 프론트엔드 스타일은 규약에 따라 AI가 새 패키지로 생성할 수도 있습니다.

## 스크린샷

공식 프론트엔드 패키지(천천정청 레이아웃 + Win7 Aero 스타일)가 호스트 예제에서 실행되는 실제 화면으로, 검색 결과는 커널이 실시간으로 통합해 반환한 것입니다(데스크톱 1280px / 모바일 390px, 2026-12-27 촬영):

| 데스크톱 버전 | 모바일 버전 |
|---|---|
| ![데스크톱 버전](docs/assets/screenshot-desktop.svg) | ![모바일 버전](docs/assets/screenshot-mobile.svg) |

스크린샷의 플랫폼 행은 커널 자체 검색 레이어(网易云/QQ音乐/酷狗/酷我/咪咕는 메타데이터와 가사만)와 Archive.org 합법 음원입니다. 플랫폼 곡의 재생 주소는 사용자가 가져온 플러그인이 해석하며, 커널은 어떤 서드파티 음원도 내장하지 않습니다(컴플라이언스 선언 참조).

## 기능 개요

| 능력 | 설명 |
|---|---|
| 🎵 통합 검색 | 5개 플랫폼 메타데이터 + 플러그인 음원 동시 검색, 중복 제거, 실패 격리 |
| 🔌 다중 생태계 호환 | MusicFree / 뤄쉐 / Baka / Ceru / MyGO 플러그인과 구독 매니페스트 자동 인식 |
| 🔁 자동 음원 전환 | 재생 주소 획득 실패 시 다음 후보를 시도하고 오디오 스트림을 프로브 |
| 📋 플레이리스트 가져오기 | 网易云/QQ/酷狗/酷我 공개 플레이리스트 링크 가져오기, 로컬 파일 왕복 |
| 🎤 동기 가사 | 다중 타임스탬프, 번역 정렬, 스크롤 하이라이트 |
| 🧩 다중 언어 바인딩 | Rust / JS-TS / C ABI / Python |
| 🎨 프론트엔드 패키지 | 천천정청 레이아웃 Win7 Aero 스타일, 데스크톱/모바일 두 버전, 패키지 교체로 외형 변경 |
| 🔒 컴플라이언스 경계 | 서드파티 음원을 내장·배포하지 않음, 플러그인은 사용자 가져오기·샌드박스 실행 |

## 기능 상세

- **MusicFree 플러그인 호환**: QuickJS 샌드박스로 기존 MusicFree 플러그인 생태계를 로드(내장 패키지 8개 심, Promise 브리지, cookie/storage 격리), 구독 매니페스트 가져오기·사전 검사·버전 업데이트 지원
- **뤄쉐 재생 주소 해석 호환**: 뤄쉐 음원 스크립트를 로드해 재생 주소 획득(이벤트 버스, lx.request, crypto/buffer/zlib 호스트 API)
- **다중 형식 매니페스트 인식**: MusicFree / 뤄쉐 / Baka / Ceru / MyGO 등 생태계의 구독 매니페스트와 플러그인 코드 형식을 자동 인식. 지원하는 형식은 바로 설치하고, 지원하지 않는 형식은 생태계 이름을 명시해 오류를 냅니다(호환 매트릭스 참조)
- **5개 플랫폼 메타데이터 검색**: 酷我/酷狗/QQ/网易/咪咕는 메타데이터와 가사만 검색해 뤄쉐 musicInfo 필드를 생성. 재생은 사용자가 가져온 플러그인을 통해 수행
- **플레이리스트 가져오기**: 网易云/QQ音乐/酷狗/酷我 공개 플레이리스트 공유 링크(공유 문구·단축 링크 포함)/순수 ID 가져오기. 공개 메타데이터만 조회하며 곡에는 플러그인 해석용 musicInfo가 붙습니다. MusicFree 플러그인 `importPlaylist`/`importMusicSheet` 연동. 로컬 플레이리스트 파일 JSON 가져오기/내보내기 왕복 일치(咪咕 공개 API는 현재 사용 불가하여 가져오기는 명시적으로 오류가 납니다. 보고서 참조)
- **통합 검색과 자동 음원 전환**: 다중 음원 동시 검색, 중복 제거, 단일 음원 실패 격리. 획득 실패 시 다음 후보를 자동으로 시도하고 오디오 스트림을 프로브
- **재생 큐**: 순차/전체 반복/한 곡 반복/셔플/다음 곡 예약, 가사 동기 파싱(다중 타임스탬프, 번역 정렬)
- **다중 언어 바인딩**: Rust crate, JS/TS 패키지(런타임 의존성 제로), C ABI(cdylib + 헤더), Python ctypes 래퍼
- **프론트엔드 패키지**: 공식 패키지는 천천정청 레이아웃 + Win7 Aero 스타일, 데스크톱/모바일 두 버전. 수치는 `frontend/default/tokens.json`에 확정. 패키지를 바꾸면 외형이 바뀌고 호스트는 수정할 필요가 없습니다

## 호환 매트릭스

사용자가 어떤 형식의 음원 링크를 갖고 있든 붙여 넣으면 인식되어야 합니다. 상태는 [docs/SOURCE-FORMATS.md](docs/SOURCE-FORMATS.md)와 일치하며, 미구현 항목은 솔직하게 표기합니다:

| 생태계 | 매니페스트 파싱/구독 가져오기 | 플러그인 실행 | 재생 주소 해석 | 설명 |
|---|---|---|---|---|
| MusicFree | ✅ 파싱+가져오기+사전 검사+업데이트 확인 | ✅ QuickJS 샌드박스 전 기능 | ✅ getMediaSource | 주 채널. webdav 내장 패키지는 플레이스홀더 |
| 뤄쉐 LX | ✅ 매니페스트 파싱 | ✅ 해석 로더(plugin-lx) | ✅ 해석만 | 검색하지 않음. 검색은 커널의 5개 플랫폼 검색 레이어가 musicInfo 생성 |
| Baka V1(구버전) | ✅ 파싱 | ⚠️ MusicFree와 동족. 인식 후 MusicFree로 시험 설치 | ⚠️ 시험 결과에 따름 | 업스트림 아카이브됨 |
| Baka V2 Provider | ✅ 파싱(baka-list/catalog) | ✅ 래핑 실행 | ✅ search/media.resolve/lyrics.get | capabilities 선언형 계약. resolver 바인딩 등은 미연결 |
| Ceru/澜音 v1 | ✅ 파싱 | ✅ 해석 전용 음원으로 자동 래핑 | ✅ musicUrl 계약 | getLyric 래핑 포함 |
| Ceru v2/v3 | ✅ 파싱(ceru-sub/ceru-list, manifestVersion 포함) | ✅ 래핑 실행 | ✅ tracks.search/resolve/lyrics | definePlugin/ctx.providers. 페이지/계정 등은 미연결 |
| MyGO Music | ✅ 프로토콜 링크+plugin.json 파싱 | ✅ 래핑 실행 | ✅ search/stream/lyrics | 폴더 형태, fetch 허용 목록 강제. remote/spawn 미연결 |
| YesPlayMusic 3.x 플러그인 | ⚠️ GitHub 저장소/zip 형태 인식 | ❌ 미적용 | ❌ | plugin.json+JS, QuickJS |
| Listen1 | — 플러그인 생태계 없음 | — | — | 플랫폼 provider가 앱에 내장. 호환할 서드파티 형식 없음 |
| AlgerMusicPlayer | — 자체 형식 없음 | — | — | 网易云 내장+LX 스크립트 가져오기. LX 호환으로 커버 |
| SPlayer | — 플러그인 형식 없음 | — | — | 网易云 API+Subsonic. Subsonic으로 커버 |
| Subsonic/Navidrome | 네이티브 프로토콜 | 🔜 네이티브 어댑터 계획, 미구현 | 🔜 | 합법 자가 구축 라이브러리. 프로토콜 하나로 Navidrome/Gonic/Airsonic/Ampache 대응 |
| Jellyfin/Emby | 네이티브 프로토콜 | 🔜 네이티브 어댑터 계획, 미구현 | 🔜 | 합법 자가 구축 라이브러리 |
| WebDAV | 네이티브 프로토콜 | 🔜 네이티브 어댑터 계획, 미구현 | 🔜 | 합법 자가 구축 라이브러리. MusicFree의 webdav 패키지도 이 레이어 대기 |
| Archive.org / 로컬 폴더 | 내장 네이티브 어댑터 | ✅ | ✅ | 합법 음원. 바로 검색·재생 가능 |

## 빠른 시작

Rust 툴체인(`cargo`)이 필요합니다. 아래 명령은 모두 실제로 실행해 검증했습니다(2026-12-27).

```bash
# 1. 클론
git clone https://github.com/ya-chang/yinkernel.git
cd yinkernel

# 2. 호스트 예제 실행(커널 + 공식 프론트엔드 패키지)
#    브라우저에서 http://127.0.0.1:8765 열기
cargo run -p music-host-web

# 또는 터미널에서만 통합 검색
cargo run -p music-cli -- "jazz piano"

# 테스트 실행
cargo test
```

호스트를 시작하면 8개 음원이 조립됩니다: Archive.org 네이티브 음원, 5개 플랫폼 메타데이터 검색 레이어, 예제 MusicFree 플러그인, 예제 뤄쉐 해석 스크립트(뒤의 둘은 본 프로젝트가 직접 작성한 Archive.org 합법 음원 예제로 형식 데모 전용). 페이지를 열면 자동으로 통합 검색하고, 플랫폼 버튼으로 필터링하며, 곡을 클릭하면 재생합니다(획득 실패 시 자동 전환+오디오 스트림 프로브).

포트 지정 / 프론트엔드 패키지 교체 / 플랫폼 검색 레이어 끄기:

```bash
cargo run -p music-host-web -- 9000
MUSIC_FRONTEND_DIR=/path/to/my-frontend cargo run -p music-host-web
MUSIC_PLATFORM_SEARCH=0 cargo run -p music-host-web
```

### 음원 추가

커널은 서드파티 음원을 내장하지 않으며 음원은 사용자가 직접 가져옵니다. 호스트 예제는 구독 가져오기 API를 제공합니다: MusicFree 등 생태계의 구독 매니페스트 URL을 보내면 커널이 형식을 자동 인식하고 하나씩 사전 검사해 설치하며, 설치된 플러그인은 즉시 음원 목록에 들어갑니다:

```bash
# 구독 매니페스트 가져오기(자신의 매니페스트 URL로 교체.
# 로컬 매니페스트 파일 경로도 가능)
curl -X POST http://127.0.0.1:8765/api/plugins/subscribe \
  -H 'Content-Type: application/json' \
  -d '{"name":"내 구독","url":"https://example.com/plugins.json"}'

# 설치된 플러그인 확인 / 업데이트 확인
curl http://127.0.0.1:8765/api/plugins
curl -X POST http://127.0.0.1:8765/api/plugins/check-updates
```

반환되는 `outcomes`에는 각 플러그인의 인식 형식(`format`), 설치 여부(`ok`), 실패 사유가 하나씩 들어갑니다. 실행을 지원하지 않는 형식은 명시적으로 오류를 내며 잘못된 로더로 억지로 실행하지 않습니다. Baka V2, Ceru v2/v3, MyGO는 실행 계약으로 래핑해 설치됩니다. 구독 영속화: 호스트 시작 시 `MUSIC_SUBSCRIPTIONS_FILE=/path/to/state.json`을 설정하면 재시작 후 설치된 플러그인이 자동으로 다시 조립됩니다.

뤄쉐 스크립트는 해석 전용입니다: 커널 검색 레이어가 생성한 `musicInfo`를 그대로 스크립트에 넣어 재생 주소를 획득합니다. 호스트 조립 방식은 `examples/host-web/src/main.rs`를 참조하세요.

## Demo 설명

위 빠른 시작에서 실행하는 것이 바로 사용 가능한 demo입니다: 호스트 예제+공식 프론트엔드 패키지, 실제 검색·실제 재생. 기능:

- 통합 검색(전체 음원 동시 검색, 단일 음원 실패는 격리해 상태 행에 솔직히 표시)과 5개 플랫폼 필터링
- 클릭 재생: 획득 실패 시 자동 음원 전환+오디오 스트림 프로브, 전환 결과를 상태 행에 표시
- 동기 가사 스크롤 하이라이트, 커버, 탐색 바, 볼륨, 순차/전체 반복/한 곡 반복/셔플 네 가지 재생 모드
- 플레이리스트 가져오기: 공유 링크/ID를 붙여 넣어 공개 플레이리스트를 가져오고, 곡은 해석/자동 전환으로 재생. 로컬 플레이리스트 파일 가져오기/내보내기
- 데스크톱/모바일 두 레이아웃(≤640px에서 자동으로 모바일 수치로 전환, `frontend/default/tokens.json`에 확정)

음원 추가 방식은 앞 절의 구독 가져오기 API를 참조하세요(공식 프론트엔드 패키지에는 현재 음원 추가 패널이 없으며, 패널은 호스트 측에서 API에 맞춰 직접 연결합니다. 이는 솔직한 현재 상태이지 숨은 기능이 아닙니다). Demo는 어떤 서드파티 음원도 내장하지 않습니다: 바로 재생할 수 있는 것은 Archive.org 등 합법 음원이며, 플랫폼 곡을 재생하려면 사용자가 자신의 플러그인/스크립트를 가져와야 합니다. 컴플라이언스 선언을 참조하세요.

## 아키텍처

```
호스트 앱(선술집/소셜/임의)
  └─ 프론트엔드 패키지(웹, 패키지 교체로 외형 변경, AI 스타일 수정 가능)
       └─ JS SDK / HTTP API / Tauri command / C ABI
            └─ Rust 커널 music-core
                 ├─ 통합 검색 / 재생 큐 / 가사 / 자동 음원 전환
                 └─ 통일 음원 인터페이스 Source
                      ├─ 5개 플랫폼 메타데이터 검색(검색만, 해석 없음)
                      ├─ 네이티브 어댑터: Archive.org, 로컬 폴더(합법 음원)
                      ├─ MusicFree 플러그인(QuickJS 샌드박스, 사용자 가져오기)
                      └─ 뤄쉐 음원 스크립트(해석 전용, 사용자 가져오기)
```

## 연동 3단계

1. **커널 임베딩**: Rust 호스트는 `music-core` crate에 직접 의존(Tauri는 `examples/host-tauri`, 웹 서비스는 `examples/host-web`). 필요에 따라 음원 어댑터와 사용자가 가져온 플러그인을 조립
2. **프론트엔드에 API 공개**: `/api/search`, `/api/play-url`, `/api/lyric`, `/api/sources`, `/api/plugins/subscribe`, `/api/playlist/import`(플레이리스트 링크/ID 가져오기), `/api/playlist/import-file`, `/api/playlist/export`(Song의 `extra` 확장 가방은 그대로 통과해 플러그인이 심은 hash/mid가 사라지지 않음)
3. **프론트엔드 패키지 배치**: `frontend/default`를 정적 호스팅하거나 앱에 패키징. 외형을 바꾸려면 패키지만 교체

자세한 설명은 [docs/HOST-INTEGRATION.md](docs/HOST-INTEGRATION.md)를 참조하세요.

## 디렉터리

| 경로 | 설명 |
|---|---|
| `crates/music-core` | 커널: 통일 인터페이스, 통합 검색, 큐, 가사, 자동 음원 전환 |
| `crates/plugin-musicfree` | MusicFree 플러그인 로더(샌드박스)+다중 형식 매니페스트 인식/구독 가져오기 |
| `crates/plugin-lx` | 뤄쉐 해석 로더 |
| `crates/search-platforms` | 5개 플랫폼 메타데이터 검색 레이어 |
| `crates/source-archive` / `source-local` | 합법 음원 네이티브 어댑터 |
| `crates/music-core-ffi` | C ABI 바인딩 |
| `packages/music-core-js` / `music-core-py` | JS/TS, Python 바인딩 |
| `frontend/default` | 공식 프론트엔드 패키지 |
| `examples/host-web` / `host-tauri` / `cli` | 호스트 예제 |
| `docs/SOURCE-FORMATS.md` | 음원 형식 호환 매트릭스와 각 형식 상세 |
| `docs/reports/` | 단계별 실측 보고서(실제 검증 기록) |

예제 플러그인(`crates/plugin-musicfree/examples/`, `crates/plugin-lx/examples/`)은 본 프로젝트가 직접 작성한 합법 음원 예제로, Archive.org 무료 라이브러리에 연결하는 형식 데모 전용입니다.

## 컴플라이언스 선언

본 프로젝트는 상업 음악 플랫폼의 음원이나 해석 스크립트를 **내장·배포·추천하지 않습니다**. 내장 어댑터는 합법적인 출처(로컬 음악, Archive.org 등 무료 라이브러리)에만 연결합니다. 플랫폼 검색 레이어는 공개 메타데이터, 가사, 공개 플레이리스트 곡 목록만 조회하며 재생 주소를 획득하지 않습니다. 서드파티 플러그인/스크립트는 사용자가 직접 가져오는 것으로, 그 동작과 내용은 플러그인 작성자와 사용자의 책임입니다. 음악 콘텐츠는 정규 채널을 통해 획득하세요.

## 상태

실제로 검증됨: 호스트 실제 검색·실제 재생, 실제 형식 MusicFree 플러그인 호환, 뤄쉐 해석, 자동 음원 전환, 구독 가져오기, 다중 형식 매니페스트 파싱(MusicFree/Baka/Ceru/MyGO), Ceru v1 래핑 실행, Baka V2 / Ceru v2/v3 / MyGO 실행 계약(직접 작성한 플러그인으로 실제 검색·실제 해석), 5개 플랫폼 검색, 플레이리스트 가져오기(网易/QQ/酷狗/酷我 실제 공개 플레이리스트 가져오기+로컬 파일 왕복+플러그인 importPlaylist, 咪咕 API는 실측으로 불가함을 명시), JS/C/Python 세 바인딩. 미구현: YesPlayMusic 실행 계약, Subsonic/Jellyfin/WebDAV 네이티브 어댑터(호환 매트릭스 참조). 함께 듣기 동기화는 2번째 버전. 실측 기록은 `docs/reports/`에 있습니다.

## 라이선스와 후원

MIT, [LICENSE](LICENSE) 참조. 완전 오픈소스이며 후원으로 유지합니다(후원 방식은 추후 보완).
