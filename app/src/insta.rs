//! 인스타 공개 글 읽기: 글 페이지(HTML) 안에 박혀 있는 JSON 에서 계정 · 글 · 원본 사진과 영상 주소를 꺼냄.
//! 글은 로그인하지 않은 브라우저로 엶. 로그인은 계정의 지난 글 목록을 넘겨 볼 때와, 설정에서 켰으면 로그인해야 보이는 글을 열 때만 씀.
use reqwest::{Client, StatusCode, Url, header, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
const NOT_FOUND: &str = "글을 찾을 수 없어요. 주소가 틀렸거나 비공개 계정이에요.";
const NO_ACCOUNT: &str = "계정을 찾을 수 없어요. 이름을 확인해 주세요.";
const NO_POSTS: &str = "아직 글이 없는 계정이에요.";
const PRIVATE: &str = "비공개 계정이에요. 공개 계정의 글만 받을 수 있어요.";
const CUT: &str = "읽다가 연결이 끊겼어요. 다시 해 보세요.";
/// 로그인하지 않고 열면 내용이 비어 오는 글 (나이 제한 · 민감한 내용 같은 것)
pub const LOGIN: &str = "Instagram이 로그인한 사람에게만 보여 주는 글이에요. 설정에서 받도록 켤 수 있어요.";
/// 로그인하지 않고 볼 수 있는 쪽 수 (한 쪽에 12개). 그다음부터는 로그인 창이 막음
pub const OPEN_PAGES: usize = 3;
// 글 목록을 다음 쪽으로 넘기는 요청의 번호. 앞은 로그인 안 한 화면, 뒤는 로그인한 화면이 쓰는 것
// shortcut: Instagram 이 웹을 고치면 번호가 바뀜, 구독할 때 '페이지 구조가 바뀌어'가 나오면 새 번호로 고치기
const GUEST: &str = "28904005159232689";
const MEMBER: &str = "29104886249145907";
const LOGGED_OUT: &str = "Instagram 로그인이 풀렸어요. 설정에서 다시 로그인해 주세요.";
const REFUSED: &str = "Instagram이 이 계정의 요청을 거절해서, 계정을 지키려고 로그인을 풀었어요. 앱에서 계정에 문제가 없는지 보고 며칠 뒤에 다시 로그인해 주세요.";
const CHANGED: &str = "Instagram 페이지 구조가 바뀌어 읽지 못했어요. 프로그램을 고쳐야 해요.";
/// 이 오류가 나오면 돌아서 가지 않고 모두 멈춰 기다림
pub const BLOCKED: &str = "Instagram이 잠깐 막았어요.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Post {
    pub code: String,
    pub user: String,
    #[serde(default)]
    pub album: String, // 저장한 폴더. 보통 user 와 같고, 구독으로 받은 글은 구독한 계정 (남과 같이 올린 글도 한곳에 모이게)
    pub text: String,
    pub taken: i64, // 인스타에 올라온 때 (유닉스 초)
    pub saved: i64, // 받은 때
    #[serde(default)]
    pub sub: bool, // 구독으로 받은 글. 지난 글을 한꺼번에 받아도 새 글을 밀어내지 않게, 화면에서 받은 때가 아니라 올라온 때 자리에 놓임
    pub items: Vec<Item>,
    #[serde(skip)]
    pub face_src: String, // 올린 계정의 동그란 사진
}

/// 글 목록 한 쪽
#[derive(Debug)]
pub struct Page {
    pub codes: Vec<String>, // 글 번호 12개쯤. 새것부터이고, 첫 쪽에는 고정한 옛 글이 맨 앞에 섞여 있을 수 있음
    pub next: Option<String>, // 다음 쪽의 표시. 없으면 처음 글까지 다 본 것
}

