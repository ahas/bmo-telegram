import { expect, test } from "bun:test";

import { places, registrationFromEnvironment, registrationOf } from "../src/config";

// What a run hands the resident, and where the folder's files stand (docs/boundary-api.md, 「The seam over runs」).

const app = { TG_API_ID: "12345", TG_API_HASH: "hash" };

test("the registration a run hands carries the app, the bot and the online switch, and refuses what is not one", () => {
  expect(registrationFromEnvironment({ ...app, TG_BOT_ID: "7000000001", TG_ONLINE: "true" })).toEqual({
    apiId: 12345,
    apiHash: "hash",
    botId: 7_000_000_001,
    online: true,
    testDc: null,
  });
  expect(registrationFromEnvironment({ ...app, TG_ONLINE: "false", TG_TEST_DC: '{"id":2,"address":"192.0.2.1"}' })).toMatchObject({
    botId: null,
    online: false,
    testDc: { id: 2, address: "192.0.2.1" },
  });
  expect(() => registrationFromEnvironment({ ...app, TG_ONLINE: "yes" })).toThrow("TG_ONLINE must be true or false");
  expect(() => registrationFromEnvironment(app)).toThrow("TG_ONLINE is not set");
  expect(() => registrationFromEnvironment({ ...app, TG_ONLINE: "true", TG_BOT_ID: "bot" })).toThrow("TG_BOT_ID is not a number");
  expect(() => registrationFromEnvironment({ TG_API_HASH: "hash", TG_ONLINE: "true" })).toThrow("TG_API_ID is not a number");
});

test("a registration as a route's body reads back as the run handed it, and nothing else reads as one", () => {
  const registration = registrationFromEnvironment({ ...app, TG_BOT_ID: "9", TG_ONLINE: "true" });

  expect(registrationOf(JSON.parse(JSON.stringify(registration)))).toEqual(registration);
  expect(registrationOf({ apiId: "12345", apiHash: "hash" })).toBeNull();
  expect(registrationOf({ apiId: 12345, apiHash: "hash", botId: null, testDc: null })).toBeNull();
  expect(registrationOf(null)).toBeNull();
});

test("the folder holds the session, the lock, the resident's file, the answers and the acts", () => {
  expect(places("/f")).toEqual({
    store: "/f/reader.db",
    avatars: "/f/avatars",
    lock: "/f/lock",
    session: "/f/session",
    pendingSession: "/f/session.pending",
    signIn: "/f/sign-in.json",
    resident: "/f/resident.json",
    answers: "/f/answers",
    acts: "/f/acts",
  });
});
