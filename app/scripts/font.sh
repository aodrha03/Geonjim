#!/bin/sh
# 제목 글꼴(도현체)을 화면에 나오는 글자만 남겨 web/font.woff2 로 다시 만듦. 제목 글귀를 바꿨을 때 실행
cd "$(dirname "$0")/.." && docker run --rm -i -v "$PWD/web":/web python:3.12-slim sh -c 'pip -q install --root-user-action=ignore fonttools brotli && python -' <<'PY'
import re, subprocess, urllib.request
urllib.request.urlretrieve('https://github.com/google/fonts/raw/main/ofl/dohyeon/DoHyeon-Regular.ttf', '/tmp/full.ttf')
text = ''.join(open(f'/web/{f}', encoding='utf8').read() for f in ('index.html', 'app.js', 'sea.js'))
keep = set(re.findall('[가-힣]', text)) | set('월화수목금토일년') | set(map(chr, range(32, 127)))  # 날짜와 계정 이름에 쓰는 글자
subprocess.run(['pyftsubset', '/tmp/full.ttf', '--text=' + ''.join(sorted(keep)), '--flavor=woff2', '--layout-features=*', '--output-file=/web/font.woff2'], check=True)
print(len(keep), '글자')
PY
