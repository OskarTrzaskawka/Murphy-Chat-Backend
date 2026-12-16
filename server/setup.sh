#!/usr/bin/env bash
# Przygotowuje serwer Murphy Chat. Można uruchomić ponownie: istniejących
# haseł i ustawień nie rusza.
set -euo pipefail
cd "$(dirname "$0")"

say() { printf '\n\033[1;31m●\033[0m %s\n' "$1"; }
ask() { # ask ZMIENNA "pytanie" [domyślna]
  local answer
  read -rp "  $2${3:+ [$3]}: " answer || true
  printf -v "$1" '%s' "${answer:-${3:-}}"
}
random() { openssl rand -hex "$1"; }

for tool in docker openssl git curl; do
  command -v "$tool" >/dev/null || { echo "Brakuje programu: $tool"; exit 1; }
done
docker compose version >/dev/null 2>&1 || { echo "Brakuje wtyczki docker compose"; exit 1; }
umask 077

if [[ ! -f .env ]]; then
  say "Podstawy"
  ask DOMAIN "Adres czatu" "${1:-chat.themurphybot.com}"
  origin=$(git config --get remote.origin.url 2>/dev/null || true)
  owner=$(sed -nE 's#.*github\.com[:/]([^/]+)/.*#\1#p' <<<"$origin")
  ask GITHUB_OWNER "Twoja nazwa na GitHubie" "$owner"
  [[ -n $GITHUB_OWNER ]] || { echo "Bez nazwy z GitHuba nie wiem, skąd pobrać obrazy."; exit 1; }

  if ss -ltn 2>/dev/null | grep -qE ':(80|443) '; then
    say "Port 80 lub 443 jest już zajęty (np. przez nginx)."
    echo "  Czat będzie słuchał na 127.0.0.1:8880. Dodaj do nginx plik nginx.conf.example."
    SITE_ADDRESS=":80" HTTP_PORT="127.0.0.1:8880" HTTPS_PORT="127.0.0.1:8443"
  else
    SITE_ADDRESS="$DOMAIN" HTTP_PORT="80" HTTPS_PORT="443"
  fi
  ask GIFBOX_API_KEY "Klucz Gifbox do GIF-ów (Enter = bez GIF-ów)"

  cat > .env <<EOF
DOMAIN=$DOMAIN
GITHUB_OWNER=${GITHUB_OWNER,,}
SITE_ADDRESS=$SITE_ADDRESS
HTTP_PORT=$HTTP_PORT
HTTPS_PORT=$HTTPS_PORT
GIFBOX_API_KEY=$GIFBOX_API_KEY
# Pamięć podręczna bazy w GB
DATABASE_CACHE_GB=0.5
RABBIT_USER=murphy
RABBIT_PASSWORD=$(random 24)
STORAGE_USER=murphy
STORAGE_PASSWORD=$(random 24)
EOF
fi
set -a; source .env; set +a

if [[ ! -f secrets.env ]]; then
  say "Tworzę hasła i klucze (secrets.env). Zrób kopię tego pliku: bez niego nie odczytasz wysłanych plików."
  key=$(mktemp)
  openssl ecparam -name prime256v1 -genkey -noout -out "$key"
  vapid_private=$(base64 < "$key" | tr -d '\n=' | tr '/+' '_-')
  vapid_public=$(openssl ec -in "$key" -outform DER 2>/dev/null | tail -c 65 | base64 | tr -d '\n=' | tr '/+' '_-')
  rm -f "$key"
  entitlements=$(random 32)
  cat > secrets.env <<EOF
MURPHY__PUSHD__VAPID__PRIVATE_KEY=$vapid_private
MURPHY__PUSHD__VAPID__PUBLIC_KEY=$vapid_public
MURPHY__FILES__ENCRYPTION_KEY=$(openssl rand -base64 32)
MURPHY__FILES__S3__ACCESS_KEY_ID=$STORAGE_USER
MURPHY__FILES__S3__SECRET_ACCESS_KEY=$STORAGE_PASSWORD
MURPHY__RABBIT__USERNAME=$RABBIT_USER
MURPHY__RABBIT__PASSWORD=$RABBIT_PASSWORD
MURPHY__API__LIVEKIT__NODES__WORLDWIDE__KEY=$(random 6)
MURPHY__API__LIVEKIT__NODES__WORLDWIDE__SECRET=$(random 24)
EOF
  cat > premium.env <<EOF
