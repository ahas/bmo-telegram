import { describe, expect, test } from "bun:test";

import { RequestQueue, queuedService } from "../src/queue";
import { standingClock } from "./support";

// The resident's queue (docs/people.md, 「The seam over runs」): a request kept until its answer comes, every pump
// taking every request not answered yet, oldest first, up to the batch's bytes.

describe("the queue", () => {
  test("hands a request again in every pump until its answer comes, and settles it with that answer", async () => {
    const queue = new RequestQueue(standingClock(0));
    const asking = queue.ask("POST", "/reader/typing", { roomId: 1 });
    const first = await queue.take(0);
    const again = await queue.take(0);

    expect(first.map((one) => [one.method, one.path, one.body])).toEqual([["POST", "/reader/typing", { roomId: 1 }]]);
    expect(again).toEqual(first);

    queue.answer([{ id: "no-such-request", status: 200, body: {} }, { id: first[0]!.id, status: 200, body: { done: true } }]);

    expect(await asking).toEqual({ id: first[0]!.id, status: 200, body: { done: true } });
    expect(await queue.take(0)).toEqual([]);
  });

  test("takes the oldest first, up to the batch's bytes, and one larger request alone", async () => {
    const queue = new RequestQueue(standingClock(0), 40);

    void queue.ask("POST", "/a", { words: "x".repeat(100) });
    void queue.ask("POST", "/b", { words: "short" });
    void queue.ask("POST", "/c", { words: "short" });

    expect((await queue.take(0)).map((one) => one.path)).toEqual(["/a"]);

    queue.answer([{ id: (await queue.take(0))[0]!.id, status: 200, body: {} }]);

    expect((await queue.take(0)).map((one) => one.path)).toEqual(["/b", "/c"]);
  });

  test("a pump with nothing waiting waits for the first request, or ends empty once its wait is over", async () => {
    const clock = standingClock(0);
    const queue = new RequestQueue(clock);
    const empty = queue.take(20_000);

    clock.move(20_000);
    expect(await empty).toEqual([]);

    const waiting = queue.take(20_000);

    void queue.ask("GET", "/reader/seen", null);
    expect((await waiting).map((one) => one.path)).toEqual(["/reader/seen"]);
  });
});

describe("the service over the queue", () => {
  test("reads a 2xx answer's body, refuses another with the service's words, and reads the rooms' 503 as unanswered", async () => {
    const queue = new RequestQueue(standingClock(0));
    const service = queuedService(queue, () => true);
    const listening = service.listened(5);
    const rooms = service.rooms();
    const typing = service.typing({ roomId: 5, personId: 6, on: true }).then(
      () => null,
      (error: Error) => error.message,
    );
    const [listened, named, typed] = await queue.take(0);

    queue.answer([
      { id: listened!.id, status: 200, body: { listened: true, people: true, tells: false } },
      { id: named!.id, status: 503, body: { code: "not-ready", error: "no whole list of accounts yet" } },
      { id: typed!.id, status: 500, body: { code: "failed", error: "the receiver is down" } },
    ]);

    expect(await listening).toEqual({ listened: true, people: true, tells: false });
    expect(await rooms).toEqual({ unanswered: "no whole list of accounts yet" });
    expect(await typing).toBe("the service answered /reader/typing with 500: the receiver is down");
    expect(listened!.body).toEqual({ chatId: 5 });
  });

  test("is reachable once a registration has come", async () => {
    let registered = false;
    const service = queuedService(new RequestQueue(standingClock(0)), () => registered);

    expect(await service.reachable()).toBe(false);
    registered = true;
    expect(await service.reachable()).toBe(true);
  });
});
