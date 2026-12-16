import assert from "node:assert/strict";
import { once } from "node:events";
import { test } from "node:test";

import { activePlan, createBridge } from "../src/bridge.mjs";
import { createStore } from "../src/store.mjs";

const KUBA = "01JZZZZZZZZZZZZZZZZZZZZZZA";
const OLA = "01JZZZZZZZZZZZZZZZZZZZZZZB";
const DISCORD = "123456789012345678";
const DAY = 86_400_000;

async function setup(options = {}) {
  const world = {
    clock: Date.parse("2026-12-16T12:00:00Z"),
    entries: [],
    person: { id: DISCORD, username: "kuba", global_name: "Kuba" },
    grants: [],
    botDown: false,
    ...options,
  };
  const sessions = { "token-kuba": KUBA, "token-ola": OLA };
  const json = (body, status = 200) =>
    new Response(status === 204 ? null : JSON.stringify(body), { status });

  async function fetch(url, init = {}) {
    const { pathname, host } = new URL(url);
    const auth = init.headers?.Authorization;
    if (host === "chat" && pathname === "/users/@me") {
      const id = sessions[init.headers["X-Session-Token"]];
      return id ? json({ _id: id }) : json({}, 401);
    }
    if (host === "chat" && pathname.startsWith("/internal/users/")) {
      assert.equal(auth, "Bearer chat-secret");
      world.grants.push({ user: pathname.split("/")[3], ...JSON.parse(init.body) });
      return json({});
    }
    if (host === "murphy" && pathname === "/api/internal/pro/entitlements") {
      assert.equal(auth, "Bearer murphy-secret");
      return world.botDown ? json({}, 503) : json({ entries: world.entries });
    }
    if (host === "murphy") return json({ products: [{ id: "free", label: "Free", priceCents: 0, currency: "USD" }, { id: "personal", label: "Personal", priceCents: 200, currency: "USD" }] });
    if (pathname.endsWith("/oauth2/token")) return json({ access_token: "discord-token" });
    if (pathname.endsWith("/users/@me")) return json(world.person);
    throw new Error("unexpected " + url);
  }

  const store = createStore(":memory:");
  const bridge = createBridge({
    store,
    fetch,
    now: () => world.clock,
    config: { publicUrl: "http://localhost", chatApi: "http://chat", chatSecret: "chat-secret", murphyApi: "http://murphy", murphySecret: "murphy-secret", discordId: "1", discordSecret: "2" },
  });
  bridge.server.listen(0, "127.0.0.1");
  await once(bridge.server, "listening");
  const base = `http://127.0.0.1:${bridge.server.address().port}`;

  const request = (method, path, token = "token-kuba", headers = {}) =>
    globalThis.fetch(base + path, { method, redirect: "manual", headers: { "X-Session-Token": token, ...headers } });

  /** Go through the whole Discord round trip */
  async function link(token = "token-kuba", { cookie } = {}) {
    const started = await request("POST", "/premium/link", token);
    const { url } = await started.json();
    const state = new URL(url).searchParams.get("state");
    const back = await request("GET", `/premium/callback?code=abc&state=${state}`, token, {
      cookie: cookie ?? started.headers.get("set-cookie").split(";")[0],
    });
    return { result: back.headers.get("location").split("#")[1], state, started, url };
  }

  return { world, store, request, link, ...bridge, stop: () => (bridge.server.close(), store.close()) };
}

const entry = (world, extra = {}) => ({ discordUserId: DISCORD, planId: "personal", active: true, expiresAt: new Date(world.clock + 30 * DAY).toISOString(), ...extra });

test("links Discord and grants Premium for a limited time", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  const { result, url } = await t.link();
  assert.equal(result, "linked");
  assert.equal(new URL(url).searchParams.get("scope"), "identify");

  assert.equal(t.world.grants.length, 1);
  assert.equal(t.world.grants[0].user, KUBA);
  assert.equal(Date.parse(t.world.grants[0].expires_at), t.world.clock + 2 * DAY);

  const status = await (await t.request("GET", "/premium/status")).json();
  assert.deepEqual(status.linked, { name: "Kuba" });
  assert.equal(status.plan, "personal");
  assert.deepEqual(status.plans.map((plan) => plan.id), ["personal"]);
  t.stop();
});