# Uzupełnij, jeśli chcesz włączyć Murphy Premium. Opis: ../premium/README.md
PUBLIC_URL=https://$DOMAIN
CHAT_API_URL=http://api:14702
CHAT_ENTITLEMENT_SECRET=$entitlements
MURPHY_API_URL=https://api.themurphybot.com
PRO_SERVICE_API_KEY=
DISCORD_CLIENT_ID=
DISCORD_CLIENT_SECRET=
EOF
fi

if [[ ! -f Murphy.toml ]]; then
  say "Poczta. Potrzebna do kodów przy rejestracji i do zmiany hasła."
  echo "  Bez niej konta działają od razu, bez potwierdzania adresu."
  ask SMTP_HOST "Serwer SMTP (Enter = bez poczty)"
  SMTP_PORT=587 SMTP_USER= SMTP_PASSWORD= SMTP_FROM="noreply@$DOMAIN"
  if [[ -n $SMTP_HOST ]]; then
    ask SMTP_PORT "Port" 587
    ask SMTP_USER "Login"
    read -rsp "  Hasło: " SMTP_PASSWORD; echo
    ask SMTP_FROM "Adres nadawcy" "$SMTP_USER"
    printf "MURPHY__API__SMTP__PASSWORD='%s'\n" "$SMTP_PASSWORD" >> secrets.env
  fi
  starttls=false; [[ $SMTP_PORT == 587 ]] && starttls=true

  cat > Murphy.toml <<EOF
# Ustawienia backendu. Wszystkie możliwe: ../crates/core/config/Murphy.toml
# Po zmianie: docker compose restart
production = true

[hosts]
app = "https://$DOMAIN"
api = "https://$DOMAIN/api"
events = "wss://$DOMAIN/ws"
autumn = "https://$DOMAIN/files"
january = "https://$DOMAIN/proxy"

[hosts.livekit]
worldwide = "wss://$DOMAIN/livekit"

[api.registration]
# true = konto może założyć tylko osoba z zaproszeniem
invite_only = false

[api.smtp]
host = "$SMTP_HOST"
port = $SMTP_PORT
username = "$SMTP_USER"
from_address = "Murphy Chat <$SMTP_FROM>"
use_starttls = $starttls

[api.livekit.nodes.worldwide]
url = "http://voice:7880"
lat = 0.0
lon = 0.0

[api.entitlements.issuers]
murphy = ["$(sed -n 's/^CHAT_ENTITLEMENT_SECRET=//p' premium.env)"]

[files.s3]
endpoint = "http://storage:9000"
region = "minio"
default_bucket = "murphy-uploads"

[features.limits.new_user]
video_resolution = [1920, 1080]
video_aspect_ratio = [0.3, 10]

[features.limits.default]
video_resolution = [1920, 1080]
video_aspect_ratio = [0.3, 10]
EOF
fi

if [[ ! -f livekit.yml ]]; then
  key=$(sed -n 's/^MURPHY__API__LIVEKIT__NODES__WORLDWIDE__KEY=//p' secrets.env)
  secret=$(sed -n 's/^MURPHY__API__LIVEKIT__NODES__WORLDWIDE__SECRET=//p' secrets.env)
  cat > livekit.yml <<EOF
rtc:
  use_external_ip: true
  port_range_start: 50000
  port_range_end: 50100
  tcp_port: 7881
redis:
  address: redis:6379
turn:
  enabled: false
keys:
  $key: $secret
webhook:
  api_key: $key
  urls:
    - "http://voice-events:8500/worldwide"
EOF
fi
# kontenery działają jako inni użytkownicy i muszą móc to przeczytać
chmod 644 Murphy.toml livekit.yml Caddyfile

say "Pobieram i uruchamiam"
docker compose pull
docker compose up -d

if command -v systemctl >/dev/null && [[ $EUID -eq 0 ]]; then
  cat > /etc/systemd/system/murphy-chat-update.service <<EOF
[Unit]
Description=Murphy Chat: aktualizacja backendu
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=$PWD/update.sh
EOF
  cat > /etc/systemd/system/murphy-chat-update.timer <<EOF
[Unit]
Description=Murphy Chat: szukaj nowej wersji backendu
[Timer]
OnBootSec=5min
OnUnitActiveSec=10min
[Install]
WantedBy=timers.target
EOF
  systemctl daemon-reload
  systemctl enable --now murphy-chat-update.timer
  say "Backend będzie się sam aktualizował (sprawdza co 10 minut)."
else
  say "Automatyczne aktualizacje włączysz, uruchamiając ten skrypt przez sudo."
fi

say "Gotowe: https://$DOMAIN"
echo "  Podgląd działania: docker compose ps"
echo "  Logi:              docker compose logs -f api"
