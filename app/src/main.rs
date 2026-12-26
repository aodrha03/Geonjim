//! 건짐 서버: 붙여 넣은 주소를 줄 세워 하나씩 받고, /downloads/계정/ 에 저장하고, 화면에 알려 줌
mod insta;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path as UrlPath, Query, Request, State, WebSocketUpgrade, ws::Message},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use insta::Post;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    net::IpAddr,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, process::Command, sync::Notify, time::timeout};
use tokio_util::io::{ReaderStream, SyncIoBridge};
use tower_http::services::ServeDir;
use zip::{CompressionMethod, ZipWriter, result::ZipResult, write::SimpleFileOptions};

const REST: Duration = Duration::from_secs(3); // 글과 글 사이에 쉼 (몰아서 받으면 인스타가 막음)
const EVERY: i64 = 24 * 3600; // 저절로 확인하는 간격 (초). 화면에 '하루에 한 번'이라고 적혀 있음
const PAUSE: i64 = 30 * 60; // 인스타가 막으면 모두 멈추고 기다리는 시간 (초)
const SUBS: &str = ".subscriptions.json"; // 저장 폴더 맨 위에 숨겨 둠
const ALBUMS: &str = ".albums.json";
const LOGS: &str = ".log.json";
const KEEP: usize = 1000; // 기록은 이만큼만 남김
const FACE: &str = ".avatar.jpg"; // 계정 폴더마다 하나
const LOGIN: &str = "/data/session"; // 로그인 값은 비밀번호와 같으니, 화면에서 열리는 /downloads 에 두지 않음
const STUCK: &str = "지난 글 12개를 잇달아 받지 못해서 멈췄어요. 까닭을 먼저 풀고 다시 눌러 주세요.";
const PART: &str = ".geonjim-"; // 받는 중인 파일의 이름 앞에 붙임. 받다가 꺼지면 다음에 켤 때 이 이름만 치움

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Wait,
    Work,
    Fail,
}

