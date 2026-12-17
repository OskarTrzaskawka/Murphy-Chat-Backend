#!/usr/bin/env bash
# Buduje obrazy na tym serwerze, zamiast pobierać gotowe z GitHuba.
# Włącza to BUILD=local w .env (setup.sh sam to wpisze, gdy GitHub nie ma
# gotowych obrazów).
#
#   bash build.sh backend   API i reszta usług, Premium, głos
#   bash build.sh web       strona
set -euo pipefail
cd "$(dirname "$0")"
set -a; source .env; set +a
images="ghcr.io/$GITHUB_OWNER"
builder=murphy-chat

# Kompilacja dostaje najwyżej 2,5 rdzenia i najniższy priorytet, żeby inne
# rzeczy na tym serwerze działały normalnie
docker buildx inspect "$builder" >/dev/null 2>&1 || docker buildx create --name "$builder" \
  --driver docker-container \
  --driver-opt cpu-period=100000,cpu-quota=250000,cpu-shares=128,memory=8g >/dev/null

build() { # build nazwa folder
  docker buildx build --builder "$builder" --load --progress plain --tag "$images/murphy-chat-$1:latest" "$2"
}

case ${1:-} in
  backend)
    build backend ..
    build premium ../premium
    docker pull --quiet ghcr.io/stoatchat/livekit-server:v1.9.14
    docker tag ghcr.io/stoatchat/livekit-server:v1.9.14 "$images/murphy-chat-voice:latest"
    ;;
  web)
    if [[ -d frontend/.git ]]; then
      git -C frontend -c safe.directory="*" pull --ff-only --quiet
    else
      git clone --depth 1 "${FRONTEND_REPO:?brak FRONTEND_REPO w .env}" frontend
    fi
    build frontend frontend
    ;;
  *) echo "Podaj: backend albo web"; exit 1 ;;
esac

docker buildx prune --builder "$builder" --force --max-used-space 12gb >/dev/null 2>&1 || true
# następne budowanie samo go włączy, do tego czasu nie zajmuje pamięci
docker buildx stop "$builder" >/dev/null 2>&1 || true
