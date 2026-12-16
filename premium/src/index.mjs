import { createBridge } from "./bridge.mjs";
import { createStore } from "./store.mjs";

const need = (name, minimum = 1) => {
  const value = process.env[name]?.trim() ?? "";
  if (value.length < minimum) {
    console.error(
      minimum > 1
        ? `${name} must have at least ${minimum} characters.`
        : `${name} is missing.`,
    );
    process.exit(1);
  }
  return value.replace(/\/$/, "");
};

const { server, syncAll } = createBridge({
  store: createStore(process.env.DATABASE_PATH || "/data/links.db"),
  config: {
    publicUrl: need("PUBLIC_URL"),
    chatApi: need("CHAT_API_URL"),
    chatSecret: need("CHAT_ENTITLEMENT_SECRET", 32),
    murphyApi: need("MURPHY_API_URL"),
    murphySecret: need("PRO_SERVICE_API_KEY", 32),
    discordId: need("DISCORD_CLIENT_ID"),
    discordSecret: need("DISCORD_CLIENT_SECRET"),
    // Discord ids with Premium for good, separated by commas
    forever: (process.env.PREMIUM_FOREVER ?? "").split(/[\s,]+/).filter(Boolean),
  },
});

const port = Number(process.env.PORT || 14710);
server.listen(port, () => console.info(`Premium bridge on port ${port}`));

const run = () => syncAll().catch((error) => console.error(error.message));
run();
const timer = setInterval(run, 30 * 60_000);

for (const signal of ["SIGINT", "SIGTERM"])
  process.on(signal, () => {
    clearInterval(timer);
    server.close(() => process.exit(0));
  });
