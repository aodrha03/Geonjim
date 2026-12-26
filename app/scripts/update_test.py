"""update.sh 시험: 가짜 깃허브와 가짜 docker 로 돌림. python3 scripts/update_test.py [셸…]  (기본 sh)"""
import http.server, io, os, re, subprocess, sys, tarfile, tempfile, threading

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UPDATE = next(p for p in (os.path.join(HERE, "update.sh"), os.path.join(HERE, "..", "update.sh")) if os.path.exists(p))  # 저장소에서는 app/ 바깥에 있음
base = tempfile.TemporaryDirectory()


def files(version, name="geonjim", fail=False):
    return {"docker-compose.yml": f"image: {version}", "README.md": version, ".env.example": version, "update.sh": open(UPDATE, encoding="utf8").read(),
            "app/Dockerfile": "FAIL" if fail else "ok", "app/Cargo.toml": f'[package]\nname = "{name}"\nversion = "{version}"\n', "data/session": "남의 것", ".env": "남의 것"}


def tgz(f):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as t:
        for name, text in f.items():
            info = tarfile.TarInfo("Geonjim-x/" + name)
            info.size = len(text.encode())
            t.addfile(info, io.BytesIO(text.encode()))
    return buf.getvalue()


TARS = {"0.2.0": tgz(files("0.2.0")), "0.0.9": tgz(files("0.0.9")), "0.3.0": tgz(files("0.3.0", fail=True)), "0.4.0": tgz(files("0.2.0")), "0.5.0": tgz(files("0.5.0", "other"))}
releases = '[{"url":"x","tag_name":"0.2.0","prerelease":true,"body":"말"}]'


class GitHub(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        m = re.fullmatch(r"/archive/refs/tags/(.+)\.tar\.gz", self.path)
        data = releases.encode() if self.path.startswith("/releases?") else TARS.get(m[1]) if m else None
        self.send_response(200 if data else 404)
        self.send_header("Content-Length", str(len(data or b"")))
        self.end_headers()
        self.wfile.write(data or b"")


web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), GitHub)
threading.Thread(target=web.serve_forever, daemon=True).start()
os.makedirs(bin_ := os.path.join(base.name, "bin"))
with open(os.path.join(bin_, "docker"), "w") as f:
    f.write('#!/bin/sh\n[ "$2" = version ] || echo "$2" >> docker.log\n[ "$2" != build ] || ! grep -q FAIL app/Dockerfile\n')
os.chmod(os.path.join(bin_, "docker"), 0o755)


def run(sh, *args, piped=False, git=False, empty=False, cur="0.1.0"):
    d = tempfile.mkdtemp(dir=base.name)
    mine = {"data/session": "내 로그인", ".env": "PORT=1", "downloads/.log.json": "[]", "downloads/a/1.jpg": "사진"}
    old = {} if empty else {k: v for k, v in files(cur).items() if k != "update.sh"} | mine | ({".git/x": ""} if git else {})
    for name, text in old.items():
        os.makedirs(os.path.dirname(os.path.join(d, name)), exist_ok=True)
        open(os.path.join(d, name), "w", encoding="utf8").write(text)
    if not piped:
        open(os.path.join(d, "update.sh"), "w", encoding="utf8").write(open(UPDATE, encoding="utf8").read())
    env = os.environ | {"PATH": bin_ + ":" + os.environ["PATH"], "GEONJIM_UPDATE_BASE": f"http://127.0.0.1:{web.server_port}"}
    p = subprocess.run([sh, "-s", "--", *args] if piped else [sh, os.path.join(d, "update.sh"), *args], cwd=d if piped else "/", env=env, capture_output=True, text=True, stdin=open(UPDATE) if piped else subprocess.DEVNULL)
    read = lambda n: open(os.path.join(d, n), encoding="utf8").read() if os.path.exists(os.path.join(d, n)) else None
    assert empty or all(read(k) == v for k, v in mine.items()), "내 자료가 바뀜"
    return p.returncode, p.stdout + p.stderr, read


for sh in sys.argv[1:] or ["sh"]:
    for piped in (True, False):  # 0.1.0 에는 update.sh 가 없어 'curl … | sh' 로 처음 올림
        code, out, read = run(sh, piped=piped)
        assert code == 0 and "0.1.0 → 0.2.0" in out and read("README.md") == "0.2.0" and read(".update-backup/README.md") == "0.1.0" and read("update.sh") and read("docker.log") == "build\nup\n", out
    code, out, read = run(sh, "0.0.9")
    assert code == 0 and read("README.md") == "0.0.9", out  # 되돌리기
    code, out, read = run(sh, "0.1.0")
    assert code == 0 and "이미" in out and read("docker.log") is None, out
    for cur in ("0.2.0", "0.10.0"):  # 릴리스(0.2.0)와 같거나 더 새것이면 그대로
        code, out, read = run(sh, cur=cur)
        assert code == 0 and "이미" in out and read("docker.log") is None, out
    code, out, read = run(sh, "0.3.0")
    assert code == 1 and "되돌렸어요" in out and read("README.md") == "0.1.0" and read("app/Dockerfile") == "ok" and read("docker.log") == "build\n", out
    for bad, why in (("0.4.0", "달라요"), ("0.5.0", "건짐이 아니에요"), ("9.9.9", "받지 못했어요"), ("../x", "이상해요")):
        code, out, read = run(sh, bad)
        assert code == 1 and why in out and read("README.md") == "0.1.0" and read(".update-backup/README.md") is None, (bad, out)
    assert "git pull" in run(sh, git=True)[1] and "건짐 폴더가 아니에요" in run(sh, empty=True)[1]
    print(sh, "됨")
