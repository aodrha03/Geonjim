// 화면: 서버에 상태를 물어보고, 주소(#/ · #/all · #/albums · #/album/이름 · #/subs · #/log · #/settings · #/@계정 · #/about)에 맞는 화면을 그림
import { $, el, icon } from './dom.js'
import { sky, rise, odd, sink } from './sea.js'

const main = document.querySelector('main'), view = $('view'), box = $('box'), tray = $('tray'), url = $('url')
const wide = matchMedia('(min-width: 1200px)')
let posts = [], albums = [], faces = new Set(), jobs = [], subs = [], auto = false, login = false, gated = false, paused = 0, logs = [], logged = -1, version = '', rev = -1, seen = '', turn = 0, timer, fetched = 0

async function poll() {
  clearTimeout(timer)
  const me = ++turn
  try {
    const s = await (await fetch('/api/state')).json()
    // 글이 많을수록 목록을 띄엄띄엄 다시 받음 (5,000개면 50초에 한 번). 화면에서 무언가 바꾼 뒤에는 바로 (send)
    const got = s.rev !== rev && Date.now() - fetched > posts.length * 10 && await (await fetch('/api/posts')).json()
    if (me !== turn) return
    if (got) { landed(got.posts); posts = got.posts; albums = got.albums; faces = new Set(got.faces); rev = s.rev; fetched = Date.now() }
    ;({ jobs, subs, auto, login, gated, paused, version } = s)
    if (location.hash === '#/log' && s.logged !== logged) {
      const list = await (await fetch('/api/log')).json()
      if (me !== turn) return
      ;[logs, logged] = [list, s.logged]
    }
    if ($('say').dataset.off) say('')
    const now = JSON.stringify([rev, jobs, subs, auto, login, gated, paused, logged, Math.floor(Date.now() / 60000)]) // 'n분 전'이 맞게 1분마다도 다시 그림
    if (now !== seen) { seen = now; draw() }
  } catch {
    if (me !== turn) return
    say('서버에 연결되지 않아요. 도커가 켜져 있는지 확인해 주세요.')
    $('say').dataset.off = 1
  }
  timer = setTimeout(poll, jobs.some(j => j.stage !== 'fail') && paused * 1000 < Date.now() ? 600 : 4000)
}

const pieces = list => list.reduce((n, p) => n + p.items.length, 0)
function landed(list) { // 화면을 켜 둔 동안 새로 받은 글
  const had = new Set(posts.map(p => p.code)), fresh = rev >= 0 && list.find(p => !had.has(p.code))
  if (!fresh) return
  rise(picture(fresh.items[0]), `${fresh.user} 글 크게 보기`, () => open(fresh, 0, posts))
  const before = Math.floor(pieces(posts) / 100), after = Math.floor(pieces(list) / 100)
  if (after > before) say(`${after * 100}장째 건졌어요!`)
}

// ── 그리는 도구 ───────────────────────────────────────────
const made = new Map() // 한 번 만든 것은 내용이 같으면 다시 씀 (새로 그릴 때 깜박이거나 넘겨 보던 자리를 잃지 않게)
function keep(id, key, make) {
  let m = made.get(id)
  if (m?.key !== key) made.set(id, m = { key, node: make() })
  return m.node
}
function sync(parent, nodes) { // 바뀐 것만 갈아 끼움
  nodes.forEach((n, i) => { if (parent.children[i] !== n) parent.insertBefore(n, parent.children[i] ?? null) })
  while (parent.children.length > nodes.length) parent.lastElementChild.remove()
}
const day = (sec, style) => new Date(sec * 1000).toLocaleDateString('ko-KR', style)
function ago(sec) {
  const m = Math.floor((Date.now() / 1000 - sec) / 60)
  if (m < 1) return '방금'
  if (m < 60) return `${m}분 전`
  if (m < 1440) return `${Math.floor(m / 60)}시간 전`
  if (m < 10080) return `${Math.floor(m / 1440)}일 전`
  return day(sec, { ...(new Date(sec * 1000).getFullYear() !== new Date().getFullYear() && { year: 'numeric' }), month: 'long', day: 'numeric' })
}
const isSub = name => subs.find(s => s.user === name)
const amount = (n, total) => total > n ? `${n.toLocaleString()}/${total.toLocaleString()}` : n.toLocaleString() // 받은 글 수 / Instagram 에 있는 글 수
const doing = name => { const j = jobs.find(j => j.link === name && j.stage !== 'fail'); return j && (j.album ? '지난 글 받는 중' : '새 글 확인 중') }
const when = p => p.sub ? p.taken : p.saved // 목록에서의 자리 (서버가 차례를 정할 때와 같게)
const byAccount = name => posts.filter(p => p.album === name).sort((a, b) => b.taken - a.taken)
const names = p => p.album === p.user ? p.user : `${p.album}, ${p.user}` // 함께 올린 글은 둘 다
const count = p => {
  const v = p.items.filter(i => i.video).length, s = p.items.length - v
  return [s && `사진 ${s}장`, v && `영상 ${v}개`].filter(Boolean).join(', ')
}
const picture = it => el('img', { src: '/files/' + (it.poster || it.file), alt: '', loading: 'lazy', decoding: 'async' })
const face = name => el('span', { className: 'face', ariaHidden: 'true' }, faces.has(name) ? el('img', { src: `/files/${name}/.avatar.jpg`, alt: '' }) : name[0].toUpperCase())
const iconButton = (name, label, onclick) => el('button', { type: 'button', className: 'icon', ariaLabel: label, title: label, onclick }, icon(name))

// 물에 비친 모습: 사진 아래쪽을 뒤집어 아주 작게 그려 두고, CSS 가 늘려서 흐리게 함
function mirror(shot, from) { // from() 은 지금 보이는 그림
  const pot = el('canvas', { className: 'mirror', width: 40, height: 12, ariaHidden: 'true' }), c = pot.getContext('2d')
  c.setTransform(1, 0, 0, -1, 0, 12)
  shot.append(pot)
  shot.paint = () => { const img = from(); if (img?.naturalWidth) c.drawImage(img, 0, img.naturalHeight * .7, img.naturalWidth, img.naturalHeight * .3, 0, 0, 40, 12) }
}
// 크게 보기의 남는 자리: 사진에서 뽑은 색을 옅게. 빛깔이 뚜렷한 점을 크게 쳐서 평균을 내고, 밝기 · 진하기는 CSS 가 맞춤
const pot = Object.assign(document.createElement('canvas'), { width: 12, height: 12 }).getContext('2d', { willReadFrequently: true })
function tone(img) {
  pot.drawImage(img, 0, 0, 12, 12)
  const { data } = pot.getImageData(0, 0, 12, 12), sum = [0, 0, 0]
  let all = 0
  for (let i = 0; i < data.length; i += 4) {
    const rgb = [...data.slice(i, i + 3)], weight = Math.max(...rgb) - Math.min(...rgb) + 4
    rgb.forEach((v, k) => sum[k] += v * weight)
    all += weight
  }
  return `rgb(${sum.map(v => Math.round(v / all)).join()})`
}
document.addEventListener('load', e => e.target.closest?.('.shot, .stage')?.paint(), true)

