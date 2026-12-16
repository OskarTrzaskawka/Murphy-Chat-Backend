import { DatabaseSync } from "node:sqlite";

/**
 * Which chat account belongs to which Discord account
 * @param {string} path File, or ":memory:"
 */
export function createStore(path) {
  const db = new DatabaseSync(path);
  db.exec(`
    PRAGMA journal_mode = WAL;
    CREATE TABLE IF NOT EXISTS links (
      chatId TEXT PRIMARY KEY,
      discordId TEXT NOT NULL UNIQUE,
      discordName TEXT NOT NULL,
      plan TEXT,
      expiresAt INTEGER,
      since INTEGER,
      syncedAt INTEGER
    ) STRICT;
  `);

  const byChat = db.prepare("SELECT * FROM links WHERE chatId = ?");
  const byDiscord = db.prepare("SELECT * FROM links WHERE discordId = ?");
  const all = db.prepare("SELECT * FROM links");
  const remove = db.prepare("DELETE FROM links WHERE chatId = ?");
  const save = db.prepare(`
    INSERT INTO links (chatId, discordId, discordName, plan, expiresAt, since, syncedAt)
    VALUES (?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT (chatId) DO UPDATE SET
      discordId = excluded.discordId,
      discordName = excluded.discordName,
      plan = excluded.plan,
      expiresAt = excluded.expiresAt,
      since = excluded.since,
      syncedAt = excluded.syncedAt
  `);

  return {
    byChat: (id) => byChat.get(id),
    byDiscord: (id) => byDiscord.get(id),
    all: () => all.all(),
    remove: (id) => void remove.run(id),
    save(link) {
      save.run(
        link.chatId,
        link.discordId,
        link.discordName,
        link.plan ?? null,
        link.expiresAt ?? null,
        link.since ?? null,
        link.syncedAt ?? null,
      );
      return link;
    },
    close: () => db.close(),
  };
}
