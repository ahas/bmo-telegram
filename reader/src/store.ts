// The resident's own store, a SQLite file in the program's folder: how far the history walk of each room has
// come, whether the account's one-to-ones were gathered for their first walk, and which profile picture is held
// for each room and person. Nothing else reads it; the pictures go to the service, which serves them.

import { Database } from "bun:sqlite";

export type AvatarKind = "room" | "person";

// One subject's profile picture: which picture Telegram is showing for it, where the file is, and
// when it was taken, in epoch milliseconds. A subject Telegram shows no picture for keeps a row all
// the same, so nothing is asked for twice.
export interface AvatarRecord {
  kind: AvatarKind;
  subjectId: number;
  photoId: string | null;
  path: string | null;
  updatedAt: number;
}

// How far one room's history walk came: the lowest number reached, and when the top was.
export interface HistoryProgress {
  reachedId: number;
  doneAt: number | null;
}

interface AvatarRow {
  kind: string;
  subject_id: number;
  photo_id: string | null;
  path: string | null;
  updated_at: number;
}

export class ReaderStore {
  private readonly db: Database;

  /** The store at `path`, or in memory for ":memory:", made where it does not stand yet. */
  constructor(path: string) {
    this.db = new Database(path, { create: true });
    this.db.run("PRAGMA journal_mode = WAL");
    this.db.run("CREATE TABLE IF NOT EXISTS history (chat_id INTEGER PRIMARY KEY, reached_id INTEGER NOT NULL, done_at INTEGER)");
    this.db.run("CREATE TABLE IF NOT EXISTS marks (name TEXT PRIMARY KEY, at INTEGER NOT NULL)");
    this.db.run(
      "CREATE TABLE IF NOT EXISTS avatars (kind TEXT NOT NULL, subject_id INTEGER NOT NULL, photo_id TEXT, path TEXT, updated_at INTEGER NOT NULL, PRIMARY KEY (kind, subject_id))",
    );
  }

  historyProgress(chatId: number): HistoryProgress | null {
    const row = this.db.query("SELECT reached_id, done_at FROM history WHERE chat_id = ?").get(chatId) as
      | { reached_id: number; done_at: number | null }
      | null;

    return row === null ? null : { reachedId: row.reached_id, doneAt: row.done_at };
  }

  /** The lowest number the walk of a room has reached: never higher than it already stood, 0 standing for none. */
  setHistoryReached(chatId: number, reachedId: number): void {
    this.db
      .query(
        "INSERT INTO history (chat_id, reached_id) VALUES (?, ?) ON CONFLICT (chat_id) DO UPDATE SET reached_id = CASE WHEN reached_id = 0 THEN excluded.reached_id ELSE MIN(reached_id, excluded.reached_id) END",
      )
      .run(chatId, reachedId);
  }

  /** A room set down to be walked, where it is not already. */
  queueWalk(chatId: number): void {
    this.db.query("INSERT INTO history (chat_id, reached_id) VALUES (?, 0) ON CONFLICT (chat_id) DO NOTHING").run(chatId);
  }

  /** The one-to-ones set down to be walked whose walk has not reached their top. */
  pendingWalks(): number[] {
    return (this.db.query("SELECT chat_id FROM history WHERE chat_id > 0 AND done_at IS NULL ORDER BY chat_id").all() as { chat_id: number }[]).map(
      (row) => row.chat_id,
    );
  }

  markHistoryDone(chatId: number, at: number = Math.floor(Date.now() / 1000)): void {
    this.db
      .query("INSERT INTO history (chat_id, reached_id, done_at) VALUES (?, 0, ?) ON CONFLICT (chat_id) DO UPDATE SET done_at = excluded.done_at")
      .run(chatId, at);
  }

  /** Whether the mark `name` was set, such as the one-to-ones gathered for their first walk. */
  marked(name: string): boolean {
    return this.db.query("SELECT 1 FROM marks WHERE name = ?").get(name) !== null;
  }

  mark(name: string, at: number = Date.now()): void {
    this.db.query("INSERT INTO marks (name, at) VALUES (?, ?) ON CONFLICT (name) DO NOTHING").run(name, at);
  }

  getAvatar(kind: AvatarKind, subjectId: number): AvatarRecord | null {
    const row = this.db.query("SELECT * FROM avatars WHERE kind = ? AND subject_id = ?").get(kind, subjectId) as AvatarRow | null;

    return row === null
      ? null
      : { kind: row.kind as AvatarKind, subjectId: row.subject_id, photoId: row.photo_id, path: row.path, updatedAt: row.updated_at };
  }

  saveAvatar(record: AvatarRecord): void {
    this.db
      .query(
        "INSERT INTO avatars (kind, subject_id, photo_id, path, updated_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT (kind, subject_id) DO UPDATE SET photo_id = excluded.photo_id, path = excluded.path, updated_at = excluded.updated_at",
      )
      .run(record.kind, record.subjectId, record.photoId, record.path, record.updatedAt);
  }

  close(): void {
    this.db.close();
  }
}