const sized = new ResizeObserver(all => { for (const { target } of all) target.fit?.() }) // 사파리는 화면에서 빠진 것의 fit 을 먼저 잊기도 함
/// 옆으로 넘기는 줄 (글의 사진들 · 계정 줄). onmove(몇 번째)
function roller(kids, { arrows = true, onmove } = {}) {
  const strip = el('div', { className: 'strip' }, ...kids), box = el('div', { className: 'roller' }, strip)
  const buttons = arrows ? [-1, 1].map(to => el('button', { type: 'button', className: 'turn', ariaLabel: to < 0 ? '이전' : '다음', onclick: () => box.step(to) }, icon(to < 0 ? 'chevron-left' : 'chevron-right'))) : []
  box.step = to => strip.scrollBy({ left: to * strip.clientWidth })
  box.jump = i => strip.scrollTo({ left: i * strip.clientWidth, behavior: 'instant' })
  strip.fit = strip.onscroll = () => {
    if (!strip.clientWidth) return
    if (arrows) {
      buttons[0].hidden = strip.scrollLeft < 4
      buttons[1].hidden = strip.scrollLeft > strip.scrollWidth - strip.clientWidth - 4
    }
    onmove?.(Math.round(strip.scrollLeft / strip.clientWidth))
  }
  box.append(...buttons)
  sized.observe(strip)
  return box
}
const dots = n => el('div', { className: 'dots', ariaHidden: 'true' }, ...Array.from({ length: n > 1 && n < 6 ? n : 0 }, () => el('i')))
const lit = (box, at, n) => n > 5 ? box.textContent = `${at + 1}/${n}` : [...box.children].forEach((d, i) => d.classList.toggle('on', i === at)) // 많으면 점 대신 숫자

// ── 화면 고르기 ───────────────────────────────────────────
function draw() {
  const hash = location.hash.slice(2), who = hash.startsWith('@') ? hash.slice(1) : '', name = hash.startsWith('album/') ? decodeURIComponent(hash.slice(6)) : ''
  let page = who ? 'account' : name ? 'album' : ['all', 'albums', 'subs', 'log', 'settings', 'about'].includes(hash) ? hash : 'home'
  for (const a of document.querySelectorAll('nav a')) a.ariaCurrent = page.startsWith(a.dataset.to) ? 'page' : null
  document.title = [who || name || { all: '모아보기', albums: '앨범', subs: '구독', log: '기록', settings: '설정', about: '소개' }[page], '건짐'].filter(Boolean).join(' - ')
  if (page === 'home' && !posts.length && !subs.length) page = 'empty'
  $('ask').textContent = page === 'empty' ? '마음에 든 사진을 건져 두세요' : '주소만 붙여넣으세요'
  document.body.dataset.page = page
  sync(main, { home, empty: () => [], all: () => posts.length ? [wallHead.sum(`글 ${posts.length.toLocaleString()}`), finder, wall, tail] : [wallHead.sum(''), wall], albums: albumsPage, album: () => album(name), subs: subsPage, log: logPage, settings: settingsPage, account: () => account(who), about: aboutPage }[page]())
  if (page === 'all') fill()
  here = { all: found, album: () => inAlbum(name), account: () => byAccount(who) }[page]
  if (!here) picked = null
  if (box.open) box.refresh?.()
  paint()
  side()
  sky()
}
// 화면 제목: 물결 위에 그림, 물속에 제목과 수
function band(title, art, ...more) {
  const sum = el('small'), top = el('div', { className: 'band' }, art, el('div', { className: 'title' }, el('h2', { textContent: title }), sum, ...more))
  top.sum = text => { sum.textContent = text; return top }
  return top
}
function floating(id) { // 떠 있는 사진 셋. 사진을 오려 내는 틀의 이름이 겹치지 않게 id 를 바꿈
  const art = $('afloat').cloneNode(true)
  art.removeAttribute('id')
  art.innerHTML = art.innerHTML.replaceAll('"a', '"' + id).replaceAll('#a', '#' + id)
  return art
}
const nothing = text => keep('none', text, () => el('p', { className: 'none' }, icon('float'), text))

const scrolls = new Map() // 뒤로 가면 보던 자리로
let at = location.hash, clicked = false
history.scrollRestoration = 'manual'
history.replaceState(null, '')
addEventListener('scroll', () => scrolls.set(at, scrollY), { passive: true })
addEventListener('click', e => { if (e.target.closest('a[href^="#/"]')) clicked = true }, true)
addEventListener('hashchange', () => {
  const y = clicked ? 0 : scrolls.get(location.hash) ?? 0
  at = location.hash
  clicked = false
  picked = null
  if (view.open && !history.state) view.close()
  draw()
  if (at === '#/log') poll() // 기록은 이 화면을 볼 때만 받아 옴
  scrollTo(0, y)
})

// ── 홈: 계정 줄 + 피드 ─────────────────────────────────────
const feed = el('div', { className: 'feed' }), tail = el('div')
const floor = el('p', { className: 'floor' }, icon('shell'), '여기가 바닥이에요.', el('button', { type: 'button', className: 'soft', textContent: '위로', onclick: () => scrollTo({ top: 0, behavior: 'smooth' }) }))
const opened = Date.now() / 1000 // 화면을 연 뒤에 받은 글은 아래에서 떠오르며 들어옴
let shown = 30 // 목록이 길면 끝(tail)이 다가올 때마다 조금씩 더 그림
const further = new IntersectionObserver(([e]) => {
  if (!e.isIntersecting || shown >= (here?.() ?? posts).length) return
  shown += 30
  draw()
  further.unobserve(tail) // 더 그려도 끝이 아직 가까우면 한 번 더 부르게
  further.observe(tail)
}, { rootMargin: '1200px' })
further.observe(tail)
function home() {
  sync(feed, posts.slice(0, shown).map(card))
  return [people(), feed, tail, ...(shown >= posts.length && posts.length > 2 ? [floor] : [])]
}

const looked = JSON.parse(localStorage.getItem('looked') ?? '{}') // 계정마다 마지막으로 들여다본 때
function people() {
  const last = new Map(subs.filter(s => !posts.some(p => p.album === s.user)).map(s => [s.user, 0]))
  for (const p of posts) if (!last.has(p.album)) last.set(p.album, p.saved)
  const list = [...last].map(([name, saved]) => ({ name, fresh: !!isSub(name) && saved > (looked[name] ?? 0) }))
  return keep('people', JSON.stringify([list, [...faces]]), () => {
    const row = roller(list.map(({ name, fresh }) => el('a', { href: `#/@${name}`, className: fresh ? 'person fresh' : 'person', ariaLabel: fresh ? `${name}, 새 글 있음` : name },
      face(name), el('span', { textContent: name }))))
    row.classList.add('people')
    return row
  })
}

