// The resident's own store, a SQLite file in the program's folder: how far the history walk of each room has
// come, whether the account's one-to-ones were gathered for their first walk, which profile picture is held for
// each room and person, how far the account's updates were handed over, so what came while the resident was away
// is caught up, the account's own messages waiting on their read counts, and for a day what each named send was
// answered. Nothing else reads it; the pictures go
// to the service, which serves them.

import { Database } from "bun:sqlite";

import type { KeptChat } from "./reads";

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

// How far the account's own update sequence was handed over: its pts, its qts and the date Telegram last gave.
export interface CommonUpdates {
  pts: number;
  qts: number;
  date: number;
}

// How far one channel's or supergroup's update sequence was handed over, and the highest message number handed.
export interface ChannelUpdates {
  pts: number;
  topId: number;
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
    this.db.run("CREATE TABLE IF NOT EXISTS common_updates (id INTEGER PRIMARY KEY CHECK (id = 1), pts INTEGER NOT NULL, qts INTEGER NOT NULL, date INTEGER NOT NULL)");
    this.db.run("CREATE TABLE IF NOT EXISTS albums (chat_id INTEGER NOT NULL, grp TEXT NOT NULL, first INTEGER NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (chat_id, grp))");
    this.db.run("CREATE TABLE IF NOT EXISTS sent (key TEXT PRIMARY KEY, answer TEXT NOT NULL, at INTEGER NOT NULL)");
    this.db.run("CREATE TABLE IF NOT EXISTS channel_updates (chat_id INTEGER PRIMARY KEY, pts INTEGER NOT NULL, top_id INTEGER NOT NULL DEFAULT 0)");
    this.db.run("CREATE TABLE IF NOT EXISTS reads (chat_id INTEGER PRIMARY KEY, up_to INTEGER NOT NULL, own TEXT NOT NULL, at INTEGER NOT NULL)");
  }

  /** The chats kept for their read counts, the one kept longest ago first. */
  keptReads(): KeptChat[] {
    const rows = this.db.query("SELECT chat_id, up_to, own FROM reads ORDER BY at").all() as { chat_id: number; up_to: number; own: string }[];

    return rows.map((row) => ({ chatId: row.chat_id, upTo: row.up_to, own: JSON.parse(row.own) as KeptChat["own"] }));
  }

  keepReads(chat: KeptChat): void {
    this.db
      .query("INSERT INTO reads (chat_id, up_to, own, at) VALUES (?, ?, ?, ?) ON CONFLICT (chat_id) DO UPDATE SET up_to = excluded.up_to, own = excluded.own, at = excluded.at")
      .run(chat.chatId, chat.upTo, JSON.stringify(chat.own), Date.now());
  }

  dropReads(chatId: number): void {
    this.db.query("DELETE FROM reads WHERE chat_id = ?").run(chatId);
  }

  /** How far the account's own update sequence was handed over; null before it was first set down. */
  commonUpdates(): CommonUpdates | null {
    return this.db.query("SELECT pts, qts, date FROM common_updates WHERE id = 1").get() as CommonUpdates | null;
  }

  setCommonUpdates(state: CommonUpdates): void {
    this.db
      .query("INSERT INTO common_updates (id, pts, qts, date) VALUES (1, ?, ?, ?) ON CONFLICT (id) DO UPDATE SET pts = excluded.pts, qts = excluded.qts, date = excluded.date")
      .run(state.pts, state.qts, state.date);
  }

  /** How far one channel's update sequence was handed over; null where it was never set down. */
  channelUpdates(chatId: number): ChannelUpdates | null {
    const row = this.db.query("SELECT pts, top_id FROM channel_updates WHERE chat_id = ?").get(chatId) as { pts: number; top_id: number } | null;

    return row === null ? null : { pts: row.pts, topId: row.top_id };
  }

  setChannelPts(chatId: number, pts: number): void {
    this.db.query("INSERT INTO channel_updates (chat_id, pts) VALUES (?, ?) ON CONFLICT (chat_id) DO UPDATE SET pts = excluded.pts").run(chatId, pts);
  }

  /** The highest message number handed over in a channel: never lower than it already stood. */
  setChannelTop(chatId: number, topId: number): void {
    this.db
      .query("UPDATE channel_updates SET top_id = MAX(top_id, ?) WHERE chat_id = ?")
      .run(topId, chatId);
  }

  /** The number an album of a chat is named by, where it was set down. */
  albumFirst(chatId: number, group: string): number | null {
    const row = this.db.query("SELECT first FROM albums WHERE chat_id = ? AND grp = ?").get(chatId, group) as { first: number } | null;

    return row?.first ?? null;
  }

  /** An album's name set down; those set down more than a day ago are let go. */
  setAlbumFirst(chatId: number, group: string, first: number, at: number = Date.now()): void {
    this.db.query("DELETE FROM albums WHERE at < ?").run(at - 86_400_000);
    this.db.query("INSERT INTO albums (chat_id, grp, first, at) VALUES (?, ?, ?, ?) ON CONFLICT (chat_id, grp) DO NOTHING").run(chatId, group, first, at);
  }


  /** What the send named `key` was answered within the last day; null where none was. */
  sentAnswer(key: string, now: number = Date.now()): unknown {
    const row = this.db.query("SELECT answer FROM sent WHERE key = ? AND at >= ?").get(key, now - 86_400_000) as { answer: string } | null;

    return row === null ? null : JSON.parse(row.answer);
  }

  /** A named send's answer set down; those set down more than a day ago are let go. */
  keepSent(key: string, answer: unknown, at: number = Date.now()): void {
    this.db.query("DELETE FROM sent WHERE at < ?").run(at - 86_400_000);
    this.db.query("INSERT OR REPLACE INTO sent (key, answer, at) VALUES (?, ?, ?)").run(key, JSON.stringify(answer), at);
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
