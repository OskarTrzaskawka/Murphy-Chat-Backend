/**
 * Murphy Premium bridge.
 *
 * Connects a Murphy Chat account with a Discord account, asks the Murphy bot
 * whether that person has Premium, and passes the answer on to the chat backend.
 *
 *   browser -> bridge -> Discord (who are you?)
 *                     -> Murphy bot (do they have Premium?)
 *                     -> chat backend (grant it until this date)
 *
 * It also logs people in with Discord. The first time that creates their chat
 * account, and since Discord is then connected, Premium works right away.
 *
 * It runs on the chat's own address, under /premium, so the chat session token
 * never leaves Murphy Chat.
 */
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { createServer } from "node:http";

/** Premium in the chat backend (crates/core/models/src/v0/entitlements.rs) */
export const ENTITLEMENT_KEY = "01M4RAYY7V89HXNNNJNN7003CE";
const STATE_LIFETIME = 10 * 60_000;
const COOKIE = "murphy_premium_state";
/** How long the browser has to pick up its session after Discord */
const HANDOFF_LIFETIME = 10 * 60_000;
/** Attempts kept in memory, so nobody can fill it up */
const MAX_PENDING = 20_000;
/**
 * Access is granted a little at a time and renewed on every sync. If this
 * service stops working, Premium ends by itself instead of staying forever.
 */
const LEASE = 48 * 3_600_000;
const PLAN_RANK = ["personal", "guild_basic", "guild_plus", "supporter"];

const hash = (value) => createHash("sha256").update(value).digest("base64url");
const same = (a, b) => {
  const [x, y] = [Buffer.from(hash(a)), Buffer.from(hash(b))];
  return timingSafeEqual(x, y);
};

class HttpError extends Error {
  constructor(status, type) {
    super(type);
    this.status = status;
    this.type = type;
  }
}

/**
 * Strongest plan that is paid for right now
 * @returns {{ plan: string, expiresAt: number | null } | null}
 */
export function activePlan(entries, discordId, now = Date.now()) {
  return entries
    .filter(
      (entry) =>
        entry.discordUserId === discordId &&
        entry.active &&
        !entry.billingSuspended &&
        (!entry.expiresAt || Date.parse(entry.expiresAt) > now),
    )
    .map((entry) => ({
      plan: entry.planId ?? entry.plan,
      expiresAt: entry.expiresAt ? Date.parse(entry.expiresAt) : null,
    }))
    .filter((entry) => PLAN_RANK.includes(entry.plan))
    .sort(
      (a, b) =>
        PLAN_RANK.indexOf(b.plan) - PLAN_RANK.indexOf(a.plan) ||
        (b.expiresAt ?? Infinity) - (a.expiresAt ?? Infinity),
    )[0] ?? null;
}