function card(post) {
  return keep('card ' + post.code, JSON.stringify([post, faces.has(post.album)]), () => {
    const n = post.items.length, marks = dots(n)
    let now = 0
    const photos = roller(post.items.map((it, i) => el('button', { type: 'button', className: 'ph', ariaLabel: `${it.video ? '영상 틀기' : '크게 보기'}${n > 1 ? ` (${n}개 중 ${i + 1}번째)` : ''}`, onclick: () => open(post, i, posts, it.video) },
      picture(it), ...(it.video ? [icon('play')] : []))), { onmove: i => { lit(marks, now = i, n); shot.paint() } }), shot = el('div', { className: 'shot' }, photos)
    mirror(shot, () => photos.querySelectorAll('img')[now])
    photos.style.setProperty('--ar', Math.min(Math.max(post.items[0].w / post.items[0].h, 3 / 4), 1.91)) // 아주 긴 것은 피드에서만 조금 잘라 보임
    const text = el('p', { className: 'text', textContent: post.text }), more = el('button', { type: 'button', className: 'more', textContent: '더 보기', hidden: true })
    text.fit = () => { if (!text.classList.contains('all')) more.hidden = text.scrollHeight <= text.clientHeight + 1 }
    more.onclick = () => { text.classList.add('all'); more.remove() }
    sized.observe(text)
    return el('article', { className: post.saved > opened ? 'card new' : 'card' },
      el('div', { className: 'by' },
        el('a', { href: `#/@${post.album}` }, face(post.album), el('b', { textContent: names(post) })),
        el('time', { dateTime: new Date(post.taken * 1000).toISOString(), textContent: ago(post.taken) })),
      shot,
      el('div', { className: 'acts' }, getButton(post), marks, el('span', {}, original(post), markButton(post))),
      ...(post.text ? [text, more] : []))
  })
}
const original = post => el('a', { className: 'icon', href: `https://www.instagram.com/p/${post.code}/`, target: '_blank', rel: 'noreferrer', ariaLabel: 'Instagram에서 보기', title: 'Instagram에서 보기' }, icon('external-link'))
const getButton = post => {
  const n = post.items.length
  return el('button', { type: 'button', className: 'soft', onclick: () => toDevice(post.items) }, icon('download'), n > 1 ? `${n}개 내려받기` : '내려받기')
}
async function toDevice(items) {
  for (const it of items) {
    el('a', { href: '/files/' + it.file, download: '' }).click()
    await new Promise(r => setTimeout(r, 400)) // 사파리는 연달아 누르면 마지막 것만 받음
  }
}
async function bundle(list, name) { // 파일이 하나면 그대로, 여럿이면 zip 하나로
  const items = list.flatMap(p => p.items)
  if (items.length < 2) return toDevice(items)
  for (let i = 0; i < list.length; i += 3000) { // 주소가 너무 길어지지 않게 나눔
    el('a', { href: '/api/zip?codes=' + list.slice(i, i + 3000).map(p => p.code), download: `건짐 ${name}${list.length > 3000 ? ` ${i / 3000 + 1}` : ''}.zip` }).click()
    await new Promise(r => setTimeout(r, 400))
  }
}

// ── 고르기: 여러 글을 한꺼번에 담고, 내려받고, 지움 ─────────────
let picked = null, here // 고른 글 번호 (고르는 중이 아니면 null), 지금 화면의 글 목록
const chosen = () => here().filter(p => picked.has(p.code)) // 찾기로 가려져 안 보이는 글은 지우지 않게, 보이는 것만
const rest = () => here().filter(p => !picked.has(p.code)) // 지금 화면에서 아직 안 고른 글
const pick = codes => { picked = codes; paint() }
function tap(post, i, list) { // 고르는 중이면 고르고, 아니면 크게 봄
  if (!picked) return open(post, i, list(), post.items[i].video)
  if (!picked.delete(post.code)) picked.add(post.code)
  paint()
}
const tool = (name, label, onclick, className = '') => el('button', { type: 'button', className, onclick }, icon(name), label)
const picker = () => tool('circle-check', '고르기', () => pick(picked ? null : new Set()), 'pick')
const tools = (name, list, ...more) => el('div', { className: 'tools' }, picker(), tool('download', '모두 내려받기', () => bundle(list(), name)), ...more)

const many = el('b', { role: 'status' }), whole = el('button', { type: 'button', onclick: () => { const on = rest().length > 0; for (const p of here()) on ? picked.add(p.code) : picked.delete(p.code); paint() } })
const actions = [
  tool('bookmark', '앨범에 담기', () => shelve(chosen()), 'soft'),
  tool('download', '내려받기', () => bundle(chosen(), `글 ${chosen().length}개`), 'soft'),
  tool('trash-2', '지우기', () => erase(chosen()), 'soft')]
tray.append(el('p', {}, many, whole, iconButton('x', '고르기 그만', () => pick(null))), el('div', { className: 'buttons' }, ...actions))
addEventListener('keydown', e => { if (e.key === 'Escape' && picked && !box.open) pick(null) })

function paint() { // 고른 표시 · 담은 표시 · 고른 글 막대
  const kept = new Set(albums.flatMap(a => a.codes))
  for (const b of document.querySelectorAll('.mark')) b.classList.toggle('on', kept.has(b.code))
  for (const b of document.querySelectorAll('.cell, .tile')) b.ariaPressed = picked && picked.has(b.code)
  for (const b of document.querySelectorAll('.pick')) b.ariaPressed = !!picked
  tray.hidden = !picked
  const n = picked && chosen().length
  many.textContent = n ? `글 ${n}개` : '글을 고르세요'
  whole.textContent = !picked || rest().length ? '모두' : '풀기'
  for (const b of actions) b.disabled = !n
}

// ── 작은 창: 앨범에 담기 · 정말 지울지 묻기 ─────────────────────
function popup(title, ...kids) {
  delete box.refresh
  box.className = ''
  box.replaceChildren(el('div', {}, el('h2', { id: 'about', textContent: title }), ...kids, el('p', { className: 'oops', role: 'alert' })))
  if (!box.open) box.showModal()
}
box.onclick = e => { if (e.target === box) box.close() }
function sure(title, words, verb, list, go, back = '그만두기') {
  popup(title, el('div', { className: 'peek' }, ...list.slice(0, 5).map(p => picture(p.items[0])), ...(list.length > 5 ? [`+${list.length - 5}`] : [])), el('p', { textContent: words }),
    el('div', { className: 'buttons' }, el('button', { type: 'button', className: 'soft', textContent: back, onclick: () => box.close() }), el('button', { type: 'button', className: 'go bad', textContent: verb, onclick: go })))
}
const erase = list => sure(`글 ${list.length}개를 지울까요?`, '받아 둔 사진과 영상 파일이 사라지고, 되돌릴 수 없어요. Instagram에 있는 글은 그대로예요.', '지우기', list, async () => {
  if (!await send('DELETE', '/api/posts', list.map(p => p.code))) return
  picked = null
  box.close()
  if (view.open) view.close()
  say(`글 ${list.length}개를 지웠어요.`)
  poll()
})
const markButton = post => Object.assign(iconButton('bookmark', '앨범에 담기', () => shelve([post])), { className: 'icon mark', code: post.code })
function shelve(list) { // 앨범마다 켜고 끔. 창을 닫기 전에는 비운 앨범도 남겨 두어 다시 켤 수 있게
  const codes = list.map(p => p.code), names = albums.map(a => a.name), rows = { __proto__: null }, shelf = el('div', { className: 'names' })
  const put = async (name, on) => { const ok = await send('POST', '/api/albums', { name, codes, on }); await poll(); refresh(); return ok }
  const field = el('input', { required: true, maxLength: 40, placeholder: '새 앨범 이름', ariaLabel: '새 앨범 이름', autocomplete: 'off' })
  const refresh = () => sync(shelf, names.map(name => {
    const has = albums.find(a => a.name === name)?.codes ?? [], n = codes.filter(c => has.includes(c)).length
    const row = rows[name] ??= el('label', {}, el('input', { type: 'checkbox', onchange: e => put(name, e.target.checked) }), el('b', { textContent: name }), el('small'))
    Object.assign(row.firstChild, { checked: n === codes.length, indeterminate: n > 0 && n < codes.length })
    row.lastChild.textContent = `글 ${has.length}`
    return row
  }))
  refresh() // 창을 띄우기 전에 그려야 첫 앨범에 초점이 감 (이름 칸에 가면 휴대폰 자판이 올라옴)
  popup('앨범에 담기', shelf,
    el('form', { onsubmit: async e => {
      e.preventDefault()
      const name = field.value.trim()
      if (!name || !await put(name, true)) return
      if (!names.includes(name)) names.unshift(name)
      field.value = ''
      refresh()
    } }, field, el('button', { className: 'go', textContent: '만들기' })),
    el('button', { type: 'button', className: 'soft', textContent: '닫기', onclick: () => box.close() }))
  box.refresh = refresh
}