/// 목록을 넘길 때 같이 보내는 값. 페이지를 열면 그 안에 들어 있음
#[derive(Clone, Debug)]
pub struct Key {
    cookie: String, // 로그인하지 않았으면 빔
    csrf: String,
    form: Vec<(&'static str, String)>,
}

/// 계정 페이지에서 읽은 것
#[derive(Debug)]
pub struct Recent {
    pub page: Page,
    pub total: u64, // 계정에 있는 글 수. 모르면 0
    pub face_src: String,
    pub id: String,
    pub key: Key,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub w: u64,
    pub h: u64,
    pub video: bool,
    pub file: String,   // 받은 뒤 채움: 계정/파일이름 (비어 있으면 아직 안 받음)
    pub poster: String, // 영상의 첫 그림
    #[serde(skip)]
    pub src: String,
    #[serde(skip)]
    pub poster_src: String,
    #[serde(skip)]
    pub hd: Option<[String; 2]>, // 1080p 의 영상과 소리 주소 (따로 내려와서 합쳐야 함)
}

pub fn client() -> Client {
    Client::builder()
        .user_agent(UA)
        .https_only(true)
        .redirect(Policy::custom(|a| if allowed(a.url()) && a.previous().len() < 5 { a.follow() } else { a.stop() }))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .expect("HTTP 준비 실패")
}

/// 인스타와 그 사진 서버만. 읽은 데이터에 엉뚱한 주소가 섞여 와도 집 안 다른 기기로 요청이 나가지 않게
pub fn allowed(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    ["instagram.com", "cdninstagram.com", "fbcdn.net"].iter().any(|d| host.strip_suffix(d).is_some_and(|p| p.is_empty() || p.ends_with('.')))
}

/// 폴더 이름으로도 쓰므로 글자를 꼭 확인 (../ 같은 것이 들어오지 못하게)
fn is_user(s: &str) -> bool {
    (1..=30).contains(&s.len()) && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

fn is_code(s: &str) -> bool {
    (9..=60).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// 붙여 넣은 글에서 인스타 글 · 릴스 주소를 모두 찾아 "p/글번호" 꼴로 돌려줌 (없으면 빈 목록)
pub fn links(text: &str) -> Vec<String> {
    let mut out = vec![];
    for rest in text.split("instagram.com/").skip(1) {
        let path = rest.split(|c: char| !c.is_ascii_alphanumeric() && !"_-./".contains(c)).next().unwrap_or("");
        let seg: Vec<&str> = path.split('/').collect();
        let Some(i) = seg.iter().take(2).position(|s| matches!(*s, "p" | "reel" | "reels" | "tv")) else { continue };
        let Some(code) = seg.get(i + 1).filter(|c| is_code(c)) else { continue };
        // 공유 링크(share/p/…)의 번호는 글 번호가 아니라서, 그대로 열어 진짜 글로 넘어가게 함
        let link = if seg[0] == "share" { format!("share/{}/{code}", seg[1]) } else { format!("p/{code}") };
        if !out.contains(&link) {
            out.push(link);
        }
    }
    out
}

/// 계정 주소(instagram.com/이름)나 @이름 · 이름 에서 이름만
pub fn account(text: &str) -> Option<String> {
    let name = match text.split_once("instagram.com/") {
        Some((_, rest)) => rest.split(|c: char| "/?#".contains(c) || c.is_whitespace()).next()?,
        None => text.trim().trim_start_matches('@'),
    };
    let pages = ["p", "reel", "reels", "tv", "stories", "share", "explore", "accounts", "direct", "about", "legal"];
    (is_user(name) && !pages.contains(&name)).then(|| name.to_ascii_lowercase())
}

/// 붙여 넣은 글에서 sessionid 값만. 쿠키 한 줄을 통째로 넣어도 찾음
pub fn session(text: &str) -> Option<String> {
    let rest = text.split_once("sessionid=").map_or(text.trim(), |t| t.1);
    let value = rest.split([';', '"', '\'']).next()?.trim();
    ((20..=300).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"%:_-.".contains(&b))).then(|| value.into())
}

/// 이 오류가 나오면 로그인을 지움. 거절당한 계정으로 계속 두드리지 않게
pub fn lost(e: &str) -> bool {
    e == LOGGED_OUT || e == REFUSED
}

/// 글 하나 읽기. link 는 links() 가 준 것
pub async fn read(http: &Client, link: &str) -> Result<Post, String> {
    parse(&open(http, &format!("{link}/"), NOT_FOUND, "").await?)
}

/// 로그인해야 보이는 글을 로그인해서 읽기
pub async fn read_in(http: &Client, link: &str, key: &Key) -> Result<Post, String> {
    parse_in(&open(http, &format!("{link}/"), NOT_FOUND, &key.cookie).await?)
}

pub async fn recent(http: &Client, user: &str) -> Result<Recent, String> {
    profile(&open(http, &format!("{user}/"), NO_ACCOUNT, "").await?)
}

/// 내 브라우저의 sessionid 로 첫 화면을 열어, 목록을 넘길 때 쓸 값을 받음
pub async fn enter(http: &Client, session: &str) -> Result<Key, String> {
    member(&open(http, "", CHANGED, &format!("sessionid={session}")).await?, session)
}

/// 목록의 다음 쪽. after 가 비었으면 첫 쪽부터. who 는 로그인했으면 계정 이름, 아니면 계정 페이지에 있던 id
pub async fn turn(http: &Client, key: &Key, who: &str, after: &str) -> Result<Page, String> {
    let logged_in = !key.cookie.is_empty();
    let mut ask = if logged_in {
        json!({"username": who, "first": 12, "include_multi_captions": true,
            "data": {"count": 12, "include_reel_media_seen_timestamp": true, "include_relationship_info": true, "latest_besties_reel_media": true, "latest_reel_media": true},
            "__relay_internal__pv__PolarisMultiCaptionCarouselEnabledrelayprovider": true, "__relay_internal__pv__PolarisShortDramaEnabledrelayprovider": true,
            "__relay_internal__pv__PolarisSEOIsCrawlerrelayprovider": false, "__relay_internal__pv__PolarisThreadsStyleCommentsEnabledrelayprovider": false,
            "__relay_internal__pv__PolarisReelsRecoDebugOverlayEnabledrelayprovider": false})
    } else {
        json!({"id": who, "first": 12, "__relay_internal__pv__PolarisSEOIsCrawlerrelayprovider": false})
    };
    if !after.is_empty() {
        ask["after"] = after.into();
    }
    let mut form = key.form.clone();
    form.extend([("doc_id", if logged_in { MEMBER } else { GUEST }.into()), ("variables", ask.to_string())]);
    let mut req = http.post("https://www.instagram.com/api/graphql").form(&form).header("x-fb-lsd", &key.form[0].1).header("x-ig-app-id", "936619743392459");
    for (name, value) in [("sec-fetch-dest", "empty"), ("sec-fetch-mode", "cors"), ("sec-fetch-site", "same-origin")] {
        req = req.header(name, value);
    }
    if logged_in {
        req = req.header(header::COOKIE, &key.cookie).header("x-csrftoken", &key.csrf);
    }
    let res = req.send().await.map_err(offline)?;
    let status = res.status();
    let text = res.text().await.map_err(|_| CUT)?;
    turned(status, &text, logged_in)
}

fn turned(status: StatusCode, text: &str, logged_in: bool) -> Result<Page, String> {
    let answer: Value = serde_json::from_str(text).unwrap_or_default(); // 거절할 때는 JSON 이 아닐 수도 있음
    let code = answer["errors"][0]["code"].as_u64().unwrap_or(0);
    if let Some(list) = take(answer, if logged_in { "xdt_api__v1__feed__user_timeline_graphql_connection" } else { "polaris_ordered_timeline_connection" }) {
        return Ok(page(&list));
    }
    Err(match code {
        1675002 if logged_in => LOGGED_OUT.into(), // 로그인하지 않은 요청이라는 답
        _ if status.is_server_error() => format!("Instagram이 목록을 내주지 않았어요. ({status})"),
        _ if status.is_client_error() || code == 1675004 => if logged_in { REFUSED } else { BLOCKED }.into(), // 1675004 는 너무 많이 물었다는 답
        _ => CHANGED.into(),
    })
}

fn page(list: &Value) -> Page {
    let codes = list["edges"].as_array().into_iter().flatten().filter_map(|e| e["node"]["code"].as_str().filter(|c| is_code(c)).map(String::from)).collect();
    let info = &list["page_info"];
    Page { codes, next: info["end_cursor"].as_str().filter(|c| !c.is_empty() && info["has_next_page"] == true).map(String::from) }
}

/// 페이지에 "이름",[],{"token":"값"} 꼴로 박힌 값
fn token(html: &str, name: &str) -> Option<String> {
    let inside = html.split_once(&format!("\"{name}\",[],{{"))?.1.split('}').next()?;
    inside.split_once("\"token\":\"")?.1.split('"').next().map(String::from)
}

/// 로그인한 첫 화면에서 값 꺼내기. 로그인되지 않은 화면이면 fb_dtsg 가 비어 있음
fn member(html: &str, session: &str) -> Result<Key, String> {
    let after = |mark: &str| html.split_once(mark).map(|t| t.1.trim_start_matches('"'));
    let me = after("\"IG_USER_EIMU\":").map(|t| t.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("")).unwrap_or("");
    let dtsg = token(html, "DTSGInitialData").ok_or(LOGGED_OUT)?;
    let lsd = token(html, "LSD").ok_or(CHANGED)?;
    let csrf = after("\"csrf_token\":").and_then(|t| t.split('"').next()).ok_or(CHANGED)?.to_string();
    if matches!(me, "" | "0") {
        return Err(LOGGED_OUT.into());
    }
    Ok(Key { cookie: format!("sessionid={session}; csrftoken={csrf}"), csrf, form: vec![("lsd", lsd), ("fb_dtsg", dtsg), ("av", me.into())] })
}

fn offline(e: reqwest::Error) -> String {
    format!("Instagram에 연결하지 못했어요. 인터넷 연결을 확인해 주세요. ({})", e.without_url())
}

/// cookie 는 로그인해서 열 때만
async fn open(http: &Client, path: &str, missing: &str, cookie: &str) -> Result<String, String> {
    let mut req = http.get(format!("https://www.instagram.com/{path}"));
    if !cookie.is_empty() {
        req = req.header(header::COOKIE, cookie);
    }
    let res = req
        // 브라우저가 페이지를 여는 요청처럼 이 네 가지가 맞아야 글 데이터를 넣어 줌 (하나라도 빠지면 빈 껍데기가 옴)
        .header(header::ACCEPT, "text/html")
        .header("sec-fetch-dest", "document")
        .header("sec-fetch-mode", "navigate")
        .header("sec-fetch-site", "none")
        .header(header::ACCEPT_LANGUAGE, "ko,en;q=0.8")
        .send()
        .await
        .map_err(offline)?;
    let at = res.url().path();
    match res.status() {
        // 통하지 않는 로그인 값이면 로그인 화면으로 보내거나 제자리에서 맴돎
        s if !cookie.is_empty() && (at.starts_with("/accounts/login") || s.is_redirection()) => return Err(LOGGED_OUT.into()),
        s if !cookie.is_empty() && (at.starts_with("/accounts/") || at.starts_with("/challenge/") || s.is_client_error() && s != StatusCode::NOT_FOUND) => return Err(REFUSED.into()),
        StatusCode::NOT_FOUND => return Err(missing.into()),
        StatusCode::TOO_MANY_REQUESTS => return Err(BLOCKED.into()),
        s if !s.is_success() => return Err(format!("Instagram이 페이지를 내주지 않았어요. ({s})")),
        _ if at.starts_with("/accounts/") => return Err(BLOCKED.into()),
        _ => {}
    }
    res.text().await.map_err(|_| CUT.into())
}

/// 페이지에 박힌 JSON 들에서 이름이 key 인 값
fn embedded(html: &str, key: &str) -> Option<Value> {
    html.split("<script type=\"application/json\"")
        .skip(1)
        .filter_map(|s| s.split_once('>')?.1.split_once("</script>"))
        .filter(|(json, _)| json.contains(key))
        .find_map(|(json, _)| take(serde_json::from_str(json).ok()?, key))
}

fn profile(html: &str) -> Result<Recent, String> {
    let user = embedded(html, "xig_user_by_username").ok_or(NO_ACCOUNT)?;
    if user["is_private"] == true {
        return Err(PRIVATE.into());
    }
    // 글 목록은 계정 정보와 다른 칸에 따로 들어 있음
    let page = page(&embedded(html, "polaris_ordered_timeline_connection").unwrap_or_default());
    if page.codes.is_empty() {
        return Err(NO_POSTS.into());
    }
    let text = |k: &str| user[k].as_str().unwrap_or("").to_string();
    let key = Key { cookie: String::new(), csrf: String::new(), form: vec![("lsd", token(html, "LSD").unwrap_or_default())] };
    // 페이지 소개에 "… 게시물 5,066개 …" 로 적혀 있고, 한글은 &#x…; 꼴임. 만 개가 넘어 12K 처럼 줄여 적히면 모르는 것으로 봄
    let total = html.split_once("&#xac8c;&#xc2dc;&#xbb3c; ").and_then(|t| t.1.split('&').next()?.replace(',', "").parse().ok()).unwrap_or(0);
    Ok(Recent { page, total, face_src: text("profile_pic_url"), id: text("id"), key })
}

fn parse(html: &str) -> Result<Post, String> {
    let media = embedded(html, "xig_polaris_media").ok_or(NOT_FOUND)?;
    let m = &media["if_not_gated_logged_out"];
    if m.is_null() {
        return Err(LOGIN.into());
    }
    build(m)
}

/// 로그인한 화면은 글이 다른 이름의 칸에 들어 있음. 내가 팔로우하는 비공개 계정의 글도 보이지만 받지 않음
fn parse_in(html: &str) -> Result<Post, String> {
    let found = embedded(html, "xdt_api__v1__media__shortcode__web_info").ok_or(CHANGED)?;
    let m = &found["items"][0];
    match &m["user"]["is_private"] {
        Value::Bool(true) => Err(PRIVATE.into()),
        _ if m.is_null() => Err(NOT_FOUND.into()),
        _ => build(m),
    }
}

fn build(m: &Value) -> Result<Post, String> {
    let items = match m["carousel_media"].as_array().filter(|a| !a.is_empty()) {
        Some(all) => all.iter().map(item).collect::<Option<Vec<_>>>(),
        None => item(m).map(|i| vec![i]),
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let (code, user) = (text(&m["code"]), text(&m["user"]["username"]));
    match (items, m["taken_at"].as_i64()) {
        (Some(items), Some(taken)) if is_code(&code) && is_user(&user) => Ok(Post { code, album: user.clone(), user, text: text(&m["caption"]["text"]), taken, saved: 0, sub: false, items, face_src: text(&m["user"]["profile_pic_url"]) }),
        _ => Err(CHANGED.into()),
    }
}

fn item(m: &Value) -> Option<Item> {
    // 사진은 후보의 첫 번째가 크기를 줄이지 않은 원본. 영상은 바로 주는 mp4 가 720p 까지라 1080p 가 있으면 hd 에 따로 적어 둠
    let image = m["image_versions2"]["candidates"][0]["url"].as_str();
    let video = m["video_versions"][0]["url"].as_str();
    let (src, poster_src) = match video {
        Some(v) => (v, image.unwrap_or("")),
        None => (image?, ""),
    };
    let size = |k: &str, or: u64| m[k].as_u64().filter(|n| *n > 0).unwrap_or(or);
    Some(Item {
        w: size("original_width", 4),
        h: size("original_height", 5),
        video: video.is_some(),
        file: String::new(),
        poster: String::new(),
        src: src.into(),
        poster_src: poster_src.into(),
        hd: m["video_dash_manifest"].as_str().and_then(full_hd),
    })
}

/// 화질 목록(DASH)에서 1080p 영상과 소리의 주소. 소리가 없는 영상이면 둘째 칸이 빔
fn full_hd(list: &str) -> Option<[String; 2]> {
    // 하나가 <Representation codecs="…" width="…" …><BaseURL>주소</BaseURL> 꼴
    let best = |codec: &str| {
        let each = list.split("<Representation").skip(1).filter_map(|r| {
            let (tag, rest) = r.split_once('>')?;
            let get = |key: &str| tag.split_once(&format!(" {key}=\"")).and_then(|t| t.1.split_once('"')).map_or("", |t| t.0);
            let num = |key: &str| get(key).parse::<u64>().unwrap_or(0);
            let url = rest.split_once("<BaseURL>")?.1.split_once("</BaseURL>")?.0.replace("&amp;", "&");
            get("codecs").starts_with(codec).then(|| (num("width").min(num("height")), num("bandwidth"), url))
        });
        each.max()
    };
    let (short, _, video) = best("vp09.00")?; // 00 은 보통 영상. HDR(02)은 그냥 바꾸면 색이 바래서 뺌
    (short > 720).then(|| [video, best("mp4a").map_or(String::new(), |a| a.2)])
}

/// 깊이 묻힌 JSON 에서 이름이 key 인 첫 값을 꺼냄
fn take(v: Value, key: &str) -> Option<Value> {
    match v {
        Value::Object(mut m) => match m.remove(key) {
            Some(found) if !found.is_null() => Some(found),
            _ => m.into_iter().find_map(|(_, v)| take(v, key)),
        },
        Value::Array(a) => a.into_iter().find_map(|v| take(v, key)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(media: Value) -> String {
        let deep = json!({"require": [["x", null, [{"__bbox": {"result": {"data": {"xig_polaris_media": media}}}}]]]});
        format!("<html><script type=\"application/json\" data-sjs>{{\"a\":1}}</script><script type=\"application/json\" data-sjs>{deep}</script></html>")
    }
    fn photo(n: u32) -> Value {
        json!({"media_type": 1, "original_width": 1080, "original_height": 1350,
               "image_versions2": {"candidates": [{"url": format!("https://a.cdninstagram.com/{n}.jpg")}, {"url": "https://a.cdninstagram.com/small.jpg"}]}})
    }
    fn post(mut extra: Value) -> Value {
        let base = json!({"code": "AbCdEfGhIjK", "taken_at": 1_766_400_000, "user": {"username": "some.one_1"}, "caption": {"text": "첫 줄\n둘째 줄"}});
        extra.as_object_mut().unwrap().extend(base.as_object().unwrap().clone());
        json!({"if_not_gated_logged_out": extra})
    }

    #[test]
    fn finds_links() {
        let one = |t: &str| links(t).join(" ");
        assert_eq!(one("https://www.instagram.com/p/AbCdEfGhIjK/?igsh=abc=="), "p/AbCdEfGhIjK");
        assert_eq!(one("https://instagram.com/reel/AbCdEfGhIjK"), "p/AbCdEfGhIjK");
        assert_eq!(one("https://www.instagram.com/nasa/reel/AbCdEfGhIjK/"), "p/AbCdEfGhIjK");
        assert_eq!(one("https://www.instagram.com/share/reel/BAbCdEfGhI"), "share/reel/BAbCdEfGhI");
        // 여러 개를 한꺼번에, 붙어 있어도, 같은 것은 한 번만
        assert_eq!(one("이거 https://www.instagram.com/p/AAAAAAAAAAA/ 랑\nhttps://www.instagram.com/p/BBBBBBBBBBB/https://www.instagram.com/p/AAAAAAAAAAA/"), "p/AAAAAAAAAAA p/BBBBBBBBBBB");
        // 아직 못 받는 것(스토리 · 계정)과 엉뚱한 것
        for t in ["", "https://www.instagram.com/nasa/", "https://www.instagram.com/stories/nasa/3141592653589793/", "https://www.instagram.com/reels/audio/123456789012/",
                  "https://youtube.com/p/AbCdEfGhIjK", "https://www.instagram.com/p/../../etc/passwd"] {
            assert_eq!(one(t), "", "{t}");
        }
    }

    #[test]
    fn finds_accounts() {
        let one = |t: &str| account(t).unwrap_or_default();
        for t in ["https://www.instagram.com/nasa/", "https://www.instagram.com/nasa?igsh=abc==", "instagram.com/NASA", "@nasa", " @nasa ", "nasa"] {
            assert_eq!(one(t), "nasa", "{t}");
        }
        assert_eq!(one("https://www.instagram.com/some.one_1/reels/"), "some.one_1");
        for t in ["", "@", "@../etc", "nasa google", "https://youtube.com/nasa", "https://www.instagram.com/stories/nasa/3141592653589793/", "https://www.instagram.com/explore/", "https://www.instagram.com/"] {
            assert_eq!(one(t), "", "{t}");
        }
    }

    #[test]
    fn reads_recent_posts() {
        // 진짜 페이지처럼 계정 정보와 글 목록이 서로 다른 칸에 있음
        let page = |user: Value, list: Value| {
            [user, json!({"id": "1", "polaris_ordered_timeline_connection": list})].map(|u| format!("<script type=\"application/json\" data-sjs>{}</script>", json!({"data": {"xig_user_by_username": u}}))).concat()
        };
        let node = |code: &str| json!({"node": {"code": code}});
        let nasa = json!({"username": "nasa", "id": "17", "is_private": false, "profile_pic_url": "https://a.cdninstagram.com/face.jpg"});
        let list = json!({"edges": [node("OLD_PINNED_"), node("NEWEST_POST"), node("MIDDLE_POST"), node("../x")], "page_info": {"end_cursor": "AQH_next", "has_next_page": true}});
        let html = r#"<meta property="og:description" content="&#xd314;&#xb85c;&#xc6cc; 104M&#xba85;, &#xac8c;&#xc2dc;&#xbb3c; 5,066&#xac1c; - " />"#.to_string() + &page(nasa.clone(), list) + r#"["LSD",[],{"token":"lsd-1"},323]"#;
        let got = profile(&html).unwrap();
        assert_eq!(got.page.codes, ["OLD_PINNED_", "NEWEST_POST", "MIDDLE_POST"]);
        assert_eq!((got.page.next.as_deref(), got.id.as_str(), got.face_src.as_str(), got.key.form[0].1.as_str(), got.total), (Some("AQH_next"), "17", "https://a.cdninstagram.com/face.jpg", "lsd-1", 5066));
        assert_eq!(profile(&html.replace("5,066", "12K")).unwrap().total, 0);
        assert_eq!(profile(&page(nasa, json!(null))).unwrap_err(), NO_POSTS);
        assert_eq!(profile(&page(json!({"username": "x", "is_private": true}), json!(null))).unwrap_err(), PRIVATE);
        assert_eq!(profile("<html></html>").unwrap_err(), NO_ACCOUNT);
    }

    #[test]
    fn turns_pages() {
        let answer = |key: &str, more: bool| json!({"data": {"node": {key: {"edges": [{"node": {"code": "AAAAAAAAAAA"}}], "page_info": {"end_cursor": "c", "has_next_page": more}}}}}).to_string();
        let (guest, member) = ("polaris_ordered_timeline_connection", "xdt_api__v1__feed__user_timeline_graphql_connection");
        for (key, logged_in) in [(guest, false), (member, true)] {
            let got = turned(StatusCode::OK, &answer(key, true), logged_in).unwrap();
            assert!(got.codes == ["AAAAAAAAAAA"] && got.next.as_deref() == Some("c"));
            assert_eq!(turned(StatusCode::OK, &answer(key, false), logged_in).unwrap().next, None); // 처음 글까지 다 봄
        }
        let error = |code: u32| json!({"errors": [{"message": "x", "code": code}]}).to_string();
        let why = |status: u16, text: &str, logged_in: bool| turned(StatusCode::from_u16(status).unwrap(), text, logged_in).unwrap_err();
        assert_eq!(why(200, &error(1675004), false), BLOCKED);
        assert_eq!(why(200, &error(1), false), CHANGED);
        assert_eq!(why(200, "<html>", false), CHANGED);
        // 계정이 걸린 일이면 바로 로그인을 지우지만, 인스타 서버가 잠깐 아픈 것으로는 지우지 않음
        for e in [why(400, r#"{"message":"feedback_required"}"#, true), why(401, "", true), why(200, &error(1675004), true), why(200, &error(1675002), true)] {
            assert!(lost(&e), "{e}");
        }
        assert!(!lost(&why(503, "", true)) && !lost(&why(200, &error(1), true)));
    }

    #[test]
    fn borrows_the_browser_login() {
        let value = "1234567890%3AabcDEF123%3A7%3AAYf_x-9";
        for t in [value.to_string(), format!("  {value}\n"), format!("sessionid={value}"), format!("ig_did=A1; sessionid={value}; csrftoken=zz"), format!("Cookie: sessionid=\"{value}\"").replace("=\"", "=")] {
            assert_eq!(session(&t).as_deref(), Some(value), "{t}");
        }
        for t in ["", "내 비밀번호 1234 입니다 그렇습니다", "short", "sessionid=", "1234567890%3Aabc\r\nHost: evil.com"] {
            assert_eq!(session(t), None, "{t}");
        }
        let html = |dtsg: &str, me: &str| format!(r#"["DTSGInitialData",[],{{{dtsg}}},258],["LSD",[],{{"token":"lsd-1"}},323],["X",[],{{"IG_USER_EIMU":{me},"csrf_token":"csrf-1"}}]"#);
        let key = member(&html(r#""token":"dtsg:1""#, r#""178414""#), value).unwrap();
        assert_eq!((key.cookie, key.csrf.as_str()), (format!("sessionid={value}; csrftoken=csrf-1"), "csrf-1"));
        assert_eq!(key.form, [("lsd", "lsd-1".to_string()), ("fb_dtsg", "dtsg:1".into()), ("av", "178414".into())]);
        assert_eq!(member(&html("", r#""0""#), value).unwrap_err(), LOGGED_OUT); // 로그인하지 않은 첫 화면
        assert_eq!(member("<html></html>", value).unwrap_err(), LOGGED_OUT);
    }

    #[test]
    fn reads_photo_carousel_video() {
        let p = parse(&page(post(photo(1)))).unwrap();
        assert_eq!((p.code.as_str(), p.user.as_str(), p.text.as_str(), p.items.len()), ("AbCdEfGhIjK", "some.one_1", "첫 줄\n둘째 줄", 1));
        assert_eq!((p.items[0].src.as_str(), p.items[0].w, p.items[0].h), ("https://a.cdninstagram.com/1.jpg", 1080, 1350));

        let p = parse(&page(post(json!({"carousel_media": [photo(1), photo(2), photo(3)]})))).unwrap();
        assert_eq!(p.items.iter().map(|i| i.src.as_str()).collect::<Vec<_>>(), ["https://a.cdninstagram.com/1.jpg", "https://a.cdninstagram.com/2.jpg", "https://a.cdninstagram.com/3.jpg"]);

        let mut v = photo(9);
        v["video_versions"] = json!([{"url": "https://a.cdninstagram.com/v.mp4"}]);
        let p = parse(&page(post(v))).unwrap();
        assert!(p.items[0].video && p.items[0].src.ends_with("v.mp4") && p.items[0].poster_src.ends_with("9.jpg"));
        assert_eq!(p.items[0].hd, None);
    }

    #[test]
    fn picks_1080p_with_sound() {
        let rep = |codec: &str, w: u32, h: u32, rate: u32, url: &str| format!(r#"<Representation id="1" bandwidth="{rate}" codecs="{codec}" width="{w}" height="{h}" x="a"><BaseURL>{url}?a=1&amp;b=2</BaseURL><SegmentBase/></Representation>"#);
        let (small, sound) = (rep("vp09.00.31.08", 720, 1280, 900, "s"), rep("mp4a.40.5", 0, 0, 70, "sound"));
        let big = rep("vp09.00.40.08", 1080, 1920, 1200, "low") + &rep("vp09.00.40.08", 1080, 1920, 2500, "high") + &rep("vp09.02.40.10", 1080, 1920, 9000, "hdr");
        let hd = |s: &str| full_hd(&format!("<MPD><AdaptationSet>{s}</AdaptationSet></MPD>"));
        assert_eq!(hd(&format!("{small}{big}{sound}")).unwrap(), ["high?a=1&b=2", "sound?a=1&b=2"]);
        assert_eq!(hd(&big).unwrap()[1], ""); // 소리 없는 영상
        assert_eq!(hd(&format!("{small}{sound}")), None); // 720p 까지면 바로 주는 mp4 로 충분
        assert_eq!(hd("엉뚱한 글"), None);
    }

    #[test]
    fn explains_failures() {
        assert_eq!(parse("<html></html>").unwrap_err(), NOT_FOUND);
        assert_eq!(parse(&page(json!({"if_not_gated_logged_out": null, "gating_ruling": {}}))).unwrap_err(), LOGIN);
        assert_eq!(parse(&page(post(json!({"media_type": 1})))).unwrap_err(), CHANGED); // 사진 주소가 없음
        let mut bad = post(photo(1));
        bad["if_not_gated_logged_out"]["user"]["username"] = json!("../../etc");
        assert_eq!(parse(&page(bad)).unwrap_err(), CHANGED);
    }

    #[test]
    fn reads_what_only_members_see() {
        let page = |private: bool| {
            let mut m = post(photo(1))["if_not_gated_logged_out"].take();
            m["user"]["is_private"] = private.into();
            format!("<script type=\"application/json\" data-sjs>{}</script>", json!({"data": {"xdt_api__v1__media__shortcode__web_info": {"items": [m]}}}))
        };
        let p = parse_in(&page(false)).unwrap();
        assert_eq!((p.code.as_str(), p.items[0].src.as_str()), ("AbCdEfGhIjK", "https://a.cdninstagram.com/1.jpg"));
        assert_eq!(parse_in(&page(true)).unwrap_err(), PRIVATE);
        assert_eq!(parse_in("<html></html>").unwrap_err(), CHANGED);
    }

    #[test]
    fn only_instagram_servers() {
        let ok = |u: &str| allowed(&Url::parse(u).unwrap());
        assert!(ok("https://www.instagram.com/p/x/") && ok("https://scontent-icn2-1.cdninstagram.com/a.jpg") && ok("https://video.xx.fbcdn.net/a.mp4"));
        assert!(!ok("https://192.168.0.1/") && !ok("https://evilinstagram.com/") && !ok("https://instagram.com.evil.kr/"));
    }
}
