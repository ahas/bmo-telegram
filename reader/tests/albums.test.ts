// An album is named by the number its first message read crosses with (docs/reader.md, 「What it hands over」),
// and keeps that name when its messages are read again after the resident restarted among them.

import { describe, expect, test } from "bun:test";

import { AlbumNames } from "../src/albums";
import { ReaderStore } from "../src/store";

describe("AlbumNames", () => {
  test("an album read again after a restart keeps the name its first message gave it", () => {
    const store = new ReaderStore(":memory:");
    const before = new AlbumNames(store);

    expect(before.name(-1007, "7000", 301)).toBe(301);
    expect(before.name(-1007, "7000", 302)).toBe(301);

    const after = new AlbumNames(store);

    expect(after.name(-1007, "7000", 305)).toBe(301);
    expect(after.name(-1007, "7001", 311)).toBe(311);
  });

  test("an album set down more than a day ago is let go", () => {
    const store = new ReaderStore(":memory:");

    store.setAlbumFirst(-1007, "7000", 301, 0);
    store.setAlbumFirst(-1007, "7001", 311, 86_400_001);

    expect(store.albumFirst(-1007, "7000")).toBeNull();
    expect(store.albumFirst(-1007, "7001")).toBe(311);
  });
});