// ── 계정 화면 ─────────────────────────────────────────────
function account(name) {
  const list = byAccount(name), cover = widest(list)
  looked[name] = Math.floor(Date.now() / 1000)
  localStorage.setItem('looked', JSON.stringify(looked))
  const head = keep('head ' + name, `${faces.has(name)} ${cover?.file}`, () => {
    const about = el('p'), follow = el('button', { type: 'button' }), check = el('button', { type: 'button', className: 'soft', textContent: '새 글 확인', onclick: () => get('@' + name) })
    const top = el('div', { className: 'head' }, cover ? banner(cover) : '', face(name),
      el('div', { className: 'who' }, el('h2', { textContent: name }), about),
      el('div', { className: 'buttons' }, follow, check, el('a', { className: 'soft', href: `https://www.instagram.com/${name}/`, target: '_blank', rel: 'noreferrer', ariaLabel: 'Instagram에서 보기', title: 'Instagram에서 보기' }, icon('external-link'))))
    top.update = n => {
      const sub = isSub(name), busy = !!doing(name)
      about.textContent = [`받은 글 ${amount(n, sub?.total)}`, doing(name) ?? (sub && `${ago(sub.checked)} 확인`)].filter(Boolean).join(' · ')
      if (sub?.total > n && sub.past !== 'all' && !login) about.append(' · ', el('a', { href: '#/settings', textContent: '나머지도 받기' }))
      follow.className = sub ? 'soft' : 'go'
      follow.replaceChildren(...(sub ? [icon('check'), '구독 중'] : ['구독']))
      follow.title = sub ? '누르면 구독을 끊어요. 받은 사진은 그대로 있어요.' : ''
      follow.disabled = !sub && busy
      follow.onclick = () => sub ? fetch(`/api/subs/${name}`, { method: 'DELETE' }).then(poll) : get('@' + name)
      check.hidden = !sub
      check.disabled = busy
    }
    return top
  })
  head.update(list.length)
  return [head, ...(list.length ? [keep('tools ' + name, '', () => tools(name, () => byAccount(name))), grid(name, () => byAccount(name)), tail] : [nothing('아직 받은 글이 없어요.')])]
}
// 표지: 사진 가운데 가장 옆으로 긴 것
const widest = list => list.flatMap(p => p.items).sort((a, b) => a.video - b.video || b.w / b.h - a.w / a.h)[0]
function banner(it) {
  const shot = el('div', { className: 'shot cover' }, picture(it))
  mirror(shot, () => shot.querySelector('img'))
  return shot
}
function grid(id, list) { // 세 칸 격자 (계정 · 앨범)
  const cells = keep('grid ' + id, '', () => el('div', { className: 'grid' }))
  sync(cells, list().slice(0, shown).map(p => keep(`cell ${id} ${p.code}`, JSON.stringify(p), () => Object.assign(el('button', { type: 'button', className: 'cell', ariaLabel: `${p.user}, ${day(p.taken, { dateStyle: 'long' })}, ${count(p)}`, onclick: () => tap(p, 0, list) },
    picture(p.items[0]), ...(p.items.length > 1 ? [icon('layers')] : p.items[0].video ? [icon('play')] : [])), { code: p.code }))))
  return cells
}

// ── 앨범 ─────────────────────────────────────────────────
const inAlbum = name => (albums.find(a => a.name === name)?.codes ?? []).map(c => posts.find(p => p.code === c)).filter(Boolean).reverse() // 나중에 담은 것부터
const albumsHead = band('앨범', floating('b'))
function albumsPage() {
  const list = albums.map(({ name }) => ({ name, in: inAlbum(name) })).filter(a => a.in.length)
  albumsHead.sum(list.length ? `${list.length}개` : '')
  if (!list.length) return [albumsHead, nothing('아직 앨범이 없어요. 사진 아래 책갈피를 누르면 앨범에 담을 수 있어요.')]
  return [albumsHead, keep('albums', JSON.stringify(list), () => el('div', { className: 'shelf' }, ...list.map(a => el('a', { href: '#/album/' + encodeURIComponent(a.name) },
    el('span', {}, ...a.in.slice(0, a.in.length > 2 ? 3 : 1).map(p => picture(p.items[0]))), el('b', { textContent: a.name }), el('small', { textContent: `글 ${a.in.length}` })))))]
}
function album(name) {
  const list = () => inAlbum(name), now = list()
  if (!now.length) return [nothing('비어 있는 앨범이에요.')]
  const drop = () => sure('앨범을 없앨까요?', `‘${name}’에 담아 둔 사진은 그대로 있어요.`, '없애기', list(), async () => {
    if (!await send('POST', '/api/albums', { name, codes: albums.find(a => a.name === name).codes, on: false })) return
    box.close()
    await poll()
    location.replace('#/albums')
  })
  const cover = widest(now), head = keep('album ' + name, cover.file, () => el('div', { className: 'head' }, banner(cover),
    el('div', { className: 'who' }, el('h2', { textContent: name }), el('p')), tools(name, list, tool('trash-2', '앨범 없애기', drop))))
  head.querySelector('p').textContent = `글 ${now.length}`
  return [head, grid('album ' + name, list), tail]
}