test("never grants longer than the plan lasts", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world, { expiresAt: new Date(t.world.clock + 3_600_000).toISOString() })];
  await t.link();
  assert.equal(Date.parse(t.world.grants[0].expires_at), t.world.clock + 3_600_000);
  t.stop();
});

test("a link opened in another browser is refused", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  const { result } = await t.link("token-kuba", { cookie: "murphy_premium_state=someone-else" });
  assert.equal(result, "expired");
  assert.equal(t.store.all().length, 0);
  assert.equal(t.world.grants.length, 0);
  t.stop();
});

test("an attempt works once and expires", async () => {
  const t = await setup();
  const { state, started } = await t.link();
  const cookie = started.headers.get("set-cookie").split(";")[0];
  const again = await t.request("GET", `/premium/callback?code=abc&state=${state}`, "token-kuba", { cookie });
  assert.match(again.headers.get("location"), /#expired$/);

  const late = await t.request("POST", "/premium/link");
  const lateState = new URL((await late.json()).url).searchParams.get("state");
  t.world.clock += 11 * 60_000;
  const back = await t.request("GET", `/premium/callback?code=abc&state=${lateState}`, "token-kuba", { cookie: late.headers.get("set-cookie").split(";")[0] });
  assert.match(back.headers.get("location"), /#expired$/);
  t.stop();
});

test("one Discord account serves one chat account", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  assert.equal((await t.link("token-kuba")).result, "linked");
  assert.equal((await t.link("token-ola")).result, "taken");
  assert.equal(t.world.grants.some((grant) => grant.user === OLA), false);
  t.stop();
});

test("Premium ends when the plan ends", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  await t.link();
  t.world.entries = [];
  t.world.clock += 60_000;
  assert.equal(await t.syncAll(), 0);
  assert.ok(Date.parse(t.world.grants.at(-1).expires_at) < t.world.clock);
  assert.equal(t.store.byChat(KUBA).plan, null);
  t.stop();
});

test("a bot outage doesn't take Premium away early", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  await t.link();
  t.world.botDown = true;
  t.world.clock += 60_000;
  assert.equal(await t.syncAll(), 1);
  assert.equal(t.world.grants.length, 1);
  assert.equal(t.store.byChat(KUBA).plan, "personal");
  t.stop();
});

test("disconnecting takes Premium away", async () => {
  const t = await setup();
  t.world.entries = [entry(t.world)];
  await t.link();
  t.world.clock += 1_000;
  const response = await t.request("DELETE", "/premium/link");
  assert.equal((await response.json()).linked, null);
  assert.ok(Date.parse(t.world.grants.at(-1).expires_at) < t.world.clock);
  assert.equal(t.store.all().length, 0);
  t.stop();
});

test("requests without a valid session are refused", async () => {
  const t = await setup();
  for (const [method, path] of [["GET", "/premium/status"], ["POST", "/premium/link"], ["POST", "/premium/sync"], ["DELETE", "/premium/link"]])
    assert.equal((await t.request(method, path, "wrong")).status, 401);
  t.stop();
});

test("picks the strongest paid plan and ignores the rest", () => {
  const now = 1_000;
  const base = { discordUserId: DISCORD, active: true, expiresAt: null };
  assert.equal(activePlan([{ ...base, planId: "personal" }, { ...base, planId: "guild_plus" }], DISCORD, now).plan, "guild_plus");
  for (const bad of [{ active: false }, { billingSuspended: true }, { expiresAt: "1970-01-01T00:00:00Z" }, { discordUserId: "999" }, { planId: "free" }])
    assert.equal(activePlan([{ ...base, planId: "personal", ...bad }], DISCORD, now), null);
});
