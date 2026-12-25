"""로그인 창: 건짐이 시키면 크롬을 켜서 화면을 보내고, 로그인이 끝나면 sessionid 하나만 돌려줌. 끄면 흔적을 모두 지움.
건짐만 부를 수 있게 포트를 밖으로 열지 않음 (docker-compose.yml)"""
import http.server, json, os, shutil, socket, subprocess, threading, time, urllib.request
import websocket

HOME, SCREEN = "/tmp/chrome", (1000, 1400)  # 크롬이 줄어드는 가장 좁은 폭(500)의 두 배. 반으로 줄여 보여서 또렷함
LIMIT = 600  # 열어 둔 채 잊어도 10분 뒤에는 꺼짐
running, lock, limit = [], threading.RLock(), None


def close():
    global limit
    with lock:
        if limit:
            limit.cancel()
        limit = None
        for p in reversed(running):
            p.terminate()
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
        running.clear()
        shutil.rmtree(HOME, ignore_errors=True)


def ready(check, what):
    for _ in range(100):
        if check():
            return
        time.sleep(0.1)
    raise RuntimeError(what)


def listening(port):
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) == 0


def start(*args):
    env = os.environ | {"DISPLAY": ":99"}
    running.append(subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))


def open_window():
    global limit
    with lock:
        close()
        os.makedirs("/tmp/.X11-unix", exist_ok=True)
        try:
            start("Xvfb", ":99", "-screen", "0", "%dx%dx24" % SCREEN, "-nolisten", "tcp")
            ready(lambda: os.path.exists("/tmp/.X11-unix/X99"), "화면")
            start("x11vnc", "-display", ":99", "-nopw", "-forever", "-quiet", "-rfbport", "5900")
            ready(lambda: listening(5900), "화면 보내기")
            start("chromium", "--no-sandbox", "--test-type", "--disable-dev-shm-usage", "--disable-gpu", "--password-store=basic",
                  "--no-first-run", "--no-default-browser-check", "--lang=ko", "--accept-lang=ko-KR,ko", "--enable-features=OverlayScrollbar", "--disable-blink-features=WebAuth",  # 패스키는 이 상자에서 못 쓰는데 안내가 비밀번호 칸을 가림
                  "--user-data-dir=" + HOME,
                  "--remote-debugging-port=9222", "--force-device-scale-factor=2",  # 9222 는 이 상자 안에서만 열림 (쿠키 읽기)
                  "--window-position=0,0", "--window-size=%d,%d" % (SCREEN[0] / 2, SCREEN[1] / 2), "--kiosk",
                  "https://www.instagram.com/accounts/login/")
            ready(lambda: listening(9222), "크롬")
        except Exception:
            close()
            raise
        limit = threading.Timer(LIMIT, close)
        limit.daemon = True
        limit.start()


def session():
    """로그인했으면 sessionid, 아직이면 빈 글"""
    info = json.load(urllib.request.urlopen("http://127.0.0.1:9222/json/version", timeout=5))
    ws = websocket.create_connection(info["webSocketDebuggerUrl"], timeout=5, suppress_origin=True)
    try:
        ws.send(json.dumps({"id": 1, "method": "Storage.getCookies"}))
        cookies = json.loads(ws.recv())["result"]["cookies"]
    finally:
        ws.close()
    return next((c["value"] for c in cookies if c["name"] == "sessionid" and c["domain"].lstrip(".") == "instagram.com"), "")


class Handler(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        code, body = 200, ""
        try:
            if self.path == "/open":
                open_window()
            elif self.path == "/close":
                close()
            elif self.path == "/session":
                body = session()
            else:
                code = 404
        except Exception as e:
            code, body = 500, str(e)
        body = body.encode()
        self.send_response(code)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):  # 로그인 값이 기록에 남지 않게
        pass


http.server.ThreadingHTTPServer(("", 8000), Handler).serve_forever()
