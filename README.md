# Murphy Chat: backend

Serwer czatu Murphy: API, powiadomienia na żywo, pliki, głos i wideo. Uruchamia też stronę z repozytorium `murphy-chat-frontend`.

## Czego potrzebujesz

- VPS z Ubuntu lub Debianem, 2 rdzenie i 4 GB pamięci, z zainstalowanym [Dockerem](https://docs.docker.com/engine/install/ubuntu/)
- jednej subdomeny, np. `chat.themurphybot.com`, z rekordem `A` na IP tego serwera
- konta SMTP do wysyłania kodów przy rejestracji

Otwarte porty:

| Port | Po co |
| --- | --- |
| 80 i 443 TCP | strona |
| 7881 TCP | głos i wideo |
| 50000–50100 UDP | głos i wideo |

W Cloudflare rekord ma mieć szarą chmurkę (DNS only).

## Pierwsze uruchomienie

1. Wrzuć na GitHuba oba repozytoria: `murphy-chat-backend` i `murphy-chat-frontend`.
2. W obu otwórz **Actions** i poczekaj na zielony znaczek. Backend kompiluje się za pierwszym razem długo, nawet ponad godzinę.
3. Na GitHubie w swoim profilu, w zakładce **Packages**, ustaw widoczność **Public** dla `murphy-chat-backend`, `murphy-chat-frontend`, `murphy-chat-voice` i `murphy-chat-premium`. Inaczej serwer ich nie pobierze.
4. Na serwerze:

   ```bash
   git clone https://github.com/TWOJA-NAZWA/murphy-chat-backend.git
   cd murphy-chat-backend/server
   sudo ./setup.sh
   ```

Skrypt zapyta o adres i pocztę, utworzy hasła i uruchomi całość. Jeśli port 80 jest zajęty przez nginx, podpowie, co dalej (`nginx.conf.example`).

Zrób kopię `server/secrets.env` i folderu `server/data`.

## Aktualizacje

| Co | Jak |
| --- | --- |
| Backend | Sam. Serwer co 10 minut sprawdza, czy GitHub zbudował nową wersję. Jeśli nowa nie wstanie, wraca do poprzedniej. |
| Strona | Ręcznie: `sudo ./update.sh web`. Otwarte aplikacje pokażą wtedy „Zainstaluj aktualizację”. |

Wyłączenie automatu: `sudo systemctl disable --now murphy-chat-update.timer`.

Nowe wersje bibliotek proponuje co tydzień Dependabot, w zakładce **Pull requests**.

## Ustawienia

`server/Murphy.toml`, a po zmianie `docker compose restart`. Wszystkie opcje z opisami: [`crates/core/config/Murphy.toml`](crates/core/config/Murphy.toml). Murphy Premium: [`premium/README.md`](premium/README.md).

## Rejestracja

- Nazwa jest sprawdzana podczas pisania. Gdy jest zajęta, serwer podaje do 5 wolnych.
- Kod z e-maila działa 5 minut. Po 3 błędnych próbach konto czeka minutę, potem dłużej.
- Konta niepotwierdzone w ciągu 14 dni są kasowane.

## Skąd ten kod

Zobacz [NOTICE.md](NOTICE.md). Licencja AGPL-3.0: kod tej wersji musi być publicznie dostępny dla jej użytkowników.