// ── 구독 ─────────────────────────────────────────────────
const subRows = (where, thumbs) => subs.map(({ user, checked, total }) => {
  const recent = thumbs ? byAccount(user).slice(0, 3) : []
  const row = keep(where + user, JSON.stringify([faces.has(user), recent.map(p => p.items[0].file)]), () => {
    const much = el('small'), state = el('small'), again = iconButton('refresh-cw', `${user} 새 글 확인`, () => get('@' + user))
    const li = el('li', {}, el('a', { href: `#/@${user}` }, face(user), el('span', {}, el('b', { textContent: user }), el('span', {}, much, state)), ...recent.map(p => picture(p.items[0]))), again)
    li.update = (checked, total) => {
      const now = doing(user), n = posts.filter(p => p.album === user).length
      again.disabled = !!now
      much.textContent = `글 ${amount(n, total)}`
      state.textContent = now ?? `${ago(checked)} 확인`
    }
    return li
  })
  row.update(checked, total)
  return row
})
const allButton = () => el('button', { type: 'button', textContent: '모두 확인', onclick: () => Promise.all(subs.map(s => get('@' + s.user))) })
const subsList = el('ul', { className: 'subs' }), miniList = el('ul', { className: 'subs' })
const miniHead = el('div', { className: 'title' }, el('h2', { textContent: '구독' }), allButton())
const subsHead = band('구독', icon('bottle'), Object.assign(allButton(), { className: 'soft' }))
const toggle = el('input', { type: 'checkbox', role: 'switch', onchange: () => send('PUT', '/api/auto', toggle.checked).then(poll) })
const autoRow = el('label', { className: 'auto' }, el('span', {}, el('b', { textContent: '새 글 저절로 받기' }), el('small', { textContent: '켜면 하루에 한 번 확인해서 받아 둬요. Instagram 약관은 허락 없는 자동 수집을 금지하고 있으니 알고 켜세요.' })), toggle)
const gatedToggle = el('input', { type: 'checkbox', role: 'switch', onchange: () => send('PUT', '/api/gated', gatedToggle.checked).then(poll) })
const gatedRow = el('label', { className: 'auto' }, el('span', {}, el('b', { textContent: '로그인해야 보이는 글도 받기' }), el('small', { textContent: '나이 제한처럼 로그인한 사람에게만 보이는 글을 내 로그인으로 열어요. 로그인을 더 많이 쓰니 계정이 제한될 수 있어요. 비공개 계정은 받지 않아요.' })), gatedToggle)
const loginText = el('small'), loginButton = el('button', { type: 'button' })
const loginRow = el('div', { className: 'auto' }, el('span', {}, el('b', { textContent: '지난 글까지 모두 받기' }), loginText), loginButton)
// 서버에 있는 크롬으로 로그인. 이 창을 연 사람만 볼 수 있고, 닫으면 크롬도 꺼짐
async function signIn() {
  let path = '', rfb, left = false
  const leave = () => { left = true; rfb?.disconnect(); if (path) fetch(path, { method: 'DELETE' }); path = '' }
  const note = text => screen.replaceChildren(el('p', { textContent: text }))
  const screen = el('div', { className: 'screen' })
  const words = el('input', { type: 'password', placeholder: '여기에 쓰고 넣기', ariaLabel: '창에 넣을 글자', autocomplete: 'off' })
  const done = el('button', { type: 'button', className: 'go', textContent: '로그인 끝냄', disabled: true, onclick: async () => {
    done.disabled = true
    const ok = await send('PUT', path)
    done.disabled = false
    if (!ok) return
    path = ''
    box.close()
    welcome()
  } })
  popup('로그인', screen, el('div', { className: 'side' },
    el('p', { textContent: 'Instagram에 평소처럼 로그인하고 [로그인 끝냄]을 누르세요. 아이디와 비밀번호는 저장하지 않고, 창은 10분 뒤에 닫혀요.' }),
    el('form', { onsubmit: e => {
      e.preventDefault()
      for (const c of words.value) { const n = c.codePointAt(0); rfb?.sendKey(n < 256 ? n : 0x1000000 + n) }
      words.value = ''
    } }, words, el('button', { className: 'soft', textContent: '넣기' })),
    el('p', { textContent: '휴대폰이거나 붙여넣을 때는 창에서 칸을 먼저 누르고 위에 쓰세요.' }),
    done,
    el('p', { textContent: '약관은 자동 수집을 금지하고 있어서 계정이 제한될 수 있으니 알고 쓰세요.' }),
    el('button', { type: 'button', className: 'link', textContent: '안 되면 쿠키로 로그인', onclick: () => { leave(); pasteIn() } })))
  box.className = 'login'
  box.addEventListener('close', leave, { once: true })
  note('Instagram을 여는 중이에요.')
  const res = await send('POST', '/api/login/window')
  if (!res) return note('창을 열지 못했어요.')
  path = '/api/login/window/' + await res.text()
  if (left) return leave()
  const { default: RFB } = await import('/novnc/core/rfb.js')
  if (left) return
  note('')
  rfb = new RFB(screen, `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}${path}`)
  rfb.scaleViewport = true
  rfb.background = 'transparent'
  rfb.addEventListener('connect', () => { done.disabled = false; rfb.focus() })
  rfb.addEventListener('disconnect', () => { if (!left) { done.disabled = true; note('창이 닫혔어요. 다시 열어 주세요.') } })
}
const welcome = () => { say('로그인했어요. 구독한 계정을 처음 글까지 받아요.'); poll() }
function pasteIn() {
  const field = el('input', { type: 'password', required: true, placeholder: 'sessionid 값', ariaLabel: 'sessionid 값', autocomplete: 'off' }), button = el('button', { className: 'go', textContent: '로그인' })
  popup('로그인', el('ol', {}, ...['PC 크롬에서 instagram.com에 로그인해요.', 'F12를 누르고 ‘애플리케이션’ 탭의 ‘쿠키’에서 instagram.com을 골라요.', '‘sessionid’ 줄의 값을 복사해 붙여넣어요.'].map(t => el('li', { textContent: t }))),
    el('form', { onsubmit: async e => {
      e.preventDefault()
      button.disabled = true
      const ok = await send('PUT', '/api/login', { text: field.value })
      button.disabled = false
      if (!ok) return
      box.close()
      welcome()
    } }, field, button),
    el('p', { textContent: '이 값은 비밀번호와 같아요. 이 서버에만 두고, 글 목록을 볼 때 Instagram에만 보내요. 약관은 자동 수집을 금지하고 있어서 계정이 제한될 수 있으니 알고 쓰세요.' }))
}
function subsPage() {
  subsHead.sum(subs.length ? `계정 ${subs.length}` : '')
  if (!subs.length) return [subsHead, nothing('아직 구독한 계정이 없어요. 주소 칸에 계정 이름이나 주소를 넣으면 최근 글부터 받아요.')]
  sync(subsList, subRows('page ', true))
  return [subsHead, subsList]
}

// ── 설정 ─────────────────────────────────────────────────
const settingsHead = band('설정', icon('float')), versionText = el('small')
const aboutRow = el('a', { className: 'auto', href: '#/about' }, el('span', {}, el('b', { textContent: '건짐 소개' }), versionText), icon('chevron-right'))
const logRow = el('a', { className: 'auto', href: '#/log' }, el('span', {}, el('b', { textContent: '기록' }), el('small', { textContent: '받은 글과 받지 못한 까닭을 봐요.' })), icon('chevron-right'))
function settingsPage() {
  Object.assign(toggle, { checked: auto })
  Object.assign(gatedToggle, { checked: gated && login, disabled: !login })
  versionText.textContent = version
  loginText.textContent = login ? '로그인했어요. 구독한 계정은 처음 글까지 받아요.' : '로그인하지 않으면 Instagram이 최근 글 36개까지만 보여 줘요.'
  Object.assign(loginButton, login ? { className: 'soft', textContent: '로그아웃', onclick: () => send('DELETE', '/api/login').then(poll) } : { className: 'go', textContent: '로그인', onclick: signIn })
  return [settingsHead, loginRow, gatedRow, autoRow, logRow, aboutRow]
}

