# Most Murphy Premium

Łączy konto Murphy Chat z kontem Discord. Jeśli ktoś ma Premium w bocie Murphy, dostaje je też w czacie.

Działa to na dwa sposoby: „Kontynuuj przez Discorda” na ekranie logowania (pierwszy raz zakłada też konto) albo „Połącz z Discordem” w ustawieniach.

1. Klikasz jeden z tych przycisków.
2. Most pyta Discorda, kim jesteś, a bota Murphy, jaki masz plan.
3. Backend czatu dostaje uprawnienie z datą ważności. Most odnawia je co 30 minut, najwyżej na 48 godzin naprzód, więc po końcu planu albo awarii mostu Premium samo wygasa.

Most nie widzi haseł ani wiadomości. Przechowuje tylko: ID konta czatu, ID i nazwę z Discorda oraz plan.

## Uruchomienie

1. **Bot:** skopiuj `forMurphyBot/proEntitlementsRoutes.ts` do `src/api/routes/`, wywołaj `registerProEntitlementsRoutes(fastify)` tam, gdzie rejestrujesz pozostałe trasy, i ustaw `PRO_SERVICE_API_KEY` (minimum 32 znaki). Bez tej trasy most nie dowie się, kto ma Premium.
2. **Discord:** w aplikacji bota dodaj adres przekierowania `https://chat.themurphybot.com/premium/callback`.
3. **Most:** `setup.sh` pyta o Client ID, Client Secret i `PRO_SERVICE_API_KEY`. Później możesz je wpisać w `server/premium.env`, dodać `COMPOSE_PROFILES=premium` do `server/.env` i uruchomić `docker compose up -d`.

Kto ma już konto w czacie na ten sam e-mail, loguje się hasłem i łączy Discorda w ustawieniach. Dzięki temu nikt nie przejmie cudzego konta.

## Testy

```bash
npm test
```