/// 줄에 선 일 하나. link 가 "p/글번호" 면 글 받기, 계정 이름이면 새 글 확인
#[derive(Clone, Serialize)]
struct Job {
    id: u64,
    link: String,
    album: String, // 구독으로 받는 글이면 구독한 계정. 새 글 확인에 이것이 있으면 지난 글을 넘겨 가는 중
    stage: Stage,
    error: String,
    post: Option<Post>, // 글을 읽은 뒤부터 (사진이 하나씩 채워지는 것을 화면에 보여 줌)
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Sub {
    user: String,
    checked: i64, // 마지막으로 확인한 때
    #[serde(default)]
    total: u64, // Instagram 에 있는 글 수. 모르면 0
    #[serde(default)]
    past: Past,
    #[serde(skip)]
    then: Option<Past>, // 지금 쪽을 다 받으면 넘어갈 곳
}

/// 지난 글을 어디까지 받았는지
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Past {
    #[default]
    New, // 아직 안 봄
    Open,         // 로그인하지 않고 보이는 데까지
    Page(String), // 로그인해서 처음 글 쪽으로 넘겨 가는 중. 지금 받고 있는 쪽의 표시라서, 꺼졌다 켜면 이 쪽부터 다시 봄
    All,          // 처음 글까지
}

/// 구독 목록 파일
#[derive(Default, Serialize, Deserialize)]
struct Follow {
    auto: bool, // 저절로 확인할지. Instagram 약관이 허락 없는 자동 수집을 금지해서, 사용자가 직접 켤 때만 함
    #[serde(default)]
    gated: bool, // 로그인해야 보이는 글도 받을지. 글마다 로그인을 쓰면 계정이 제한될 수 있어서, 사용자가 직접 켤 때만 함
    subs: Vec<Sub>,
}

/// 기록 한 줄
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Line {
    at: i64,
    kind: Kind,
    who: String,  // 계정. 모르면 빔
    link: String, // Job 의 link 와 같음
    text: String, // 못 받은 까닭
    n: usize,     // 받은 글 · 찾은 글 수
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Got,   // 글을 받음. 같은 계정이 이어지면 한 줄로 모음
    Fail,  // 못 받음
    Check, // 새 글 확인
    Rest,  // 막혀서 쉼
    Enter, // 로그인
    Leave, // 로그아웃
}

/// 마음에 든 글을 이름 붙여 모아 둔 것. 파일은 그대로 두고 글 번호만 적음 (한 글을 여러 앨범에 담을 수 있게)
#[derive(Clone, Serialize, Deserialize)]
struct Album {
    name: String,
    codes: Vec<String>, // 담은 순서대로
}

// shortcut: 붙여 넣은 글의 줄은 메모리에만 있어 다시 켜면 사라짐 (구독은 이어 받음), 한 번에 수십 개씩 붙여 넣게 되면 파일로 남기기
#[derive(Default)]
struct Inner {
    jobs: Vec<Job>,
    posts: Vec<Post>, // 받은 순서대로
    follow: Follow,
    albums: Vec<Album>, // 새로 만든 것부터
    logs: Vec<Line>,    // 오래된 것부터
    logged: u64,        // 기록이 바뀔 때마다 오름
    rev: u64,         // posts · 앨범 · 계정 사진이 바뀔 때마다 오름 (화면은 이게 바뀌었을 때만 목록을 다시 받아 감)
    paused: i64,      // 이때까지 모두 쉼 (인스타가 막았을 때)
    last_id: u64,
    session: String, // Instagram 로그인 값. 비었으면 로그인하지 않음. 화면이나 기록에 내보내지 않음
    key: Option<(i64, insta::Key)>, // 그 값으로 받은 것과 받은 때
    window: String, // 열려 있는 로그인 창의 열쇠. 연 사람만 알아서, 같은 집의 다른 기기는 그 창을 못 봄
}

/// 계정 하나를 확인해서 알아낸 것
struct Found {
    codes: Vec<String>,
    total: u64,
    past: Past,
    then: Option<Past>,
}

struct App {
    dir: PathBuf,
    http: reqwest::Client,
    wake: Notify,
    inner: Mutex<Inner>,
}

impl Inner {
    /// 기록을 남김
    fn log(&mut self, kind: Kind, who: &str, link: &str, text: &str, n: usize) {
        self.logged += 1;
        let line = Line { at: now(), kind, who: who.into(), link: link.into(), text: text.into(), n };
        match self.logs.last_mut() {
            Some(last) if kind == Kind::Got && last.kind == kind && last.who == who => *last = Line { n: last.n + n, ..line },
            _ => {
                self.logs.retain(|l| kind != Kind::Fail || l.kind != kind || l.link != link); // 같은 글을 또 못 받으면 새 줄만
                self.logs.push(line);
            }
        }
        if self.logs.len() > KEEP {
            // 못 받은 글은 다시 받을 수 있게 되도록 남기고, 다른 것부터 지움
            let old = self.logs.iter().position(|l| l.kind != Kind::Fail).unwrap_or(0);
            self.logs.remove(old);
        }
    }
    /// 줄에 세움. 이미 서 있으면 false, 실패했던 것이면 새로 세움
    fn push(&mut self, link: String, album: &str) -> bool {
        let old = self.jobs.iter().position(|j| j.link == link);
        if old.is_some_and(|i| self.jobs[i].stage != Stage::Fail) {
            return false;
        }
        let album = old.map(|i| self.jobs.remove(i).album).filter(|a| !a.is_empty()).unwrap_or(album.into());
        self.last_id += 1;
        self.jobs.push(Job { id: self.last_id, link, album, stage: Stage::Wait, error: String::new(), post: None });
        true
    }
    /// 구독한 계정의 최근 글 가운데 처음 보는 것만 줄에 세움 (오래된 것부터).
    /// 한 번이라도 받은 글은 파일이 없어도 건너뜀 — 폴더에서 지운 사진이 다음 확인 때 되살아나지 않게
    fn push_new(&mut self, user: &str, codes: Vec<String>) {
        for code in codes.into_iter().rev() {
            if !self.posts.iter().any(|p| p.code == code) {
                self.push(format!("p/{code}"), user);
            }
        }
    }
    /// 로그인했으면 처음 글까지 받지 않은 구독을 모두 줄에 세움 (로그인한 바로 뒤, 받다가 꺼졌다 켠 뒤)
    fn resume(&mut self) {
        let left: Vec<_> = self.follow.subs.iter().filter(|s| !self.session.is_empty() && s.past != Past::All).map(|s| s.user.clone()).collect();
        for user in left {
            self.push(user, "");
        }
    }
    /// 다음에 할 일. 구독으로 받는 글이 수천 개 밀려 있어도 직접 시킨 것부터
    fn take(&mut self) -> Option<(u64, String, String)> {
        let j = self.jobs.iter_mut().filter(|j| j.stage == Stage::Wait).min_by_key(|j| !j.album.is_empty())?;
        j.stage = Stage::Work;
        Some((j.id, j.link.clone(), j.album.clone()))
    }
    /// 저절로 확인할 때가 된 계정
    fn due(&self, now: i64) -> Vec<String> {
        self.follow.subs.iter().filter(|s| self.follow.auto && now - s.checked >= EVERY).map(|s| s.user.clone()).collect()
    }
    /// 확인을 시작함: 어디를 볼 차례인지와 로그인했는지
    fn begin(&mut self, id: u64, user: &str) -> Result<(Past, bool), String> {
        let member = !self.session.is_empty();
        let Some(s) = self.follow.subs.iter_mut().find(|s| s.user == user) else { return Ok((Past::New, member)) };
        s.checked = now(); // 확인한 때를 먼저 적음: 실패해도 1분마다 다시 두드리지 않고 다음 차례를 기다리게
        // 디스크가 찼거나 페이지 구조가 바뀌면 모든 글이 실패하니, 수천 개를 헛되이 두드리지 않게
        if s.then.is_some() && self.jobs.iter().filter(|j| j.stage == Stage::Fail && j.album == user && j.id + 12 >= id).count() >= 12 {
            return Err(STUCK.into());
        }
        if let Some(next) = s.then.take() {
            s.past = next; // 이 일은 앞 쪽의 글 뒤에 서 있었으니, 앞 쪽은 다 받음
        }
        Ok((s.past.clone(), member))
    }
    /// 찾은 글을 줄에 세우고 어디까지 봤는지 적음. 그 사이에 줄에서 빠진 일이면 false
    fn found(&mut self, id: u64, user: &str, f: Found, ok: bool) -> bool {
        if !self.jobs.iter().any(|j| j.id == id) {
            return false;
        }
        let before = self.jobs.len();
        self.push_new(user, f.codes);
        if f.then.is_none() { // 지난 글을 한 쪽씩 넘기는 것까지 적으면 너무 많음
            self.log(Kind::Check, user, user, "", self.jobs.len() - before);
        }
        if !self.follow.subs.iter().any(|s| s.user == user) {
            self.follow.subs.push(Sub { user: user.into(), checked: now(), ..Default::default() });
            self.rev += 1;
        }
        let member = !self.session.is_empty();
        let s = self.follow.subs.iter_mut().find(|s| s.user == user).unwrap();
        (s.past, s.then) = (if member && f.past == Past::Open { Past::Page(String::new()) } else { f.past }, f.then);
        if f.total > 0 {
            s.total = f.total;
        }
        // 지난 글이 남았으면, 방금 세운 글을 다 받은 뒤에 이어서 보게 맨 뒤에 다시 섬
        if member && ok && matches!(s.past, Past::Page(_)) {
            self.jobs.retain(|j| j.id != id);
            self.push(user.into(), user);
        }
        true
    }
    /// 앨범에 담거나 뺌. 처음 보는 이름이면 앨범이 생기고, 다 빼면 없어짐
    fn put(&mut self, name: &str, codes: &[String], on: bool) {
        if on && !self.albums.iter().any(|a| a.name == name) {
            self.albums.insert(0, Album { name: name.into(), codes: vec![] });
        }
        for a in self.albums.iter_mut().filter(|a| a.name == name) {
            a.codes.retain(|c| !codes.contains(c));
            if on {
                a.codes.extend(self.posts.iter().map(|p| &p.code).filter(|c| codes.contains(c)).cloned());
            }
        }
        self.albums.retain(|a| !a.codes.is_empty());
        self.rev += 1;
    }
    /// 일 하나를 마침
    fn finish(&mut self, id: u64, result: Result<Option<Post>, String>) {
        let job = self.jobs.iter().position(|j| j.id == id);
        match (result, job) {
            (Ok(post), _) => {
                self.jobs.retain(|j| j.id != id);
                if let Some(post) = post {
                    self.log(Kind::Got, &post.album, &format!("p/{}", post.code), "", 1);
                    self.posts.retain(|p| p.code != post.code);
                    self.posts.push(post);
                    self.rev += 1;
                }
            }
            // 막히면 하던 일을 도로 줄에 세우고 모두 쉼. 길을 돌아가거나 계속 두드리지 않음
            (Err(e), job) if e == insta::BLOCKED => {
                self.paused = now() + PAUSE;
                self.log(Kind::Rest, "", "", insta::BLOCKED, 0);
                if let Some(i) = job {
                    self.jobs[i] = Job { stage: Stage::Wait, post: None, ..self.jobs[i].clone() };
                }
            }
            (Err(error), Some(i)) => {
                let Job { link, album, .. } = self.jobs[i].clone();
                self.log(Kind::Fail, if link.contains('/') { &album } else { &link }, &link, &error, 0);
                self.jobs[i] = Job { stage: Stage::Fail, error, post: None, ..self.jobs[i].clone() };
            }
            (Err(_), None) => {}
        }
    }
}

impl App {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }
    /// 이미 다 받아 둔 글. 폴더에서 한 장이라도 지웠으면 아닌 것으로 봄 (다시 받을 수 있게)
    fn saved(&self, code: &str) -> Option<Post> {
        self.lock().posts.iter().find(|p| p.code == code && p.items.iter().all(|i| self.dir.join(&i.file).exists())).cloned()
    }
    /// 로그인해야 보이는 글도 받기로 했고, 로그인해 두었는지
    fn members_too(&self) -> bool {
        let g = self.lock();
        g.follow.gated && !g.session.is_empty()
    }
    /// 지난 글 목록을 넘길 때 보낼 값. 오래되면 통하지 않아서 한 시간마다 새로 받음
    async fn key(&self) -> Result<insta::Key, String> {
        let (session, had) = {
            let g = self.lock();
            (g.session.clone(), g.key.clone())
        };
        if let Some((at, key)) = had && now() - at < 3600 {
            return Ok(key);
        }
        let key = insta::enter(&self.http, &session).await?;
        self.lock().key = Some((now(), key.clone()));
        Ok(key)
    }
    /// 기록을 파일로. 못 써도 받기는 계속함
    // shortcut: 바뀔 때마다 통째로 씀 (1,000줄에 0.2MB 쯤), 더 길게 남기게 되면 한 줄씩 덧붙이기
    fn save_log(&self, g: &Inner) {
        if let Err(e) = write_json(&self.dir.join(LOGS), &g.logs) {
            eprintln!("기록: {e}");
        }
    }
    fn forget_login(&self) -> Result<(), String> {
        let mut g = self.lock();
        g.log(Kind::Leave, "", "", "", 0);
        self.save_log(&g);
        (g.session, g.key) = (String::new(), None);
        match fs::remove_file(LOGIN) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("로그인 값을 지우지 못했어요. data 폴더의 session 파일을 직접 지워 주세요. ({e})")),
            _ => Ok(()),
        }
    }
}