// ── 기록 ─────────────────────────────────────────────────
let onlyFails = false
const lines = el('div', { className: 'log' }), failsOnly = tool('circle-check', '못 받은 것만', () => { onlyFails = !onlyFails; failsOnly.ariaPressed = onlyFails; draw() })
const allAgain = tool('refresh-cw', '모두 다시', () => { const list = missed(); get(list.map(l => `https://www.instagram.com/${l.link}/`).join(' ')) })
const logTools = el('div', { className: 'tools' }, failsOnly, allAgain, tool('trash-2', '비우기', () => sure('기록을 비울까요?', '받아 둔 사진과 영상은 그대로 있어요. 받지 못한 글의 목록도 함께 사라져요.', '비우기', [], async () => {
  if (!await send('DELETE', '/api/log')) return
  box.close()
  poll()
})))
const logHead = band('기록', icon('shell'))
const lineText = { got: l => `글 ${l.n.toLocaleString()}개를 받았어요.`, fail: l => l.text, check: l => l.n ? `새로 받을 글 ${l.n}개를 찾았어요.` : '새 글이 없어요.', rest: l => `${l.text} 30분 쉬었다가 이어서 받아요.`, enter: () => '로그인했어요.', leave: () => '로그인을 풀었어요.' }
const missing = l => l.kind === 'fail' && l.link.includes('/') && !posts.some(p => 'p/' + p.code === l.link) && !jobs.some(j => j.link === l.link && j.stage !== 'fail') // 아직 못 받은 글
const missed = () => logs.filter(missing)
function logPage() {
  const left = new Set(missed()), list = onlyFails ? logs.filter(l => left.has(l)) : logs, out = []
  let last = ''
  for (const l of list) {
    const today = savedDay(l.at)
    if (today !== last) out.push(keep('log day ' + (last = today), '', () => el('h2', { textContent: today })))
    out.push(keep(`log ${l.at} ${l.kind} ${l.link}`, JSON.stringify([l, left.has(l)]), () => {
      const open = l.link.includes('/') && l.kind === 'fail'
      return el('div', { className: l.kind === 'fail' ? 'line bad' : 'line' },
        el('time', { dateTime: new Date(l.at * 1000).toISOString(), textContent: new Date(l.at * 1000).toLocaleTimeString('ko-KR', { hour: '2-digit', minute: '2-digit', hour12: false }) }),
        el('p', {}, ...(l.who ? [el('a', { href: `#/@${l.who}` }, el('b', { textContent: l.who }))] : []), el('span', { textContent: lineText[l.kind](l) }),
          ...(open ? [el('a', { className: 'post', href: `https://www.instagram.com/${l.link}/`, target: '_blank', rel: 'noreferrer', title: 'Instagram에서 보기' }, l.link.split('/').pop(), icon('external-link'))] : [])),
        ...(left.has(l) ? [iconButton('refresh-cw', '다시 받기', () => get(`https://www.instagram.com/${l.link}/`))] : []))
    }))
  }
  allAgain.hidden = !left.size
  sync(lines, out)
  return [logHead.sum(left.size ? `못 받은 글 ${left.size}` : ''), ...(logs.length ? [logTools] : []), list.length ? lines : nothing(onlyFails ? '못 받은 글이 없어요.' : '아직 기록이 없어요.')]
}

// ── 모아보기: 오늘 · 어제 · 달마다, 줄마다 꽉 차게 ──────────────
const wall = el('div', { className: 'wall' }), wallHead = band('모아보기', icon('fish'))
const find = el('input', { type: 'search', placeholder: '계정이나 글에서 찾기', ariaLabel: '계정이나 글에서 찾기', enterKeyHint: 'search', oninput: () => { fill(); paint() }, onkeydown: e => { if (e.key === 'Enter') find.blur() } })
const finder = el('div', { className: 'tools' }, el('label', { className: 'find' }, icon('search'), find), picker())
const plain = text => text.normalize('NFC').toLowerCase()
function found() { // 적은 낱말이 모두 들어간 글
  const words = plain(find.value).split(/\s+/).filter(Boolean)
  return words.length ? posts.filter(p => { const text = plain(`@${p.album} @${p.user} ${p.text}`); return words.every(w => text.includes(w)) }) : posts
}
function savedDay(sec, style = { day: 'numeric', weekday: 'long' }) {
  const start = d => new Date(d).setHours(0, 0, 0, 0), days = Math.round((start(Date.now()) - start(sec * 1000)) / 864e5)
  return days < 1 ? '오늘' : days === 1 ? '어제' : day(sec, { ...(new Date(sec * 1000).getFullYear() !== new Date().getFullYear() && { year: 'numeric' }), month: 'long', ...style })
}
function tile(post, i) {
  const it = post.items[i], n = post.items.length
  return keep(`tile ${post.code} ${i}`, JSON.stringify(post), () => {
    const t = el('button', { type: 'button', className: ['tile', i === 0 && 'first', i === n - 1 && 'last'].filter(Boolean).join(' '), ariaLabel: `${post.user}, ${it.video ? '영상' : '사진'}${n > 1 ? ` ${n}개 중 ${i + 1}번째` : ''}`, onclick: () => tap(post, i, found) },
      picture(it), ...(it.video ? [icon('play')] : []))
    t.code = post.code
    t.style.setProperty('--ar', it.w / it.h)
    return t
  })
}
function fill() {
  const hits = found()
  if (!hits.length) return wall.replaceChildren(nothing(posts.length ? '찾는 글이 없어요. 낱말을 줄이거나 바꿔 보세요.' : '아직 받은 사진이 없어요. 글 주소를 붙여넣으면 여기에 모여요.'))
  const width = wall.clientWidth, high = parseFloat(getComputedStyle(wall).getPropertyValue('--row')), out = []
  for (const [name, list] of Object.entries(Object.groupBy(hits.slice(0, shown), p => savedDay(when(p), {})))) {
    out.push(el('h2', { textContent: name }))
    let row = el('div', { className: 'row' }), sum = 0
    for (const post of list) post.items.forEach((it, i) => {
      row.append(tile(post, i))
      sum += it.w / it.h
      if (sum * high >= width) { out.push(row); row = el('div', { className: 'row' }); sum = 0 }
    })
    if (!sum) continue
    const rest = el('i') // 덜 찬 마지막 줄은 늘리지 않고 남은 자리를 비워 둠
    rest.style.setProperty('--ar', width / high - sum)
    row.append(rest)
    out.push(row)
  }
  const held = wall.contains(document.activeElement) && document.activeElement
  wall.replaceChildren(...out)
  if (held) held.focus({ preventScroll: true })
}
let wallWidth = 0
wall.fit = () => { if (wall.clientWidth && wall.clientWidth !== wallWidth) { wallWidth = wall.clientWidth; fill() } }
sized.observe(wall)

