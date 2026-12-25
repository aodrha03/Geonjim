# 저작권 및 라이선스 고지

건짐 — 내 서버에 건져 두는 Instagram 공개 글
Copyright (c) 2026 이명균 (Lee Myunggyun) · hatility (하틸리티) · [MIT License](LICENSE)

- 만든 사람: 이명균 — https://github.com/aodrha03
- 만든 곳: hatility (하틸리티) — https://github.com/hatility

## 함께 쓴 것

| 이름 | 쓰는 곳 | 라이선스 |
|---|---|---|
| Lucide | 아이콘 (화면에 함께 넣음) | ISC · 일부 MIT |
| 도현체 (Do Hyeon) | 제목 글꼴 (화면에 쓰는 글자만 남겨 함께 넣음) | SIL OFL 1.1 · Copyright 2018 The Do Hyeon Project Authors |
| axum · tokio · tokio-util · tower-http · zip | 서버 | MIT |
| reqwest · serde · serde_json | 서버 | MIT 또는 Apache-2.0 |
| FFmpeg 9.1 · x264 | 릴스의 화면과 소리를 합치는 프로그램 | GPL-2.0-or-later |
| noVNC 1.7.0 · pako | 로그인 창을 화면에 그리기 (이미지를 빌드할 때 받음) | MPL-2.0 · MIT |
| Chromium · Xvfb · x11vnc · 나눔 글꼴 · python3-websocket (Debian 꾸러미) | 로그인 창 상자 (이미지를 빌드할 때 받음) | BSD-3-Clause 등 · MIT · GPL-2.0-or-later · SIL OFL 1.1 · Apache-2.0 |
| distroless `cc-debian13` · `debian:trixie-slim` (Docker 이미지) | 배포 | distroless 는 Apache-2.0, 안에 든 Debian 꾸러미는 저마다의 라이선스 |

아이콘과 글꼴의 사용 조건 전문은 [app/web/licenses.txt](app/web/licenses.txt)에 있어요. Rust 라이브러리가 다시 쓰는 라이브러리의 이름과 판은 `app/Cargo.lock`에 있고, MIT · Apache-2.0 · BSD-3-Clause · ISC · Unicode-3.0 · Zlib 같은 허용적 라이선스예요.

FFmpeg과 x264, x11vnc는 이 저장소에 들어 있지 않아요. 이미지를 빌드할 때 고치지 않은 소스와 꾸러미를 받아 따로 도는 프로그램으로 넣고, 그 방법은 `app/Dockerfile`과 `app/login/Dockerfile`에 있어요. **빌드한 이미지를 남에게 나눠 주면** 이 셋에는 GPL이 적용되니 소스도 함께 구할 수 있게 해 주세요.

건짐은 Instagram이나 Meta와 관계가 없어요. Instagram은 Meta의 상표예요.
