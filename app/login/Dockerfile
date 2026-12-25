# 로그인 창: 화면 없는 서버에서 크롬을 켜고(Xvfb) 그 화면을 건짐으로 보냄(x11vnc). 시킬 때만 켜짐
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends chromium xvfb x11vnc fonts-nanum python3-websocket \
    && rm -rf /var/lib/apt/lists/*
# Instagram 로그인에 쓰는 곳 말고는 열리지 않게 (집 안 다른 기기나 파일을 들여다보지 못하게)
COPY policy.json /etc/chromium/policies/managed/geonjim.json
COPY server.py /server.py
ENV HOME=/tmp PYTHONUNBUFFERED=1
USER nobody
CMD ["python3", "/server.py"]