#[tokio::main]
async fn main() {
    let dir = PathBuf::from("/downloads");
    let posts = load(&dir);
    let (follow, albums): (Follow, Vec<Album>) = (read_json(&dir.join(SUBS)), read_json(&dir.join(ALBUMS)));
    println!("받아 둔 글 {}개, 구독 {}개를 불러옴 (저절로 받기 {})", posts.len(), follow.subs.len(), if follow.auto { "켜짐" } else { "꺼짐" });
    let mut inner = Inner { posts, follow, albums, logs: read_json(&dir.join(LOGS)), logged: now() as u64, /* 다시 켜면 화면이 새로 받아 가게 */ session: fs::read_to_string(LOGIN).unwrap_or_default(), ..Default::default() };
    inner.resume();
    let app = Arc::new(App { http: insta::client(), wake: Notify::new(), inner: Mutex::new(inner), dir });
    tokio::spawn(worker(app.clone()));
    tokio::spawn(timer(app.clone()));
    let router = Router::new()
        .route("/", get(|| async { page("text/html; charset=utf-8", include_str!("../web/index.html")) }))
        .route("/app.js", get(|| async { page("text/javascript; charset=utf-8", include_str!("../web/app.js")) }))
        .route("/dom.js", get(|| async { page("text/javascript; charset=utf-8", include_str!("../web/dom.js")) }))
        .route("/sea.js", get(|| async { page("text/javascript; charset=utf-8", include_str!("../web/sea.js")) }))
        .route("/style.css", get(|| async { page("text/css; charset=utf-8", include_str!("../web/style.css")) }))
        .route("/icon.svg", get(|| async { page("image/svg+xml", include_str!("../web/icon.svg")) }))
        .route("/licenses.txt", get(|| async { page("text/plain; charset=utf-8", include_str!("../web/licenses.txt")) }))
        .route("/font.woff2", get(|| async { page("font/woff2", include_bytes!("../web/font.woff2")) }))
        .route("/api/state", get(state))
        .route("/api/posts", get(posts_list).delete(remove))
        .route("/api/albums", post(put_album))
        .route("/api/zip", get(pack))
        .route("/api/jobs", post(add).delete(stop))
        .route("/api/jobs/{id}", delete(dismiss))
        .route("/api/subs/{user}", delete(unsubscribe))
        .route("/api/auto", put(set_auto))
        .route("/api/gated", put(set_gated))
        .route("/api/log", get(log_list).delete(log_clear))
        .route("/api/login", put(login).delete(logout))
        .route("/api/login/window", post(window_open))
        .route("/api/login/window/{key}", get(window_view).put(window_done).delete(window_close))
        .nest_service("/novnc", ServeDir::new("/novnc"))
        .nest_service("/files", ServeDir::new(&app.dir))
        .layer(middleware::from_fn(guard))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.expect("8000 포트를 열지 못함");
    axum::serve(listener, router).await.expect("서버가 멈춤");
}

fn page(kind: &'static str, body: impl IntoResponse) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-cache")], body)
}

async fn state(State(app): State<Arc<App>>) -> Json<Value> {
    let g = app.lock();
    Json(json!({ "rev": g.rev, "jobs": g.jobs, "subs": g.follow.subs, "auto": g.follow.auto, "gated": g.follow.gated, "paused": g.paused, "login": !g.session.is_empty(), "logged": g.logged, "version": env!("CARGO_PKG_VERSION") }))
}

/// 받은 글과 사진이 있는 계정. 폴더에서 지운 사진은 빼고 보여 줌.
/// 직접 넣은 글은 받은 때, 구독으로 받은 글은 올라온 때 자리에 (지난 글 수천 개를 받아도 새 글이 밀려나지 않게)
async fn posts_list(State(app): State<Arc<App>>) -> Json<Value> {
    let (mut list, subs, albums) = {
        let g = app.lock();
        (g.posts.clone(), g.follow.subs.clone(), g.albums.clone())
    };
    let mut faces: Vec<String> = list.iter().map(|p| p.album.clone()).chain(subs.into_iter().map(|s| s.user)).collect();
    faces.sort();
    faces.dedup();
    // 파일마다 있는지 묻지 않고 폴더를 한 번씩만 읽음 (글이 수천 개여도 빠르게)
    let there: HashSet<PathBuf> = faces.iter().flat_map(|album| inside(&app.dir.join(album))).collect();
    faces.retain(|album| there.contains(&app.dir.join(album).join(FACE)));
    for p in &mut list {
        p.items.retain(|i| there.contains(&app.dir.join(&i.file)));
    }
    list.retain(|p| !p.items.is_empty());
    list.reverse();
    list.sort_by_key(|p| Reverse(if p.sub { p.taken } else { p.saved }));
    Json(json!({ "posts": list, "faces": faces, "albums": albums }))
}

/// 글 지우기: 사진과 영상 파일만 지움. 글 정보(.글번호.json)는 남겨야 구독이 다시 받지 않음 (push_new)
async fn remove(State(app): State<Arc<App>>, Json(codes): Json<Vec<String>>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    g.rev += 1;
    for i in g.posts.iter().filter(|p| codes.contains(&p.code)).flat_map(|p| &p.items) {
        for f in [&i.file, &i.poster].into_iter().filter(|f| !f.is_empty()) {
            match fs::remove_file(app.dir.join(f)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("지우지 못한 파일이 있어요. ({e})"))),
                _ => {}
            }
        }
    }
    for name in g.albums.iter().map(|a| a.name.clone()).collect::<Vec<_>>() {
        g.put(&name, &codes, false);
    }
    note(&app, ALBUMS, &g.albums)
}

#[derive(Deserialize)]
struct Change {
    name: String,
    codes: Vec<String>,
    on: bool,
}

async fn put_album(State(app): State<Arc<App>>, Json(c): Json<Change>) -> Result<StatusCode, (StatusCode, String)> {
    let name = c.name.trim();
    if !(1..=40).contains(&name.chars().count()) {
        return Err((StatusCode::BAD_REQUEST, "앨범 이름은 1~40자로 적어 주세요.".into()));
    }
    let mut g = app.lock();
    g.put(name, &c.codes, c.on);
    note(&app, ALBUMS, &g.albums)
}

#[derive(Deserialize)]
struct Picked {
    codes: String, // 쉼표로 이은 글 번호. 주소 길이 때문에 한 번에 5,000개쯤까지라, 화면이 3,000개씩 나눠 보냄
}

/// 고른 글의 사진과 영상을 zip 하나로. 디스크에 따로 만들지 않고 묶는 대로 흘려보냄
async fn pack(State(app): State<Arc<App>>, Query(picked): Query<Picked>) -> impl IntoResponse {
    let codes: Vec<&str> = picked.codes.split(',').collect();
    let files: Vec<String> = app.lock().posts.iter().filter(|p| codes.contains(&p.code.as_str())).flat_map(|p| p.items.iter().map(|i| i.file.clone())).collect();
    let (to, from) = tokio::io::duplex(256 * 1024);
    let to = SyncIoBridge::new(to);
    tokio::task::spawn_blocking(move || {
        if let Err(e) = zip_files(to, &app.dir, &files) {
            eprintln!("zip: {e}"); // 받는 쪽에서 그만두면 여기로 옴
        }
    });
    ([(header::CONTENT_TYPE, "application/zip"), (header::CONTENT_DISPOSITION, "attachment")], Body::from_stream(ReaderStream::new(from)))
}

/// 사진과 영상은 이미 줄어든 파일이라 압축하지 않고 묶기만 함. 폴더에서 지운 파일은 건너뜀
// shortcut: 묶는 도중에 디스크에서 못 읽으면 덜 된 zip 으로 끝나고 까닭은 로그에만 남음, 그런 일이 생기면 받는 쪽에도 오류로 끊기게
fn zip_files(to: impl Write, dir: &Path, files: &[String]) -> ZipResult<()> {
    let mut zip = ZipWriter::new_stream(to);
    for f in files {
        let Ok(mut file) = fs::File::open(dir.join(f)) else { continue };
        zip.start_file(f.as_str(), SimpleFileOptions::default().compression_method(CompressionMethod::Stored))?;
        io::copy(&mut file, &mut zip)?;
    }
    zip.finish()?;
    Ok(())
}

#[derive(Deserialize)]
struct Pasted {
    text: String,
}

