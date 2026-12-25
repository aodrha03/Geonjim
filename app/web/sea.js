// 건짐다운 것들: 물가의 해와 달, 건져 올리는 사진, 찌에 걸리는 것들, 산신령(금도끼 은도끼)
import { $, el, icon } from './dom.js'

/// 해와 달: 진짜 시각에 맞춰 뜨고 짐 (낮 6시~18시는 해, 밤은 달)
export function sky() {
  const now = new Date(), h = now.getHours() + now.getMinutes() / 60, day = h >= 6 && h < 18
  $('sun').className = day ? '' : 'moon'
  $('sun').style.setProperty('--up', Math.sin(Math.PI * ((h + (day ? 18 : 6)) % 24) / 12).toFixed(2))
}

let sinking
/// 물에서 하나 건져 올림. onclick 이 있으면 눌러 볼 수 있음
export function rise(thing, label, onclick) {
  clearTimeout(sinking)
  const it = onclick ? el('button', { type: 'button', className: 'up', ariaLabel: label, onclick }, thing) : el('span', { className: 'up' }, thing)
  $('catch').replaceChildren(it, el('i', { className: 'ring' }))
  sinking = setTimeout(() => {
    it.classList.add('down')
    sinking = setTimeout(() => $('catch').replaceChildren(), 500)
  }, onclick ? 5000 : 3500)
}

const junk = { boot: '장화가 걸렸어요. 다시 놓아줄게요.', bottle: '유리병 편지예요. “오늘도 좋은 사진 건지세요.”', fish: '월척이에요! 사진은 아니지만요.' }
/// 사진 말고 다른 것이 걸림. 걸린 말을 돌려줌
export function odd(name = Object.keys(junk)[Math.floor(Math.random() * 3)]) {
  rise(icon(name))
  return junk[name]
}

// ── 금도끼 은도끼: 로고를 다섯 번 잇달아 누르면 사진이 물에 빠지고 산신령이 나타남 ──
const logo = $('logo'), spirit = $('spirit')
const gold = on => { logo.classList.toggle('gold', on); on ? localStorage.setItem('gold', 1) : localStorage.removeItem('gold') }
logo.classList.toggle('gold', !!localStorage.getItem('gold'))
function ask(holding, words, ...answers) {
  spirit.dataset.has = holding
  $('word').textContent = words
  $('answer').replaceChildren(...answers.map(([text, onclick], i) => el('button', { type: 'button', className: i === answers.length - 1 ? 'go' : 'soft', textContent: text, onclick })))
}
const bye = () => spirit.close()
const greedy = () => { gold(false); ask('', '욕심이 많구나. 금사진은 줄 수 없다.', ['잘못했어요', bye]) }
const honest = () => { gold(true); ask('all', '정직하구나. 셋 다 가져가거라.', ['고맙습니다', bye]) }
export function sink() {
  logo.classList.add('lost')
  setTimeout(() => {
    ask('gold', '이 금사진이 네 사진이냐?', ['네', greedy], ['아니요', () =>
      ask('silver', '그럼 이 은사진이 네 사진이냐?', ['네', greedy], ['아니요', honest])])
    spirit.showModal()
  }, 750)
}
spirit.onclose = () => logo.classList.remove('lost')
let taps = 0, last = 0
logo.addEventListener('click', () => {
  taps = Date.now() - last < 700 ? taps + 1 : 1
  last = Date.now()
  if (taps === 5) sink()
})
