// 여러 파일이 함께 쓰는 짧은 도구
export const $ = id => document.getElementById(id)
export const el = (tag, props = {}, ...kids) => { const n = Object.assign(document.createElement(tag), props); n.append(...kids); return n }
export const icon = name => {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  s.setAttribute('aria-hidden', 'true')
  s.innerHTML = `<use href="#i-${name}"/>`
  return s
}