async fn add(State(app): State<Arc<App>>, Json(pasted): Json<Pasted>) -> Result<Json<Value>, (StatusCode, &'static str)> {
    let links = insta::links(&pasted.text);
    if links.is_empty() {
        let user = insta::account(&pasted.text).ok_or((StatusCode::BAD_REQUEST, "글이나 계정 주소를 넣어 주세요. 스토리는 아직 못 받아요."))?;
        app.lock().push(user.clone(), ""); // 구독은 확인이 잘 끝나면 생김 (없는 계정이 남지 않게)
        app.wake.notify_one();
        return Ok(Json(json!({ "account": user })));
    }
    let (mut added, mut known) = (0, 0);
    for link in links {
        let have = app.saved(link.rsplit('/').next().unwrap_or("")).is_some();
        if !have && app.lock().push(link, "") {
            added += 1;
        } else {
            known += 1;
        }
    }
    app.wake.notify_one();
    Ok(Json(json!({ "added": added, "known": known })))
}

/// 실패 알림 닫기
async fn dismiss(State(app): State<Arc<App>>, UrlPath(id): UrlPath<u64>) -> StatusCode {
    app.lock().jobs.retain(|j| j.id != id || j.stage != Stage::Fail);
    StatusCode::NO_CONTENT
}

/// 그만: 줄 선 것을 모두 뺌 (받고 있는 글 하나는 마저 받음)
async fn stop(State(app): State<Arc<App>>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    let g = &mut *g;
    // 지난 글을 넘겨 가던 계정은 여기까지만 받은 것으로 침 (다음에 새 글을 확인할 때 저절로 다시 시작하지 않게)
    for s in g.follow.subs.iter_mut().filter(|s| g.jobs.iter().any(|j| j.stage != Stage::Fail && j.link == s.user && j.album == s.user)) {
        (s.past, s.then) = (Past::All, None);
    }
    g.jobs.retain(|j| j.stage == Stage::Fail || j.stage == Stage::Work && j.link.contains('/'));
    note(&app, SUBS, &g.follow)
}

/// 구독 끊기. 줄 선 글도 빼고, 받아 둔 사진은 그대로 둠
async fn unsubscribe(State(app): State<Arc<App>>, UrlPath(user): UrlPath<String>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    g.follow.subs.retain(|s| s.user != user);
    g.jobs.retain(|j| j.link != user && (j.album != user || j.stage == Stage::Work));
    note(&app, SUBS, &g.follow)
}

/// 저절로 받기 켜고 끄기
async fn set_auto(State(app): State<Arc<App>>, Json(on): Json<bool>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    g.follow.auto = on;
    note(&app, SUBS, &g.follow)
}

/// 로그인해야 보이는 글도 받기 켜고 끄기
async fn set_gated(State(app): State<Arc<App>>, Json(on): Json<bool>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    g.follow.gated = on;
    note(&app, SUBS, &g.follow)
}

/// 기록. 새것부터
async fn log_list(State(app): State<Arc<App>>) -> Json<Vec<Line>> {
    Json(app.lock().logs.iter().rev().cloned().collect())
}

async fn log_clear(State(app): State<Arc<App>>) -> Result<StatusCode, (StatusCode, String)> {
    let mut g = app.lock();
    g.logs.clear();
    g.logged += 1;
    note(&app, LOGS, &g.logs)
}

/// 브라우저에서 복사한 로그인 값(sessionid)을 받아 둠
async fn login(State(app): State<Arc<App>>, Json(pasted): Json<Pasted>) -> Result<StatusCode, (StatusCode, String)> {
    keep(&app, &pasted.text).await
}

/// 로그인 창 상자(login/server.py)에 시킴
async fn chrome(what: &str) -> Result<String, (StatusCode, String)> {
    let ask = reqwest::Client::new().post(format!("http://login:8000/{what}")).timeout(Duration::from_secs(60)).send();
    let answer = async { ask.await?.error_for_status()?.text().await };
    answer.await.map_err(|_| (StatusCode::BAD_GATEWAY, "로그인 창이 켜져 있지 않아요. 다시 열어 보고, 안 되면 docker compose up -d --build 를 다시 해 주세요.".into()))
}

/// 로그인 창 열기. 열려 있던 창은 닫히고 새로 열림
async fn window_open(State(app): State<Arc<App>>) -> Result<String, (StatusCode, String)> {
    let mut dice = [0; 16];
    fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut dice)).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let key: String = dice.iter().map(|b| format!("{b:02x}")).collect();
    app.lock().window.clear(); // 여는 동안 앞사람이 새 창을 보지 못하게
    chrome("open").await?;
    app.lock().window = key.clone();
    Ok(key)
}

impl App {
    fn opened(&self, key: &str) -> Result<(), (StatusCode, String)> {
        let g = self.lock();
        if g.window.is_empty() || g.window != key { Err((StatusCode::NOT_FOUND, "로그인 창이 닫혔어요. 다시 열어 주세요.".into())) } else { Ok(()) }
    }
}

/// 크롬 화면과 누른 것을 주고받음
async fn window_view(State(app): State<Arc<App>>, UrlPath(key): UrlPath<String>, up: WebSocketUpgrade) -> Result<Response, (StatusCode, String)> {
    app.opened(&key)?;
    let mut vnc = TcpStream::connect("login:5900").await.map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(up.on_upgrade(async move |mut page| {
        let mut buf = vec![0; 64 * 1024];
        loop {
            tokio::select! {
                got = page.recv() => match got {
                    Some(Ok(Message::Binary(bytes))) => if vnc.write_all(&bytes).await.is_err() { break },
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => break,
                },
                got = vnc.read(&mut buf) => match got {
                    Ok(n) if n > 0 => if page.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() { break },
                    _ => break,
                },
            }
        }
    }))
}

/// 로그인을 끝냄: 크롬에서 sessionid 만 꺼내 두고 크롬은 끔
async fn window_done(State(app): State<Arc<App>>, UrlPath(key): UrlPath<String>) -> Result<StatusCode, (StatusCode, String)> {
    app.opened(&key)?;
    let session = chrome("session").await?;
    if session.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "아직 로그인이 끝나지 않았어요. 창에서 로그인을 마친 뒤 눌러 주세요.".into()));
    }
    keep(&app, &session).await?;
    window_close(State(app), UrlPath(key)).await
}

async fn window_close(State(app): State<Arc<App>>, UrlPath(key): UrlPath<String>) -> Result<StatusCode, (StatusCode, String)> {
    app.opened(&key)?;
    app.lock().window.clear();
    chrome("close").await.map(|_| StatusCode::NO_CONTENT)
}

/// 로그인 값이 통하는지 보고 받아 둠. 구독한 계정의 지난 글 목록과, 설정에서 켰으면 로그인해야 보이는 글에 씀
async fn keep(app: &App, text: &str) -> Result<StatusCode, (StatusCode, String)> {
    let session = insta::session(text).ok_or((StatusCode::BAD_REQUEST, "sessionid 값이 아니에요. 이름이 ‘sessionid’인 줄의 값을 복사해 주세요.".to_string()))?;
    let wrong = "Instagram이 이 로그인을 받아 주지 않아요. instagram.com 에서 확인할 것이 남아 있는지 보고 다시 해 주세요.";
    let key = insta::enter(&app.http, &session).await.map_err(|e| (StatusCode::BAD_REQUEST, if insta::lost(&e) { wrong.into() } else { e }))?;
    // 주인만 읽을 수 있는 파일로
    let kept = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(LOGIN).and_then(|mut f| f.write_all(session.as_bytes()));
    kept.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("로그인 값을 저장하지 못했어요. docker-compose.yml 의 data 폴더를 확인해 주세요. ({e})")))?;
    let mut g = app.lock();
    (g.session, g.key) = (session, Some((now(), key)));
    g.log(Kind::Enter, "", "", "", 0);
    app.save_log(&g);
    g.resume();
    app.wake.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

