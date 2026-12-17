#!/usr/bin/env bash
# Aktualizuje backend, gdy na GitHubie jest nowa wersja. Jeśli nowa nie
# wstanie, wraca do poprzedniej.
#
#   bash update.sh       tylko backend (to samo robi automat co 10 minut)
#   bash update.sh web   strona, czyli frontend. Nigdy nie dzieje się samo
set -euo pipefail
cd "$(dirname "$0")"
exec 9>.update.lock
flock -n 9 || exit 0
set -a; source .env; set +a

if [[ ${1:-} == web ]]; then
  page="ghcr.io/$GITHUB_OWNER/murphy-chat-frontend:latest"
  old=$(docker image inspect --format '{{.Id}}' "$page" 2>/dev/null || true)
  if [[ ${BUILD:-github} == local ]]; then bash build.sh web; else docker compose pull web; fi
  docker compose run --rm --no-deps web
  # poprzednia wersja strony nie jest już potrzebna
  [[ -z $old || $old == "$(docker image inspect --format '{{.Id}}' "$page")" ]] || docker image rm "$old" >/dev/null 2>&1 || true
  echo "Strona zaktualizowana."
  exit
fi

services=(api events files proxy cron push voice-events)
image="ghcr.io/$GITHUB_OWNER/murphy-chat-backend:latest"
id() { docker image inspect --format '{{.Id}}' "$image" 2>/dev/null || true; }

# ustawienia serwera z repozytorium (compose.yml, Caddyfile)
git -c safe.directory="*" pull --ff-only --quiet || echo "Nie udało się pobrać zmian z repozytorium, sprawdzam sam obraz."

before=$(id)
if [[ ${BUILD:-github} == local ]]; then
  # buduj tylko wtedy, gdy zmienił się kod backendu
  head=$(git -c safe.directory="*" rev-parse HEAD)
  built=$(cat .built 2>/dev/null || true)
  [[ $head != "$built" ]] || exit 0
  if [[ -z $built ]] || ! git -c safe.directory="*" diff --quiet "$built" "$head" -- ../crates ../premium ../Cargo.toml ../Cargo.lock ../Dockerfile; then
    bash build.sh backend
  fi
  echo "$head" > .built
else
  docker compose pull --quiet api
fi
# Murphy Premium i logowanie Discordem. Bez zmian nic nie robi
[[ ${COMPOSE_PROFILES:-} != *premium* ]] || docker compose up -d --no-deps premium

# caddy czyta swoje ustawienia tylko przy starcie
caddy() {
  mkdir -p downloads
  if [[ ! -f .caddy-started || Caddyfile -nt .caddy-started || compose.yml -nt .caddy-started ]]; then
    docker compose up -d --no-deps --force-recreate caddy
    touch .caddy-started
  fi
}

after=$(id)
[[ $before != "$after" ]] || { caddy; exit 0; }

if [[ -n $before && $after == "$(cat .update-bad 2>/dev/null || true)" ]]; then
  docker tag "$before" "$image" # ta wersja już raz nie wstała
  exit 0
fi

echo "Nowa wersja: $after"
docker compose up -d --no-deps "${services[@]}"
caddy

for _ in $(seq 45); do
  sleep 4
  if docker compose exec -T caddy wget -qO- http://api:14702/ >/dev/null 2>&1; then
    rm -f .update-bad
    # tylko poprzednia wersja czatu, reszta Dockera nie jest nasza
    [[ -z $before ]] || docker image rm "$before" >/dev/null 2>&1 || true
    echo "Zaktualizowano."
    exit 0
  fi
done

echo "Nowa wersja nie odpowiada." >&2
docker compose logs --tail 40 api >&2 || true
if [[ -n $before ]]; then
  echo "$after" > .update-bad
  docker tag "$before" "$image"
  docker compose up -d --no-deps "${services[@]}"
  echo "Wrócono do poprzedniej wersji." >&2
fi
exit 1
