// The numbering that crosses to the service (docs/reader.md, 「Numbers」): a basic group keeps the account's numbers
// below every bot number, and every such number comes home by turning the offset back; a one-to-one and a
// channel keep their own.

import { describe, expect, test } from "bun:test";

import { accountMessageId, basicGroup, numbersForEveryone, providerMessageId } from "../src/numbering";

const GROUP = -5_000_000_002;
const CHANNEL = -1_000_000_000_003;
const PERSON = 5_000_000_123;

describe("which rooms number for everyone", () => {
  test("only a supergroup or a channel, by the number the service gives them; a basic group is neither", () => {
    expect(numbersForEveryone(CHANNEL)).toBe(true);
    expect(numbersForEveryone(GROUP)).toBe(false);
    expect(numbersForEveryone(PERSON)).toBe(false);
    expect([basicGroup(GROUP), basicGroup(CHANNEL), basicGroup(PERSON)]).toEqual([true, false, false]);
  });
});

describe("the provider's number for a line", () => {
  test("a channel and a one-to-one keep the account's own", () => {
    expect(providerMessageId(CHANNEL, 6871)).toBe(6871);
    expect(providerMessageId(PERSON, 6871)).toBe(6871);
  });

  test("a basic group's line stands below every number the bot account can see, rising with the account's", () => {
    const older = providerMessageId(GROUP, 100);
    const newer = providerMessageId(GROUP, 500);

    expect(older).toBeLessThan(0);
    expect(newer).toBeGreaterThan(older);
    expect(newer).toBeLessThan(0);
  });
});

describe("turning a number back", () => {
  test("every provider number of a basic group comes home to the account's own", () => {
    for (const own of [1, 42, 900, 12, 999_999_999]) {
      expect(accountMessageId(GROUP, providerMessageId(GROUP, own))).toBe(own);
    }
  });

  test("a number that stands crosses as it stands", () => {
    expect(accountMessageId(CHANNEL, 6871)).toBe(6871);
    expect(accountMessageId(GROUP, 900)).toBe(900);
    expect(accountMessageId(PERSON, 42)).toBe(42);
  });

  test("a negative number of a room that does not number per account is no provider number to turn", () => {
    expect(accountMessageId(CHANNEL, -999_999_100)).toBe(-999_999_100);
    expect(accountMessageId(PERSON, -5)).toBe(-5);
  });
});