// ── 소개 ─────────────────────────────────────────────────
const away = (href, textContent) => el('a', { href, textContent, target: '_blank', rel: 'noreferrer' })
// 물 위에서 바닥까지: 내려갈수록 물빛이 깊어짐
const layer = (name, ...kids) => el('section', { className: name }, ...kids)
const haul = el('dl')
const about = el('div', { className: 'about' },
  layer('sky', el('h2', {}, el('span', { textContent: '피드는 흘러가요.' }), el('span', { textContent: '마음에 든 사진까지 흘려보낼 필요는 없어요.' })), floating('c')),
  layer('shallow', el('p', { textContent: '건짐은 Instagram의 공개 글을 내 서버에 건져 두는 곳이에요. 주소 하나면 원본 사진과 1080p 영상이 내 폴더에 남아요.' })),
  layer('middle', icon('fish'), el('p', { textContent: '좋아하는 계정은 구독해 두세요. 새 글을 챙기고, 지난 글도 거슬러 올라가며 모아요. 받은 것은 내 서버 밖으로 나가지 않아요.' })),
  layer('deep', haul, el('ul', {}, ...[['만든 사람', away('https://github.com/aodrha03', '이명균')], ['라이선스', 'MIT'], ['함께 쓴 것', away('/licenses.txt', '글꼴 · 아이콘')]]
    .map(([name, what]) => el('li', {}, el('b', { textContent: name }), what))), icon('shell')))
function aboutPage() { // 지금까지 건진 만큼
  const items = posts.flatMap(p => p.items), films = items.filter(i => i.file.endsWith('.mp4')).length
  haul.hidden = !items.length
  haul.replaceChildren(...[['사진', items.length - films, '장'], ['영상', films, '개'], ['계정', new Set(posts.map(p => p.album)).size, '곳']]
    .map(([name, n, unit]) => el('div', {}, el('dt', { textContent: name }), el('dd', { textContent: n.toLocaleString() + unit }))))
  return [about]
}

// ── 주소 칸 · 받는 중 · 구독 목록 ─────────────────────────────
let batch = new Set() // 줄이 비었다가 다시 찬 뒤로 받은 글 모두 (몇 개 중 몇 개인지)
function side() {
  const live = jobs.filter(j => j.stage !== 'fail'), work = live.find(j => j.stage === 'work') ?? live[0], out = []
  const line = (left, right, ...rest) => el('div', { className: 'job' }, el('p', {}, el('b', { textContent: left }), el('span', { textContent: right })), ...rest)
  const loads = live.filter(j => j.link.includes('/')), past = live.filter(j => j.link === j.album)
  if (!live.length) { if (batch.size && !jobs.length) say(`글 ${batch.size}개를 건졌어요.`); batch = new Set() }
  $('float').classList.toggle('bite', !!live.length && paused * 1000 < Date.now())
  for (const j of loads) batch.add(j.id)
  if (live.length && paused * 1000 > Date.now()) {
    out.push(line('Instagram이 잠깐 막았어요', '', el('p', { textContent: `${new Date(paused * 1000).toLocaleTimeString('ko-KR', { hour: 'numeric', minute: '2-digit' })}에 이어서 받아요.` })))
  } else if (work && !work.link.includes('/') && !work.album) {
    out.push(line(`${work.link} 새 글 확인 중`, ''))
  } else if (work) {
    const items = work.post?.items ?? [], got = items.filter(i => i.file).length, name = work.post?.album ?? work.album
    // 지난 글을 넘겨 가는 중이면 그 계정의 글 전체 가운데 얼마인지
    const total = past.some(j => j.link === name) && isSub(name)?.total, mine = total ? byAccount(name).length : 0
    const [done, all] = total > mine ? [mine, total] : [batch.size - loads.length, batch.size]
    out.push(line([name, items[got]?.video && '영상', '받는 중'].filter(Boolean).join(' '), all > 1 ? `${(done + 1).toLocaleString()}/${all.toLocaleString()}` : items.length > 1 ? `${got}/${items.length}` : '',
      el('progress', { max: all, value: done + (items.length && got / items.length), ariaLabel: '받은 만큼' })))
  }
  if (live.length > 1) out[0].firstChild.append(el('button', { type: 'button', textContent: '그만', onclick: () => past.length ? sure('지난 글을 그만 받을까요?', '받은 글은 그대로 있고, 새 글은 앞으로도 확인할 수 있어요. 나중에 나머지를 받으려면 구독을 끊었다가 다시 구독하세요.', '그만 받기', [], stop, '계속 받기') : stop() }))
  for (const [error, list] of Object.entries(Object.groupBy(jobs.filter(j => j.stage === 'fail'), j => j.error))) {
    out.push(el('div', { className: 'job bad' }, el('b', { textContent: error }),
      el('p', {}, el('span', { textContent: `글 ${list.length}개` }),
        el('button', { type: 'button', textContent: '다시', onclick: () => list.forEach(j => get(`instagram.com/${j.link}`)) }),
        el('button', { type: 'button', textContent: '닫기', onclick: () => drop(list) })),
      el('ul', {}, ...list.map(j => el('li', {}, el('a', { href: `https://www.instagram.com/${j.link}/`, target: '_blank', rel: 'noreferrer', title: 'Instagram에서 보기' }, el('b', { textContent: j.album || '글' }), el('span', { textContent: j.link.split('/').pop() }), icon('external-link')))))))
  }
  $('jobs').replaceChildren(...out)
  sync(miniList, subRows('mini '))
  sync($('mini'), subs.length ? [miniHead, miniList] : [])
}
const drop = list => Promise.all(list.map(j => fetch(`/api/jobs/${j.id}`, { method: 'DELETE' }))).then(poll)
async function stop() {
  if (!await send('DELETE', '/api/jobs')) return
  if (box.open) box.close()
  batch = new Set()
  poll()
}

