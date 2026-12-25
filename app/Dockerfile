# 1) 릴스 1080p 를 합치는 ffmpeg: 공식 소스에서 쓰는 부분만 골라 빌드 (5MB). 처음 한 번만 1분쯤 걸림
FROM rust:1-slim AS ffmpeg
RUN apt-get update && apt-get install -y --no-install-recommends make nasm pkg-config xz-utils libx264-dev
# 로그인 창을 화면에 그리는 noVNC. 쓰는 파일만
ADD --checksum=sha256:b1003a11b6e6e8d8f7f5e5586daae7f8ca651d8aee0aa155ff9ac841c48f52c6 https://github.com/novnc/noVNC/archive/refs/tags/v1.7.0.tar.gz /novnc.tar.gz
RUN mkdir /novnc && tar xzf /novnc.tar.gz -C /novnc --strip-components=1 noVNC-1.7.0/core noVNC-1.7.0/vendor noVNC-1.7.0/LICENSE.txt
ADD --checksum=sha256:1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433 https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz /ffmpeg.tar.xz
WORKDIR /ffmpeg
RUN tar xJf /ffmpeg.tar.xz --strip-components=1 && ./configure --disable-everything --disable-autodetect --disable-network --disable-doc --disable-debug --disable-ffplay --disable-ffprobe \
      --enable-gpl --enable-libx264 --pkg-config-flags=--static --extra-ldflags=-static \
      --enable-protocol=file --enable-demuxer=mov --enable-muxer=mp4 --enable-decoder=vp9 --enable-encoder=libx264 --enable-parser=vp9,aac \
    && make -j"$(nproc)" ffmpeg && strip ffmpeg

# 2) 빌드: 시험을 통과해야 실행 파일이 나옴 (맥 · 서버에 Rust 를 깔 필요 없음)
FROM rust:1-slim AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# 라이브러리만 먼저 빌드해 둠 → 코드나 화면만 고쳤을 때는 금방 끝남
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked
COPY src src
COPY web web
RUN touch src/main.rs && cargo test --release --locked && cargo build --release --locked

# 3) 실행: 셸도 없는 작은 이미지에 실행 파일 둘만
FROM gcr.io/distroless/cc-debian13
COPY --from=ffmpeg /ffmpeg/ffmpeg /ffmpeg
COPY --from=ffmpeg /novnc /novnc
COPY --from=build /src/target/release/geonjim /geonjim
EXPOSE 8000
CMD ["/geonjim"]
