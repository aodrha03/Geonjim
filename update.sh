#!/bin/sh
# 건짐 업데이트 (리눅스 · 맥). 새 버전을 받아 프로그램 파일만 바꾸고 다시 빌드해요.
#   sh update.sh            가장 새 버전으로
#   sh update.sh 0.2.0      그 버전으로 (예전 버전으로 되돌릴 때도)
# 건드리지 않는 것: downloads/ (받은 사진 · 구독 · 앨범 · 기록) · data/ (로그인 값) · .env
# 바꾸기 전의 프로그램 파일은 .update-backup/ 에 남겨요. 새 버전이 빌드되지 않으면 그 파일로 되돌리고, 돌고 있던 건짐은 그대로 둬요.
set -eu

die() { echo "$*" >&2; exit 1; }
version() { sed -n 's/^version = "\([^"]*\)".*/\1/p' "$1/app/Cargo.toml" | head -n 1; }
ours() { [ -f "$1/docker-compose.yml" ] && [ -f "$1/app/Dockerfile" ] && grep -q '^name = "geonjim"' "$1/app/Cargo.toml" 2>/dev/null; }
mine() { case "$1" in downloads|data|.env|.git|.update-backup) return 0 ;; esac; return 1; } # 받은 묶음에 있어도 건너뛸 이름

restore() { # .update-backup/ 에 남긴 예전 파일을 제자리에
  for f in .update-backup/* .update-backup/.[!.]*; do
    [ ! -e "$f" ] || cp -R "$f" . || echo "되돌리지 못한 파일: ${f##*/}. .update-backup/ 에서 직접 옮겨 주세요." >&2
  done
}

main() {
  base=${GEONJIM_UPDATE_BASE:-https://github.com/aodrha03/Geonjim} # 시험할 때만 바꿈
  api=${GEONJIM_UPDATE_BASE:-https://api.github.com/repos/aodrha03/Geonjim}
  ver=${1:-}
  case "$ver" in -*) echo "sh update.sh [버전]"; return 0 ;; esac

  # 'curl … | sh' 로 돌 때는 $0 이 셸 이름이라 지금 있는 폴더에서
  case "${0##*/}" in update.sh) cd "$(dirname "$0")" ;; esac
  ours . || die "건짐 폴더가 아니에요. docker-compose.yml 이 있는 폴더에서 실행해 주세요."
  [ ! -e .git ] || die "git 으로 받은 폴더예요. git pull && docker compose up -d --build 로 올려 주세요."
  for c in curl tar docker; do command -v "$c" >/dev/null 2>&1 || die "$c 이(가) 필요해요."; done
  docker compose version >/dev/null 2>&1 || die "docker compose 가 필요해요."

  cur=$(version .)
  if [ -z "$ver" ]; then # 맨 위의 릴리스. /releases/latest 는 Pre-release 를 빼고 보여 줘서 쓰지 않음
    list=$(curl -fsSL "$api/releases?per_page=1") || die "새 버전을 확인하지 못했어요. 인터넷 연결을 확인해 주세요."
    ver=$(printf '%s' "$list" | tr ',' '\n' | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
    [ -n "$ver" ] || die "아직 올라온 릴리스가 없어요."
    # 지금 것이 릴리스보다 새것이면 내려가지 않음
    [ "$(printf '%s\n' "$cur" "${ver#v}" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)" != "$cur" ] || { echo "이미 가장 새 버전($cur)이에요."; return 0; }
  fi
  case "$ver" in *[!0-9A-Za-z._-]*) die "버전 이름이 이상해요: $ver" ;; esac
  [ "${ver#v}" != "$cur" ] || { echo "이미 $cur 이에요."; return 0; }

  tmp=$(mktemp -d) || die "임시 폴더를 만들지 못했어요."
  trap 'rm -rf "$tmp"' EXIT
  echo "받는 중: $ver"
  curl -fsSL -o "$tmp/src.tgz" "$base/archive/refs/tags/$ver.tar.gz" && [ -s "$tmp/src.tgz" ] || die "받지 못했어요. 버전 이름과 인터넷 연결을 확인해 주세요."
  mkdir "$tmp/x"
  tar -xzf "$tmp/src.tgz" -C "$tmp/x" || die "압축을 풀지 못했어요."
  src=$(find "$tmp/x" -mindepth 1 -maxdepth 1 -type d | head -n 1)
  [ -n "$src" ] && ours "$src" || die "받은 파일이 건짐이 아니에요. 아무것도 바꾸지 않았어요."
  got=$(version "$src")
  [ "$got" = "${ver#v}" ] || die "받은 파일의 버전($got)이 $ver 과 달라요. 아무것도 바꾸지 않았어요." # 태그가 엉뚱한 커밋에 붙었을 때

  rm -rf .update-backup
  mkdir .update-backup
  for f in "$src"/* "$src"/.[!.]*; do
    n=${f##*/}
    [ -e "$f" ] && ! mine "$n" && [ -e "$n" ] || continue
    cp -R "$n" .update-backup/ || die "예전 파일을 남겨 두지 못해 그만둬요. 남은 용량과 권한을 확인해 주세요. 아무것도 바꾸지 않았어요."
  done
  for f in "$src"/* "$src"/.[!.]*; do
    [ -e "$f" ] && ! mine "${f##*/}" || continue
    cp -R "$f" . || { restore; die "새 파일을 넣지 못해 예전 파일로 되돌렸어요. 남은 용량과 권한을 확인해 주세요."; }
  done

  echo "빌드하는 중 (몇 분 걸려요)"
  docker compose build || { restore; die "새 버전을 빌드하지 못해 예전 파일($cur)로 되돌렸어요. 건짐은 그대로 돌고 있어요."; }
  docker compose up -d
  echo "끝났어요: $cur → $ver. 브라우저에서 새로 고쳐 주세요. 예전 프로그램 파일은 .update-backup/ 에 있어요."
}

main "$@"; exit # 한 줄에: 이 파일이 새 버전으로 바뀐 뒤에는 더 읽지 않게
