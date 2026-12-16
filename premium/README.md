# Most Murphy Premium

Łączy konto Murphy Chat z kontem Discord. Jeśli ktoś ma Premium w bocie Murphy, dostaje je też w czacie.

1. W ustawieniach czatu klikasz „Połącz z Discordem”.
2. Most pyta Discorda, kim jesteś, a bota Murphy, jaki masz plan.
3. Backend czatu dostaje uprawnienie z datą ważności. Most odnawia je co 30 minut, najwyżej na 48 godzin naprzód, więc po końcu planu albo awarii mostu Premium samo wygasa.

Most nie widzi haseł ani wiadomości. Przechowuje tylko: ID konta czatu, ID i nazwę z Discorda oraz plan.

## Uruchomienie

1. **Bot:** skopiuj `forMurphyBot/proEntitlementsRoutes.ts` do `src/api/routes/`, wywołaj `registerProEntitlementsRoutes(fastify)` tam, gdzie rejestrujesz pozostałe trasy, i ustaw `PRO_SERVICE_API_KEY` (minimum 32 znaki). Bez tej trasy most nie dowie się, kto ma Premium.
2. **Discord:** w aplikacji bota dodaj adres przekierowania `https://chat.themurphybot.com/premium/callback`.
3. **Most:** uzupełnij plik `server/premium.env`. Sekret `CHAT_ENTITLEMENT_SECRET` jest już wpisany po obu stronach przez `setup.sh`.
4. Uruchom w folderze `server`:

   ```bash
   docker compose --profile premium up -d
   ```

## Testy

```bash
npm test
```