let hush
function say(text) {
  clearTimeout(hush)
  delete $('say').dataset.off
  $('say').textContent = text
  if (text) hush = setTimeout(() => $('say').textContent = '', 6000)
}
const hasField = () => wide.matches || ['home', 'empty', 'subs'].includes(document.body.dataset.page)
function toField() { // 좁은 화면에서 주소 칸이 없는 쪽이면 홈으로
  if (!hasField()) { history.pushState(null, '', '#/'); at = '#/'; draw() }
  if (!wide.matches) scrollTo(0, 0)
}
async function send(method, path, body) { // 잘 되면 답을 돌려주고, 안 되면 까닭을 알려 줌 (작은 창이 떠 있으면 그 안에)
  const oops = box.open && box.querySelector('.oops')
  if (oops) oops.textContent = ''
  const res = await fetch(path, { method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).catch(() => null)
  if (res?.ok) { fetched = 0; return res }
  const why = res ? await res.text() : '서버에 연결되지 않아요. 도커가 켜져 있는지 확인해 주세요.'
  if (oops) oops.textContent = why
  else say(why)
}
async function get(text) {
  const res = await send('POST', '/api/jobs', { text })
  if (!res) return false
  const { added, known } = await res.json()
  say(added || !known ? '' : known > 1 ? '모두 이미 받은 글이에요.' : '이미 받은 글이에요.')
  poll()
  return true
}
const isAccount = text => /^\s*@?[\w.]+\s*$/.test(text) || /instagram\.com\/(?!(p|reel|reels|tv|share|stories|explore)\b)[\w.]+/.test(text) && !/\/(p|reel|reels|tv)\/[\w-]{9}/.test(text)
const label = () => $('bar').querySelector('button').textContent = isAccount(url.value) ? '구독' : '받기'
url.oninput = label
const magic = { 금도끼: sink, 은도끼: sink, 산신령: sink, 낚시: () => pull(), 월척: () => say(odd('fish')) }
$('bar').onsubmit = async e => {
  e.preventDefault()
  const spell = magic[url.value.trim()]
  if (spell) spell()
  else if (!await get(url.value)) return
  url.value = ''
  label()
}
const years = sec => { // 몇 년 전 오늘인지 (오늘과 다른 날이면 0)
  const then = new Date(sec * 1000), now = new Date()
  return then.getMonth() === now.getMonth() && then.getDate() === now.getDate() ? now.getFullYear() - then.getFullYear() : 0
}
let pulled = false
function pull() { // 찌를 당기면 예전에 받은 사진이 아무거나 올라오고, 가끔 다른 것이 걸림. 몇 년 전 오늘 것이 있으면 처음 한 번은 꼭, 그 뒤로는 가끔 그것부터
  const old = posts.filter(p => years(p.saved) || years(p.taken)), lucky = old.length > 0 && (!pulled || Math.random() < .3)
  const from = lucky ? old : posts, post = from[Math.floor(Math.random() * from.length)]
  pulled = true
  if (!post || !lucky && Math.random() < .2) return say(odd())
  rise(picture(post.items[0]), '크게 보기', () => open(post, 0, posts))
  const saved = years(post.saved), n = saved || years(post.taken)
  say(n ? `${n > 1 ? `${n}년 전` : '작년'} 오늘 ${saved ? '건진' : '올라온'} 사진이에요.` : `${savedDay(post.saved)} 건진 사진이에요.`)
}
$('float').onclick = pull
$('plus').onclick = () => { toField(); url.focus() }
// 화면 아무 데서나 붙여넣기: 글이면 바로 받고, 계정이면 칸에 넣어 두고 [구독]을 누르게 함
addEventListener('paste', e => {
  const text = e.clipboardData.getData('text')
  if (view.open || box.open || !text.includes('instagram.com/')) return
  e.preventDefault()
  toField()
  url.value = isAccount(text) ? text.trim() : ''
  label()
  if (url.value) $('bar').querySelector('button').focus()
  else get(text)
})

// ── 글 하나 크게 보기 ──────────────────────────────────────
let around = [], step // 앞뒤로 넘길 글 목록, 화살표가 할 일
function open(post, i, list, play) {
  around = list
  history[view.open ? 'replaceState' : 'pushState']({ code: post.code, i }, '') // 휴대폰에서 뒤로 가면 닫히게
  show(post, i, play)
}
function show(post, i, play) {
  const n = post.items.length, where = around.findIndex(p => p.code === post.code), marks = dots(n)
  let now = i
  const media = post.items.map((it, k) => {
    const src = '/files/' + it.file
    return it.video ? el('video', { src, poster: it.poster && '/files/' + it.poster, controls: true, playsInline: true, preload: 'metadata' })
      : el('img', { src, alt: `${post.user} 사진${n > 1 ? ` ${k + 1}` : ''}` })
  })
  const arrows = [-1, 1].map(to => el('button', { type: 'button', className: 'turn', ariaLabel: to < 0 ? '이전' : '다음', onclick: () => step(to) }, icon(to < 0 ? 'chevron-left' : 'chevron-right')))
  const one = el('button', { type: 'button', className: 'go', onclick: () => toDevice([post.items[now]]) }, icon('download'), '')
  const stage = roller(media, { arrows: false, onmove: k => {
    now = k
    lit(marks, k, n)
    stage.paint()
    media.forEach((m, j) => { if (j !== k) m.pause?.() })
    one.lastChild.data = n < 2 ? '내려받기' : post.items[k].video ? '이 영상' : '이 사진'
    arrows.forEach((b, j) => b.hidden = j ? k === n - 1 && !around[where + 1] : k === 0 && !around[where - 1])
  } })
  step = to => {
    if (post.items[now + to]) return stage.step(to)
    const next = around[where + to]
    if (next) open(next, to > 0 ? 0 : next.items.length - 1, around)
  }
  stage.classList.add('stage')
  stage.paint = () => { // 영상은 첫 그림에서
    const it = post.items[now], img = it.video ? stage.still ??= Object.assign(new Image(), { onload: () => stage.paint(), src: '/files/' + it.poster }) : media[now]
    if (img.naturalWidth) stage.style.setProperty('--pic', img.tone ??= tone(img))
  }
  stage.style.setProperty('--ar', Math.max(...post.items.map(it => it.h / it.w)))
  stage.append(...arrows)
  const held = view.contains(document.activeElement) && document.activeElement.ariaLabel // 화살표를 누르던 초점을 이어 줌
  view.replaceChildren(
    el('div', { className: 'by' }, el('a', { href: `#/@${post.album}` }, face(post.album), el('span', {}, el('b', { id: 'who', textContent: names(post) }), el('small', { textContent: day(post.taken, { dateStyle: 'long' }) }))),
      el('span', {}, iconButton('trash-2', '지우기', () => erase([post])), markButton(post), iconButton('x', '닫기', () => view.close()))),
    stage,
    el('div', { className: 'under' }, marks,
      el('div', { className: 'buttons' }, one,
        ...(n > 1 ? [el('button', { type: 'button', className: 'soft', textContent: `${n}개 모두`, title: `${n}개 모두 내려받기`, onclick: () => toDevice(post.items) })] : []),
        el('a', { className: 'soft', href: `https://www.instagram.com/p/${post.code}/`, target: '_blank', rel: 'noreferrer', ariaLabel: 'Instagram에서 보기', title: 'Instagram에서 보기' }, icon('external-link')))),
    el('p', { className: 'text', tabIndex: 0, textContent: post.text }))
  if (!view.open) view.showModal()
  paint()
  if (held) [...view.querySelectorAll('button:not([hidden])')].find(b => b.ariaLabel === held)?.focus()
  view.scrollTop = 0
  stage.jump(i)
  stage.firstChild.fit()
  if (play) media[i].play?.()
}
view.addEventListener('keydown', e => { if (e.target.tagName !== 'VIDEO' && /^Arrow(Left|Right)$/.test(e.key)) { e.preventDefault(); step(e.key === 'ArrowRight' ? 1 : -1) } })
view.onclick = e => { if (e.target === view) view.close() } // 바깥을 누르면 닫힘
view.onclose = () => { view.replaceChildren(); if (history.state?.code) history.back() } // 비우면 틀어 둔 영상도 멈춤
addEventListener('popstate', () => {
  if (box.open) box.close()
  const s = history.state, post = s?.code && posts.find(p => p.code === s.code)
  if (post) show(post, Math.min(s.i, post.items.length - 1))
  else if (view.open) view.close()
})

poll()