/// 받아 둔 로그인 값을 지움. 브라우저의 로그인은 그대로
async fn logout(State(app): State<Arc<App>>) -> Result<StatusCode, (StatusCode, String)> {
    app.forget_login().map(|_| StatusCode::NO_CONTENT).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

/// 바뀐 것을 저장 폴더 맨 위의 숨김 파일에 적고 답함
fn note(app: &App, file: &str, value: &impl Serialize) -> Result<StatusCode, (StatusCode, String)> {
    write_json(&app.dir.join(file), value).map(|_| StatusCode::NO_CONTENT).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

/// 확인할 때가 된 구독을 줄에 세움
async fn timer(app: Arc<App>) {
    loop {
        {
            let mut g = app.lock();
            for user in g.due(now()) {
                g.push(user, "");
            }
        }
        app.wake.notify_one();
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// 계정의 글을 찾아 줄에 세우고, 처음이면 구독에 넣음. 로그인했으면 처음 글까지 한 번에 한 쪽씩 넘겨 감
async fn check(app: &App, id: u64, user: &str) -> Result<(), String> {
    let (past, member) = app.lock().begin(id, user)?;
    let mut trouble = None;
    let found = if let (Past::Page(after), true) = (&past, member) {
        let page = insta::turn(&app.http, &app.key().await?, user, after).await?;
        Found { codes: page.codes, total: 0, then: Some(page.next.filter(|n| n != after).map_or(Past::All, Past::Page)), past } // 같은 쪽을 또 가리키면 끝난 것으로 봄
    } else {
        let mut seen = insta::recent(&app.http, user).await?;
        save_face(app, user, &seen.face_src).await;
        for _ in 1..insta::OPEN_PAGES {
            // 두 번째부터는 전에 받은 글이 나올 때까지만. 첫 쪽이 모두 새 글일 때나 더 넘김
            let met = past != Past::New && seen.page.codes.last().is_some_and(|c| app.lock().posts.iter().any(|p| p.code == *c));
            let Some(after) = seen.page.next.clone().filter(|_| !met) else { break };
            tokio::time::sleep(REST).await;
            match insta::turn(&app.http, &seen.key, &seen.id, &after).await {
                Ok(page) => {
                    seen.page.codes.extend(page.codes);
                    seen.page.next = page.next;
                }
                Err(e) => {
                    trouble = Some(e); // 앞 쪽에서 찾은 글은 받고, 까닭은 맨 끝에 알림
                    break;
                }
            }
        }
        let past = if trouble.is_some() { past } else if seen.page.next.is_none() { Past::All } else if past == Past::New { Past::Open } else { past };
        Found { codes: seen.page.codes, total: seen.total, then: None, past }
    };
    let mut g = app.lock();
    if !g.found(id, user, found, trouble.is_none()) {
        return Ok(()); // 확인하는 사이에 구독을 끊거나 그만둠
    }
    write_json(&app.dir.join(SUBS), &g.follow)?;
    trouble.map_or(Ok(()), Err)
}

async fn worker(app: Arc<App>) {
    loop {
        let rest = app.lock().paused - now();
        if rest > 0 {
            tokio::time::sleep(Duration::from_secs(rest as u64)).await;
        }
        let next = app.lock().take();
        let Some((id, link, album)) = next else {
            app.wake.notified().await;
            continue;
        };
        let result = if link.contains('/') { save(&app, id, &link, &album).await.map(Some) } else { check(&app, id, &link).await.map(|_| None) };
        if let Err(e) = &result {
            eprintln!("{link}: {e}");
            if insta::lost(e) && let Err(e) = app.forget_login() {
                eprintln!("{e}");
            }
        }
        {
            let mut g = app.lock();
            g.finish(id, result);
            app.save_log(&g);
        }
        tokio::time::sleep(REST).await;
    }
}

/// 계정 사진. 없으면 화면에 첫 글자로 나오니 못 받아도 넘어감
// shortcut: 한 번 받으면 바뀌어도 그대로 둠, 새 사진이 필요해지면 확인할 때마다 다시 받기
async fn save_face(app: &App, album: &str, src: &str) {
    let dir = app.dir.join(album);
    if src.is_empty() || dir.join(FACE).exists() {
        return;
    }
    let got = match tokio::fs::create_dir_all(&dir).await {
        Ok(()) => download(&app.http, src, &dir, ".avatar").await,
        Err(e) => Err(disk(e)),
    };
    if let Err(e) = got {
        eprintln!("{album} 계정 사진: {e}");
    }
}

async fn save(app: &App, id: u64, link: &str, album: &str) -> Result<Post, String> {
    let mut post = match insta::read(&app.http, link).await {
        Err(e) if e == insta::LOGIN && app.members_too() => {
            tokio::time::sleep(REST).await;
            insta::read_in(&app.http, link, &app.key().await?).await?
        }
        got => got?,
    };
    if let Some(have) = app.saved(&post.code) {
        return Ok(have); // 공유 링크는 열어 봐야 어느 글인지 알 수 있어서 여기서 한 번 더 봄
    }
    (post.saved, post.sub) = (now(), !album.is_empty());
    // 전에 받은 적 있으면 그 폴더로 (같은 글이 두 폴더에 생기지 않게)
    let before = app.lock().posts.iter().find(|p| p.code == post.code).map(|p| p.album.clone());
    if let Some(album) = before.or((!album.is_empty()).then(|| album.into())) {
        post.album = album;
    }
    let show = |post: &Post| {
        if let Some(j) = app.lock().jobs.iter_mut().find(|j| j.id == id) {
            j.post = Some(post.clone());
        }
    };
    show(&post);
    let dir = app.dir.join(&post.album);
    tokio::fs::create_dir_all(&dir).await.map_err(disk)?;
    if post.user == post.album {
        save_face(app, &post.album, &post.face_src).await;
    }
    for n in 0..post.items.len() {
        let name = format!("{}_{}_{:02}", kst_date(post.taken), post.code, n + 1);
        if !post.items[n].poster_src.is_empty() {
            let file = download(&app.http, &post.items[n].poster_src, &dir, &format!(".{name}")).await?;
            post.items[n].poster = format!("{}/{file}", post.album);
        }
        let big = match &post.items[n].hd {
            Some(hd) => merge(&app.http, hd, &dir, &name).await.inspect_err(|e| eprintln!("{name} 1080p: {e}")).ok(),
            None => None,
        };
        let file = match big {
            Some(file) => file,
            None => download(&app.http, &post.items[n].src, &dir, &name).await?, // 1080p 가 안 되면 바로 주는 720p 로
        };
        post.items[n].file = format!("{}/{file}", post.album);
        show(&post);
    }
    // 이 파일이 있어야 '다 받은 글'이라 맨 끝에 씀. 받다 만 글은 목록에 나오지 않고, 다시 받으면 덮어씀
    write_json(&dir.join(format!(".{}.json", post.code)), &post)?;
    Ok(post)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// 없으면 빈 것. 깨져서 못 읽으면 빈 것으로 덮어쓰지 않게 이름을 .bad 로 바꿔 남겨 둠
fn read_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = fs::read(path) else { return T::default() };
    serde_json::from_slice(&text).unwrap_or_else(|e| {
        eprintln!("{} 을 읽지 못해 .bad 로 바꿔 둠: {e}", path.display());
        let _ = fs::rename(path, path.with_extension("bad"));
        T::default()
    })
}

/// 다 쓴 뒤에 이름을 바꿔서, 쓰다가 꺼져도 반쪽짜리 파일이 남지 않게
fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let part = path.with_extension("part");
    fs::write(&part, serde_json::to_vec(value).unwrap()).and_then(|_| fs::rename(&part, path)).map_err(disk)
}

fn disk(e: std::io::Error) -> String {
    format!("파일을 저장하지 못했어요. 저장 폴더의 남은 용량과 쓰기 권한을 확인해 주세요. ({e})")
}

/// 파일 하나를 dir 에 받고 파일 이름을 돌려줌. 다 받은 뒤에야 제 이름을 붙임
async fn download(http: &reqwest::Client, src: &str, dir: &Path, name: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(src).ok().filter(insta::allowed).ok_or("Instagram 서버가 아닌 주소라 받지 않았어요.")?;
    let cut = |_| "받다가 연결이 끊겼어요. 다시 받아 보세요.".to_string();
    let mut res = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(cut)?;
    let kind = res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    let ext = match kind.split(';').next().unwrap_or("") {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "video/mp4" => "mp4",
        "audio/mp4" => "m4a",
        _ => return Err(format!("사진도 영상도 아닌 파일이 왔어요. ({kind})")),
    };
    let (part, file) = (dir.join(format!("{PART}{name}")), format!("{name}.{ext}"));
    let done = async {
        let mut f = tokio::fs::File::create(&part).await.map_err(disk)?;
        while let Some(chunk) = res.chunk().await.map_err(cut)? {
            f.write_all(&chunk).await.map_err(disk)?;
        }
        f.flush().await.map_err(disk)?;
        tokio::fs::rename(&part, dir.join(&file)).await.map_err(disk)
    }
    .await;
    if done.is_err() {
        let _ = fs::remove_file(&part); // 받다 만 조각을 남기지 않음
    }
    done.map(|_| file)
}

/// 릴스 1080p: 따로 내려오는 영상(VP9)과 소리를 받아, 아이폰 사진첩에서도 열리는 H.264 mp4 하나로 합침
async fn merge(http: &reqwest::Client, hd: &[String; 2], dir: &Path, name: &str) -> Result<String, String> {
    let (part, mut parts) = (dir.join(format!("{PART}{name}")), vec![]);
    let made = async {
        for (n, src) in hd.iter().enumerate().filter(|(_, src)| !src.is_empty()) {
            parts.push(dir.join(download(http, src, dir, &format!("{PART}{name}.{n}")).await?));
        }
        let file = format!("{name}.mp4");
        let mut ffmpeg = Command::new("/ffmpeg");
        ffmpeg.args(["-v", "error", "-nostdin", "-y"]);
        for p in &parts {
            ffmpeg.arg("-i").arg(p);
        }
        ffmpeg.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-threads", "4", "-c:a", "copy", "-movflags", "+faststart", "-f", "mp4"]).arg(&part).kill_on_drop(true);
        let out = timeout(Duration::from_secs(1800), ffmpeg.output()).await.map_err(|_| "너무 오래 걸려서 그만둠")?.map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        tokio::fs::rename(&part, dir.join(&file)).await.map_err(disk)?;
        Ok(file)
    }
    .await;
    for p in parts.into_iter().chain([part]) {
        let _ = fs::remove_file(p);
    }
    made
}

fn inside(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// 계정 폴더마다 숨겨 둔 .글번호.json 을 모아 목록을 만듦 (따로 DB 가 없어서 폴더를 옮기면 목록도 따라감)
fn load(dir: &Path) -> Vec<Post> {
    let (parts, files): (Vec<_>, Vec<_>) = inside(dir).iter().flat_map(|account| inside(account)).partition(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PART)));
    for p in parts {
        let _ = fs::remove_file(p);
    }
    let mut posts: Vec<Post> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| serde_json::from_slice(&fs::read(p).ok()?).ok())
        .collect();
    posts.sort_by_key(|p| p.saved);
    posts
}

/// 유닉스 초 → 한국 날짜 "2026-12-23"
fn kst_date(sec: i64) -> String {
    let mut days = (sec + 9 * 3600).div_euclid(86400);
    let leap = |y: i64| i64::from((y % 4 == 0 && y % 100 != 0) || y % 400 == 0);
    let mut y = 1970;
    while days >= 365 + leap(y) {
        days -= 365 + leap(y);
        y += 1;
    }
    let mut m = 0;
    let len = [31, 28 + leap(y), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while days >= len[m] {
        days -= len[m];
        m += 1;
    }
    format!("{y}-{:02}-{:02}", m + 1, days + 1)
}

/// 막을 요청이면 까닭을 돌려줌: 다른 사이트가 내 브라우저를 시켜 받게 하는 것 · 자기 도메인을 집 안 주소로 돌려 들여다보는 것(DNS 바꿔치기)
fn refuse(req: &Request) -> Option<&'static str> {
    let head = |name| req.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (host, origin) = (head(header::HOST), head(header::ORIGIN));
    if !home_host(host) {
        return Some("집 안 주소(IP · localhost)로만 열 수 있어요.");
    }
    if req.method() != Method::GET && !origin.is_empty() && origin.split_once("://").map(|o| o.1) != Some(host) {
        return Some("다른 사이트에서 보낸 요청이라 막았어요.");
    }
    None
}

async fn guard(req: Request, next: Next) -> Response {
    if let Some(why) = refuse(&req) {
        return (StatusCode::FORBIDDEN, why).into_response();
    }
    let mut res = next.run(req).await;
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, "default-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        res.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    res
}

/// 공유기 안쪽 IP · localhost · 점 없는 이름 · .local 만 집 안 주소로 봄 (비밀번호가 없으니 포트가 바깥에 열려도 공인 IP 로는 안 열리게)
fn home_host(host: &str) -> bool {
    let name = host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(host, |(name, _)| name);
    match name.trim_matches(['[', ']']).parse::<IpAddr>() {
        // 100.64~127 은 Tailscale 같은 사설망
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local() || matches!(ip.octets(), [100, 64..=127, ..]),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => !name.contains('.') || name.ends_with(".local"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_korea() {
        assert_eq!(kst_date(0), "1970-01-01");
        assert_eq!(kst_date(1_709_132_399), "2024-02-28"); // 한국 시각 23:59:59
        assert_eq!(kst_date(1_709_132_400), "2024-02-29"); // 1초 뒤, 윤날
        assert_eq!(kst_date(1_798_729_199), "2026-12-31");
        assert_eq!(kst_date(1_798_729_200), "2027-01-01");
    }

    #[test]
    fn login_window_opens_only_with_its_key() {
        let app = App { dir: "/".into(), http: insta::client(), wake: Notify::new(), inner: Mutex::new(Inner::default()) };
        assert!(app.opened("").is_err()); // 열린 창이 없으면 빈 열쇠도 안 됨
        app.lock().window = "abc".into();
        assert!(app.opened("abc").is_ok() && app.opened("abd").is_err() && app.opened("").is_err());
    }

    #[test]
    fn home_addresses_only() {
        for h in ["localhost:8087", "127.0.0.1:8087", "192.168.0.20:8087", "[::1]:8087", "[::1]", "mac.local:8087", "nas", "10.0.0.5", "100.101.5.9:8087", "[fd00::2]:8087"] {
            assert!(home_host(h), "{h}");
        }
        for h in ["evil.com", "evil.com:8087", "192.168.0.20.evil.com", "localhost.evil.com:8087", "8.8.8.8:8087", "100.128.0.1", "[2001:4860::8]:8087"] {
            assert!(!home_host(h), "{h}");
        }
    }

    #[test]
    fn refuses_other_sites() {
        let ask = |method: &str, origin: &str| {
            let req = Request::builder().method(method).header("host", "192.168.0.20:8087").header("origin", origin);
            refuse(&req.body(axum::body::Body::empty()).unwrap()).is_some()
        };
        assert!(!ask("POST", "http://192.168.0.20:8087") && !ask("GET", "https://evil.com"));
        for origin in ["https://evil.com", "null", "http://192.168.0.20:9999", "http://192.168.0.20"] {
            assert!(ask("POST", origin) && ask("DELETE", origin), "{origin}");
        }
    }

    #[test]
    fn subscription_queues_only_unseen_posts() {
        let mut g = Inner::default();
        // 받은 적 있는 글 (파일은 지워지고 없음)
        g.posts.push(serde_json::from_value(json!({"code": "seen", "user": "nasa", "text": "", "taken": 1, "saved": 1, "items": []})).unwrap());
        g.push_new("nasa", vec!["newest".into(), "seen".into(), "older".into()]);
        g.push_new("nasa", vec!["newest".into()]); // 줄에 선 것은 또 세우지 않음
        let queue: Vec<_> = g.jobs.iter().map(|j| (j.link.as_str(), j.album.as_str())).collect();
        assert_eq!(queue, [("p/older", "nasa"), ("p/newest", "nasa")]);
        // 실패한 것을 손으로 다시 받아도 구독한 계정 폴더로 감
        g.jobs[0].stage = Stage::Fail;
        assert!(g.push("p/older".into(), "") && g.jobs[1].album == "nasa" && g.jobs.len() == 2);
    }

    #[test]
    fn checks_by_itself_only_when_turned_on() {
        let mut g = Inner::default();
        g.follow.subs = [("old", 0), ("fresh", EVERY)].map(|(user, checked)| Sub { user: user.into(), checked, ..Default::default() }).into();
        assert!(g.due(EVERY + 1).is_empty()); // 처음에는 꺼져 있음
        g.follow.auto = true;
        assert_eq!(g.due(EVERY + 1), ["old"]);
        assert_eq!(g.due(EVERY - 1), Vec::<String>::new());
    }

    fn post(code: &str) -> Post {
        serde_json::from_value(json!({"code": code, "user": "nasa", "album": "nasa", "text": "", "taken": 1, "saved": 1, "items": []})).unwrap()
    }
    /// n 쪽의 글 12개
    fn sheet(n: u32, past: Past, then: Option<Past>) -> Found {
        Found { codes: (0..12).map(|i| format!("sheet-{n}-{i:02}")).collect(), total: 40, past, then }
    }

    #[test]
    fn walks_back_to_the_first_post() {
        let page = |mark: &str| Past::Page(mark.into());
        let mut g = Inner { session: "로그인 값".into(), ..Default::default() };
        // 줄에 선 글을 모두 받고, 그 뒤에 서 있던 확인을 시작함
        let next = |g: &mut Inner| loop {
            let (id, link, _) = g.take().unwrap();
            match link.strip_prefix("p/") {
                Some(code) => g.finish(id, Ok(Some(post(code)))),
                None => return (id, g.begin(id, &link).unwrap().0),
            }
        };
        g.push("nasa".into(), "");
        let (id, past) = next(&mut g);
        assert_eq!(past, Past::New);
        assert!(g.found(id, "nasa", sheet(1, Past::Open, None), true) && g.jobs.len() == 13);
        // 로그인했으니 맨 앞부터 한 쪽씩: 글 12개를 받은 뒤에야 다음 쪽
        let (id, past) = next(&mut g);
        assert_eq!((past, g.posts.len()), (page(""), 12));
        g.found(id, "nasa", sheet(1, page(""), Some(page("둘째"))), true);
        let (id, past) = next(&mut g);
        assert_eq!(past, page("둘째"));
        g.found(id, "nasa", sheet(2, past, Some(Past::All)), true);
        // 글을 받는 사이에 붙여 넣은 것은 먼저 받음
        g.push("p/pasted".into(), "");
        assert_eq!(g.take().unwrap().1, "p/pasted");
        // 여기서 꺼지면 받던 쪽부터 다시
        let again = Inner { follow: serde_json::from_value(json!(g.follow)).unwrap(), session: "로그인 값".into(), ..Default::default() };
        let mut again = Inner { posts: g.posts.clone(), ..again };
        again.resume();
        assert_eq!(next(&mut again).1, page("둘째"));
        // 처음 글까지 받으면 그 사이에 올라온 글을 한 번 보고 끝
        let (id, past) = next(&mut g);
        assert_eq!((past, g.posts.len()), (Past::All, 24));
        g.found(id, "nasa", sheet(1, Past::All, None), true);
        g.finish(id, Ok(None));
        assert!(g.jobs.iter().all(|j| j.link == "p/pasted") && g.follow.subs[0].total == 40);
        g.resume();
        assert!(g.jobs.iter().all(|j| j.link == "p/pasted"));
    }

    #[test]
    fn stays_with_open_posts_when_logged_out() {
        let mut g = Inner::default();
        g.push("nasa".into(), "");
        let (id, link, _) = g.take().unwrap();
        assert_eq!(g.begin(id, &link).unwrap(), (Past::New, false));
        g.found(id, "nasa", sheet(1, Past::Open, None), true);
        g.finish(id, Ok(None));
        assert!(g.follow.subs[0].past == Past::Open && g.jobs.iter().all(|j| j.link != "nasa"));
        g.resume();
        assert_eq!(g.jobs.len(), 12); // 로그인하지 않았으니 그대로
        // 예전 판에서 쓰던 구독 파일도 그대로 읽음
        let old: Follow = serde_json::from_value(json!({"auto": true, "subs": [{"user": "nasa", "checked": 7}]})).unwrap();
        assert!(old.subs[0].past == Past::New && old.subs[0].checked == 7);
    }

    #[tokio::test]
    async fn stops_when_told_or_when_nothing_works() {
        let page = |mark: &str| Past::Page(mark.into());
        let mut g = Inner { session: "로그인 값".into(), ..Default::default() };
        g.follow.subs = vec![Sub { user: "nasa".into(), past: page("a"), ..Default::default() }];
        g.push("nasa".into(), "nasa");
        let (id, ..) = g.take().unwrap();
        g.found(id, "nasa", sheet(1, page("a"), Some(page("b"))), true);
        // 한 쪽이 모두 실패하면 다음 쪽으로 가지 않고 멈춤
        for _ in 0..12 {
            let (id, ..) = g.take().unwrap();
            g.finish(id, Err("디스크가 참".into()));
        }
        let (id, link, _) = g.take().unwrap();
        assert_eq!(g.begin(id, &link).unwrap_err(), STUCK);
        g.finish(id, Err(STUCK.into()));
        assert!(g.take().is_none());
        // 다시 누르면 다음 쪽으로
        assert!(g.push("nasa".into(), ""));
        let (again, link, album) = g.take().unwrap();
        assert_eq!((g.begin(again, &link).unwrap().0, album.as_str()), (page("b"), "nasa"));

        let dir = std::env::temp_dir().join(format!("geonjim-stop-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let app = Arc::new(App { dir: dir.clone(), http: insta::client(), wake: Notify::new(), inner: Mutex::new(g) });
        // 실패 알림을 닫는 것은 그만두는 것이 아님
        app.lock().finish(again, Err("연결 안 됨".into()));
        dismiss(State(app.clone()), UrlPath(again)).await;
        assert_eq!(app.lock().follow.subs[0].past, page("b"));
        // 그만두면 거기까지만 받은 것으로. 받고 있는 글과 실패 알림은 남고, 확인하던 것은 돌아와도 버림
        let id = {
            let mut g = app.lock();
            for link in ["p/now", "p/next"] {
                g.push(link.into(), "");
            }
            g.take();
            g.push("nasa".into(), "nasa");
            g.jobs.last_mut().unwrap().stage = Stage::Work;
            g.last_id
        };
        stop(State(app.clone())).await.unwrap();
        let (kept, mut g): (Follow, _) = (read_json(&dir.join(SUBS)), app.lock());
        assert_eq!(kept.subs[0].past, Past::All);
        assert!(!g.found(id, "nasa", sheet(9, page("b"), Some(Past::All)), true));
        assert_eq!(g.jobs.iter().filter(|j| j.stage != Stage::Fail).map(|j| j.link.as_str()).collect::<Vec<_>>(), ["p/now"]);
        assert_eq!(g.jobs.len(), 13);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn past_posts_do_not_bury_new_ones() {
        let dir = std::env::temp_dir().join(format!("geonjim-order-{}", std::process::id()));
        fs::create_dir_all(dir.join("nasa")).unwrap();
        // (번호, 올라온 때, 받은 때, 구독으로 받았는지)
        let posts = [("fresh", 500, 510, true), ("pasted", 1, 600, false), ("past", 2, 700, true), ("erased", 900, 900, false)].map(|(code, taken, saved, sub)| {
            let file = format!("nasa/{code}.jpg");
            if code != "erased" {
                fs::write(dir.join(&file), "x").unwrap();
            }
            Post { taken, saved, sub, items: serde_json::from_value(json!([{"w": 1, "h": 1, "video": false, "file": file, "poster": ""}])).unwrap(), ..post(code) }
        });
        let app = Arc::new(App { dir: dir.clone(), http: insta::client(), wake: Notify::new(), inner: Mutex::new(Inner { posts: posts.into(), ..Default::default() }) });
        let Json(got) = posts_list(State(app)).await;
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got["posts"].as_array().unwrap().iter().map(|p| p["code"].as_str().unwrap()).collect::<Vec<_>>(), ["pasted", "fresh", "past"]);
    }

    #[test]
    fn waits_when_blocked() {
        let mut g = Inner::default();
        g.push("p/one".into(), "nasa");
        g.push("p/two".into(), "nasa");
        g.jobs[0].stage = Stage::Work;
        g.finish(1, Err(insta::BLOCKED.into()));
        assert!(g.paused >= now() + PAUSE - 1);
        assert!(g.jobs.len() == 2 && g.jobs.iter().all(|j| j.stage == Stage::Wait && j.error.is_empty())); // 줄은 그대로
        g.finish(1, Err("다른 까닭".into()));
        assert!(g.jobs[0].stage == Stage::Fail && g.jobs[0].error == "다른 까닭" && g.jobs[0].album == "nasa");
        g.finish(2, Ok(None));
        assert_eq!(g.jobs.len(), 1);
        g.finish(99, Err("그 사이에 뺀 일".into()));
    }

    #[test]
    fn keeps_a_short_log() {
        let mut g = Inner::default();
        g.push("p/bad".into(), "nasa");
        g.finish(1, Err("까닭".into()));
        for code in ["a", "b", "c"] {
            g.finish(0, Ok(Some(post(code))));
        }
        let see = |g: &Inner| g.logs.iter().map(|l| (l.kind, l.who.clone(), l.link.clone(), l.n)).collect::<Vec<_>>();
        assert_eq!(see(&g), [(Kind::Fail, "nasa".into(), "p/bad".into(), 0), (Kind::Got, "nasa".into(), "p/c".into(), 3)]); // 이어 받은 글은 한 줄
        g.push("p/bad".into(), "");
        g.finish(2, Err("다른 까닭".into()));
        assert_eq!((g.logs.len(), g.logs[1].text.as_str(), g.logs[1].who.as_str()), (2, "다른 까닭", "nasa")); // 또 못 받으면 새 줄만
        for _ in 0..KEEP + 5 {
            g.log(Kind::Check, "nasa", "nasa", "", 0);
        }
        assert!(g.logs.len() == KEEP && g.logs[0].kind == Kind::Fail); // 못 받은 글은 남음
    }

    #[tokio::test]
    async fn removes_only_the_picked_post() {
        let dir = std::env::temp_dir().join(format!("geonjim-remove-{}", std::process::id()));
        fs::create_dir_all(dir.join("nasa")).unwrap();
        for f in ["AAAAAAAAAAA", "BBBBBBBBBBB"].iter().flat_map(|c| [format!("nasa/{c}.mp4"), format!("nasa/.{c}.jpg"), format!("nasa/.{c}.json")]) {
            fs::write(dir.join(f), "x").unwrap();
        }
        let post = |c: &str| serde_json::from_value::<Post>(json!({"code": c, "user": "nasa", "album": "nasa", "text": "", "taken": 1, "saved": 1,
            "items": [{"w": 1, "h": 1, "video": true, "file": format!("nasa/{c}.mp4"), "poster": format!("nasa/.{c}.jpg")}]})).unwrap();
        let mut inner = Inner { posts: vec![post("AAAAAAAAAAA"), post("BBBBBBBBBBB")], ..Default::default() };
        inner.put("둘", &["AAAAAAAAAAA".into(), "BBBBBBBBBBB".into()], true);
        inner.put("하나", &["AAAAAAAAAAA".into()], true);
        let app = Arc::new(App { dir: dir.clone(), http: insta::client(), wake: Notify::new(), inner: Mutex::new(inner) });
        remove(State(app.clone()), Json(vec!["AAAAAAAAAAA".into(), "../../etc".into()])).await.unwrap();
        let there = |f: &str| dir.join("nasa").join(f).exists();
        assert!(!there("AAAAAAAAAAA.mp4") && !there(".AAAAAAAAAAA.jpg") && there(".AAAAAAAAAAA.json"));
        assert!(there("BBBBBBBBBBB.mp4") && there(".BBBBBBBBBBB.jpg") && there(".BBBBBBBBBBB.json"));
        let mut g = app.lock();
        assert_eq!(g.albums.iter().map(|a| (a.name.as_str(), a.codes.len())).collect::<Vec<_>>(), [("둘", 1)]); // 빈 앨범은 없어짐
        g.push_new("nasa", vec!["AAAAAAAAAAA".into()]);
        assert!(g.jobs.is_empty()); // 지운 글을 구독이 다시 받지 않음
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn albums_come_and_go() {
        let post = |c: &str| serde_json::from_value::<Post>(json!({"code": c, "user": "a", "text": "", "taken": 1, "saved": 1, "items": []})).unwrap();
        let mut g = Inner { posts: vec![post("one"), post("two")], ..Default::default() };
        let codes = |g: &Inner| g.albums.iter().map(|a| format!("{}:{}", a.name, a.codes.join("+"))).collect::<Vec<_>>().join(" ");
        g.put("여행", &["two".into(), "모르는 글".into()], true);
        g.put("여행", &["one".into(), "two".into()], true); // 두 번 담아도 하나
        assert_eq!(codes(&g), "여행:one+two");
        g.put("여행", &["one".into()], false);
        assert_eq!(codes(&g), "여행:two");
        g.put("여행", &["two".into()], false);
        g.put("없는 앨범", &["one".into()], false);
        assert_eq!(codes(&g), "");
    }

    #[test]
    fn keeps_a_broken_file_aside() {
        let path = std::env::temp_dir().join(format!("geonjim-broken-{}.json", std::process::id()));
        fs::write(&path, "[\"앨범").unwrap();
        assert!(read_json::<Vec<String>>(&path).is_empty() && !path.exists());
        assert_eq!(fs::read_to_string(path.with_extension("bad")).unwrap(), "[\"앨범");
        fs::remove_file(path.with_extension("bad")).unwrap();
    }

    #[test]
    fn zips_what_is_there() {
        let dir = std::env::temp_dir().join(format!("geonjim-zip-{}", std::process::id()));
        fs::create_dir_all(dir.join("nasa")).unwrap();
        fs::write(dir.join("nasa/1.jpg"), "첫 사진").unwrap();
        fs::write(dir.join("nasa/3.jpg"), "셋째 사진").unwrap();
        let mut out = vec![];
        zip_files(&mut out, &dir, &["nasa/1.jpg".into(), "nasa/2.jpg".into(), "nasa/3.jpg".into()]).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let mut zip = zip::ZipArchive::new(io::Cursor::new(out)).unwrap();
        assert_eq!(zip.file_names().collect::<ZipResult<Vec<_>>>().unwrap(), ["nasa/1.jpg", "nasa/3.jpg"]);
        assert_eq!(io::read_to_string(zip.by_name("nasa/3.jpg").unwrap()).unwrap(), "셋째 사진");
    }

    #[test]
    fn list_follows_the_folder() {
        let dir = std::env::temp_dir().join(format!("insta-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("nasa")).unwrap();
        let info = |code: &str, saved: i64| json!({"code": code, "user": "nasa", "text": "", "taken": 1, "saved": saved, "items": []}).to_string();
        fs::write(dir.join("nasa/.second.json"), info("second", 20)).unwrap();
        fs::write(dir.join("nasa/.first.json"), info("first", 10)).unwrap();
        fs::write(dir.join("nasa/.broken.json"), "{").unwrap(); // 깨진 것은 건너뜀
        for f in ["photo.jpg", "남의 것.part", ".geonjim-2026-12-01_first_01.0.mp4"] {
            fs::write(dir.join("nasa").join(f), "x").unwrap();
        }
        let got: Vec<String> = load(&dir).into_iter().map(|p| p.code).collect();
        let left = |f: &str| dir.join("nasa").join(f).exists();
        assert!(left("photo.jpg") && left("남의 것.part") && !left(".geonjim-2026-12-01_first_01.0.mp4")); // 받다 만 조각만 치움
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got, ["first", "second"]);
    }
}