export function createBridge({ config, store, fetch = globalThis.fetch, now = Date.now }) {
  /** Link attempts in progress: hashed state -> chat user and browser */
  const pending = new Map();
  /** Finished logins that wait for the browser: hashed code -> session */
  const handoffs = new Map();
  let plans = { at: 0, list: [] };

  async function call(url, options = {}) {
    const response = await fetch(url, {
      signal: AbortSignal.timeout(8_000),
      redirect: "error",
      ...options,
    });
    if (!response.ok) throw new Error(`${new URL(url).pathname}: ${response.status}`);
    return response.status === 204 ? null : response.json();
  }

  /** Ask the chat backend who sent this request */
  async function chatUser(request) {
    const token = request.headers["x-session-token"];
    if (typeof token !== "string" || !token) throw new HttpError(401, "NotAuthenticated");

    const response = await fetch(`${config.chatApi}/users/@me`, {
      headers: { "X-Session-Token": token },
      signal: AbortSignal.timeout(8_000),
      redirect: "error",
    });
    if (response.status === 401 || response.status === 403)
      throw new HttpError(401, "NotAuthenticated");
    if (!response.ok) throw new HttpError(502, "ChatUnavailable");

    const user = await response.json();
    if (!/^[0-9A-HJKMNP-TV-Z]{26}$/.test(user._id) || user.bot)
      throw new HttpError(403, "NotAllowed");
    return user._id;
  }

  /**
   * Tell the chat whose Discord account this is, so that its owner can let
   * people into the team by their id on Discord. Nothing here depends on it.
   */
  async function tellChat(chatId, discordId) {
    try {
      await call(
        `${config.chatApi}/internal/users/${chatId}/discord${discordId ? `/${discordId}` : ""}`,
        {
          method: discordId ? "PUT" : "DELETE",
          headers: { Authorization: `Bearer ${config.chatSecret}` },
        },
      );
    } catch (error) {
      console.error("The chat doesn't know about a Discord account:", error.message);
    }
  }

  async function setAccess(chatId, until, since) {
    await call(
      `${config.chatApi}/internal/users/${chatId}/entitlements/${ENTITLEMENT_KEY}`,
      {
        method: "PUT",
        headers: {
          Authorization: `Bearer ${config.chatSecret}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          expires_at: new Date(until).toISOString(),
          revision: now(),
          since: new Date(since).toISOString(),
        }),
      },
    );
  }

  /** The strongest plan this Discord account pays for, asked from the bot */
  async function paidPlan(discordId) {
    // the owner and others who have Premium for good, see PREMIUM_FOREVER
    if (config.forever?.includes(discordId))
      return { plan: PLAN_RANK.at(-1), expiresAt: null };

    const { entries } = await call(
      `${config.murphyApi}/api/internal/pro/entitlements`,
      {
        method: "POST",
        headers: {
          Authorization: `Bearer ${config.murphySecret}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ scope: "user", ids: [discordId] }),
      },
    );
    return activePlan(entries, discordId, now());
  }

  /** Bring one linked account up to date */
  async function sync(link) {
    const active = await paidPlan(link.discordId);
    const since = active ? (link.since ?? now()) : null;

    if (active)
      await setAccess(
        link.chatId,
        Math.min(active.expiresAt ?? Infinity, now() + LEASE),
        since,
      );
    else if (link.plan) await setAccess(link.chatId, now() - 1_000, link.since ?? now());

    return store.save({
      ...link,
      plan: active?.plan ?? null,
      expiresAt: active?.expiresAt ?? null,
      since,
      syncedAt: now(),
    });
  }

  async function syncAll() {
    let failed = 0;
    for (const link of store.all()) {
      await tellChat(link.chatId, link.discordId);
      try {
        await sync(link);
      } catch (error) {
        failed++;
        console.error("Sync failed:", error.message);
      }
    }
    return failed;
  }

  async function loadPlans() {
    if (now() - plans.at < 10 * 60_000) return plans.list;
    try {
      const data = await call(`${config.murphyApi}/api/premium/plans`);
      plans = {
        at: now(),
        list: data.products
          .filter((product) => product.priceCents > 0)
          .map(({ id, label, priceCents, currency }) => ({ id, label, priceCents, currency })),
      };
    } catch (error) {
      console.error("Plans unavailable:", error.message);
    }
    return plans.list;
  }

  /** Remember who started this and where, and make the address at Discord */
  function begin(response, details, scope) {
    for (const map of [pending, handoffs])
      for (const [key, entry] of map) if (entry.until < now()) map.delete(key);
    if (pending.size >= MAX_PENDING) throw new HttpError(503, "Unavailable");

    const state = randomBytes(32).toString("base64url");
    // ties the attempt to this browser, so a link sent to someone else can't
    // attach their Discord account to the sender's chat account
    const browser = randomBytes(32).toString("base64url");
    pending.set(hash(state), {
      ...details,
      browser: hash(browser),
      until: now() + STATE_LIFETIME,
    });

    response.setHeader(
      "Set-Cookie",
      `${COOKIE}=${browser}; Path=/premium; HttpOnly; SameSite=Lax; Max-Age=${(STATE_LIFETIME + HANDOFF_LIFETIME) / 1000}${config.publicUrl.startsWith("https:") ? "; Secure" : ""}`,
    );

    const url = new URL("https://discord.com/oauth2/authorize");
    url.search = new URLSearchParams({
      client_id: config.discordId,
      response_type: "code",
      redirect_uri: `${config.publicUrl}/premium/callback`,
      scope,
      state,
      prompt: "none",
    }).toString();
    return url.toString();
  }

  /** Whether this is the browser that started the attempt */
  function sameBrowser(request, expected) {
    const cookie = (request.headers.cookie ?? "")
      .split(/;\s*/)
      .find((part) => part.startsWith(`${COOKIE}=`))
      ?.slice(COOKIE.length + 1);
    return Boolean(cookie) && same(hash(cookie), expected);
  }

  async function readJson(request) {
    let text = "";
    for await (const chunk of request) {
      text += chunk;
      if (text.length > 2_000) throw new HttpError(413, "TooLarge");
    }
    try {
      return JSON.parse(text);
    } catch {
      throw new HttpError(400, "InvalidRequest");
    }
  }

  const status = (link) => ({
    linked: link ? { name: link.discordName } : null,
    plan: link?.plan ?? null,
    expiresAt: link?.expiresAt ?? null,
  });

  const routes = {
    "GET /premium/status": async (request) => {
      const chatId = await chatUser(request);
      return { ...status(store.byChat(chatId)), plans: await loadPlans() };
    },

    "POST /premium/link": async (request, response) => {
      const chatId = await chatUser(request);
      return { url: begin(response, { chatId }, "identify") };
    },

    // The browser comes back from Discord with a code and trades it for its
    // session, so the session itself is never in an address or a log
    "POST /premium/session": async (request) => {
      const { code } = await readJson(request);
      const key = hash(String(code ?? ""));
      const handoff = handoffs.get(key);
      handoffs.delete(key);
      if (!handoff || handoff.until < now() || !sameBrowser(request, handoff.browser))
        throw new HttpError(401, "Expired");
      return handoff.login;
    },

    "POST /premium/sync": async (request) => {
      const link = store.byChat(await chatUser(request));
      if (!link) throw new HttpError(404, "NotLinked");
      // a refresh button shouldn't be able to flood the bot
      if (now() - (link.syncedAt ?? 0) < 15_000) return status(link);
      return status(await sync(link));
    },

    "DELETE /premium/link": async (request) => {
      const link = store.byChat(await chatUser(request));
      if (link) {
        if (link.plan) await setAccess(link.chatId, now() - 1_000, link.since ?? now());
        store.remove(link.chatId);
        await tellChat(link.chatId);
      }
      return status(null);
    },
  };

  /** Discord sends the browser back here */
  async function callback(request, url) {
    const key = hash(url.searchParams.get("state") ?? "");
    const attempt = pending.get(key);
    pending.delete(key);

    if (!attempt || attempt.until < now() || !sameBrowser(request, attempt.browser))
      return page("expired", attempt);

    const code = url.searchParams.get("code");
    if (!code) return page("cancelled", attempt);

    const { access_token: token } = await call("https://discord.com/api/v10/oauth2/token", {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        client_id: config.discordId,
        client_secret: config.discordSecret,
        grant_type: "authorization_code",
        code,
        redirect_uri: `${config.publicUrl}/premium/callback`,
      }).toString(),
    });
    const person = await call("https://discord.com/api/v10/users/@me", {
      headers: { Authorization: `Bearer ${token}` },
    });

    if (attempt.login) return finishLogin(attempt, person);

    // one Premium, one chat account
    const other = store.byDiscord(person.id);
    if (other && other.chatId !== attempt.chatId) return page("taken");

    const previous = store.byChat(attempt.chatId);
    const link = connect(attempt.chatId, person);
    await tellChat(attempt.chatId, person.id);

    // access from a previously linked Discord account must not carry over
    if (previous?.plan && previous.discordId !== person.id)
      await setAccess(attempt.chatId, now() - 1_000, now());

    await sync(link).catch((error) => console.error("First sync failed:", error.message));
    return page("linked");
  }

  /** Where to send the browser: the small window, or back to the login screen */
  const page = (result, attempt) =>
    attempt?.login ? `/login/discord#error=${result}` : `/premium/done#${result}`;

  function connect(chatId, person) {
    const previous = store.byChat(chatId);
    return store.save({
      plan: null,
      expiresAt: null,
      since: null,
      syncedAt: null,
      ...(previous?.discordId === person.id ? previous : {}),
      chatId,
      discordId: person.id,
      discordName: person.global_name || person.username,
    });
  }

  /** Log into the chat backend for someone Discord has vouched for */
  async function chatLogin(body) {
    const response = await fetch(`${config.chatApi}/internal/login`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${config.chatSecret}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(8_000),
      redirect: "error",
    });
    const data = await response.json().catch(() => ({}));
    return response.ok ? { login: data } : { error: data.type ?? "Unavailable" };
  }

  async function finishLogin(attempt, person) {
    let link = store.byDiscord(person.id);
    let result = link && (await chatLogin({ account_id: link.chatId, friendly_name: attempt.device }));
    if (result?.error === "UnknownUser") {
      // that chat account was deleted in the meantime
      store.remove(link.chatId);
      link = result = undefined;
    }

    if (!result) {
      if (!person.email || !person.verified) return page("email", attempt);
      result = await chatLogin({
        email: person.email,
        username: person.username,
        display_name: person.global_name ?? undefined,
        friendly_name: attempt.device,
      });
    }

    if (result.error === "InvalidCredentials") return page("exists", attempt);
    if (result.error === "MissingInvite") return page("invite", attempt);
    if (result.error) throw new Error(`Login: ${result.error}`);

    const chatId = link?.chatId ?? result.login.user_id;
    // Premium is there from the first second, but a slow bot must not block logging in
    if (chatId) await tellChat(chatId, person.id);
    if (chatId && result.login.result === "Success")
      await sync(connect(chatId, person)).catch((error) =>
        console.error("Sync at login failed:", error.message),
      );

    const code = randomBytes(32).toString("base64url");
    handoffs.set(hash(code), {
      login: result.login,
      browser: attempt.browser,
      until: now() + HANDOFF_LIFETIME,
    });
    return `/login/discord#${code}`;
  }

  const server = createServer(async (request, response) => {
    const url = new URL(request.url, config.publicUrl);
    response.setHeader("Cache-Control", "no-store");
    response.setHeader("X-Content-Type-Options", "nosniff");
    response.setHeader("Referrer-Policy", "no-referrer");

    const reply = (code, body) => {
      response.writeHead(code, { "Content-Type": "application/json" });
      response.end(JSON.stringify(body));
    };

    try {
      if (request.method === "GET" && url.pathname === "/premium/callback") {
        const attempt = pending.get(hash(url.searchParams.get("state") ?? ""));
        const target = await callback(request, url).catch((error) => {
          console.error("Callback failed:", error.message);
          return page("failed", attempt);
        });
        response.writeHead(303, { Location: config.publicUrl + target });
        return response.end();
      }
      if (request.method === "GET" && url.pathname === "/premium/login") {
        const device = (url.searchParams.get("device") ?? "Murphy Chat").slice(0, 72);
        const target = begin(response, { login: true, device }, "identify email");
        response.writeHead(303, { Location: target });
        return response.end();
      }
      if (request.method === "GET" && url.pathname === "/premium/done") {
        response.writeHead(200, {
          "Content-Type": "text/html; charset=utf-8",
          "Content-Security-Policy": `default-src 'none'; style-src 'sha256-${styleHash}'; script-src 'sha256-${scriptHash}'; base-uri 'none'; frame-ancestors 'none'`,
        });
        return response.end(DONE_PAGE);
      }
      if (request.method === "GET" && url.pathname === "/premium/health") return reply(200, { ok: true, login: true });

      const route = routes[`${request.method} ${url.pathname}`];
      if (!route) throw new HttpError(404, "NotFound");
      reply(200, await route(request, response));
    } catch (error) {
      if (!(error instanceof HttpError)) console.error(error.message);
      reply(error.status ?? 502, { type: error.type ?? "Unavailable" });
    }
  });

  return { server, syncAll };
}

// ---- page shown in the small window after Discord; follows the browser language
const STYLE = `:root{color-scheme:dark}body{margin:0;min-height:100vh;display:grid;place-items:center;background:#0b0709;color:#fff1e8;font:500 17px/1.5 Figtree,"Segoe UI",system-ui,sans-serif;text-align:center}main{padding:24px;max-width:34ch}h1{margin:0 0 8px;font-size:30px;line-height:1.1;letter-spacing:-.025em}p{margin:0;color:#c9b3ad}`;
const SCRIPT = `const T={en:{linked:["Discord is connected","You can close this window and go back to Murphy Chat."],taken:["This Discord account is already in use","It is connected to another Murphy Chat account. Disconnect it there first."],cancelled:["Nothing was connected","You can close this window and try again."],expired:["This attempt has expired","Close this window and start again from Murphy Chat."],failed:["Connecting didn't work","Close this window and try again in a moment."]},pl:{linked:["Discord jest połączony","Możesz zamknąć to okno i wrócić do Murphy Chat."],taken:["To konto Discord jest już używane","Jest połączone z innym kontem Murphy Chat. Najpierw odłącz je tam."],cancelled:["Nic nie zostało połączone","Możesz zamknąć to okno i spróbować ponownie."],expired:["Ta próba wygasła","Zamknij to okno i zacznij ponownie w Murphy Chat."],failed:["Nie udało się połączyć","Zamknij to okno i spróbuj ponownie za chwilę."]}};const l=navigator.language.startsWith("pl")?"pl":"en";const m=T[l][location.hash.slice(1)]||T[l].failed;document.documentElement.lang=l;document.title=m[0];document.querySelector("h1").textContent=m[0];document.querySelector("p").textContent=m[1];`;
const cspHash = (text) => createHash("sha256").update(text).digest("base64");
const styleHash = cspHash(STYLE);
const scriptHash = cspHash(SCRIPT);
const DONE_PAGE = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Murphy Premium</title><style>${STYLE}</style></head><body><main><h1></h1><p></p></main><script>${SCRIPT}</script></body></html>`;
