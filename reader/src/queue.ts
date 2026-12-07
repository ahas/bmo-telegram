// The resident's queue of what it asks of the service (docs/people.md, 「The seam over runs」): the resident cannot
// call the service, so each call waits here as a request until a `pump` run takes it and hands its answer back
// with the next pump. A request is kept until its answer comes, and every pump takes every request not answered
// yet, oldest first, so a request a lost run or a restarted service took is taken again.

import { randomUUID } from "node:crypto";

import type { Clock } from "./presence";
import type { HistoryRoom, Rooms, Service } from "./service";

/** One request as a pump hands it to the service. */
export interface QueuedRequest {
  id: string;
  method: "GET" | "POST";
  path: string;
  body: unknown;
}

/** The service's answer to one request, as the next pump brings it. */
export interface RequestAnswer {
  id: string;
  status: number;
  body: unknown;
}

/** The most JSON one pump takes in request bodies; one request larger than that goes alone. */
export const pumpBatchBytes = 8 * 1024 * 1024;

interface Waiting {
  request: QueuedRequest;
  size: number;
  settle: (answer: RequestAnswer) => void;
}

/** The requests waiting for the service's answers. */
export class RequestQueue {
  private readonly waiting: Waiting[] = [];
  private readonly arrived = new Set<() => void>();
  private readonly prefix = randomUUID().slice(0, 8);
  private counter = 0;

  constructor(private readonly clock: Clock, private readonly batchBytes: number = pumpBatchBytes) {}

  /** A request queued, answered once a later pump brings its answer. */
  ask(method: "GET" | "POST", path: string, body: unknown): Promise<RequestAnswer> {
    this.counter += 1;

    const request = { id: `${this.prefix}-${this.counter}`, method, path, body: body ?? null };
    const size = JSON.stringify(request.body).length;

    return new Promise((settle) => {
      this.waiting.push({ request, size, settle });

      for (const wake of [...this.arrived]) wake();
    });
  }

  /** How many requests wait for an answer. */
  get length(): number {
    return this.waiting.length;
  }

  /** The answers a pump brought: each settles the request it answers; one for no request waiting is passed over. */
  answer(answers: readonly RequestAnswer[]): void {
    for (const answer of answers) {
      const at = this.waiting.findIndex((one) => one.request.id === answer.id);

      if (at === -1) continue;

      const [one] = this.waiting.splice(at, 1);

      one?.settle(answer);
    }
  }

  /** Every request not answered yet, oldest first, up to the batch's bytes (one larger alone): at once where any
   * waits, else as soon as one comes, or none once `waitMs` has passed. */
  async take(waitMs: number): Promise<QueuedRequest[]> {
    if (this.waiting.length === 0 && waitMs > 0) {
      await new Promise<void>((resolve) => {
        const wake = (): void => {
          this.arrived.delete(wake);
          callOff();
          resolve();
        };
        const callOff = this.clock.after(waitMs, wake);

        this.arrived.add(wake);
      });
    }

    const taken: QueuedRequest[] = [];
    let bytes = 0;

    for (const one of this.waiting) {
      if (taken.length > 0 && bytes + one.size > this.batchBytes) break;

      taken.push(one.request);
      bytes += one.size;
    }

    return taken;
  }
}

// The body of a 2xx answer, or the error a failure answered with, thrown.
function bodyOf(path: string, answer: RequestAnswer): unknown {
  if (answer.status >= 200 && answer.status < 300) return answer.body;

  const said = (answer.body as { error?: unknown } | null)?.error;

  throw new Error(`the service answered ${path} with ${answer.status}: ${typeof said === "string" ? said : JSON.stringify(answer.body)}`);
}

/** The service as the resident reaches it: every call a request in the queue. `registered` says whether a run has
 * handed the resident its registration yet, before which the account is not opened. */
export function queuedService(queue: RequestQueue, registered: () => boolean): Service {
  const post = async (path: string, body: unknown): Promise<unknown> => bodyOf(path, await queue.ask("POST", path, body));

  return {
    reachable: async () => registered(),
    inbound: async (inbound) => (await post("/reader/inbound", inbound)) as { kept?: boolean },
    listened: async (chatId) => {
      const answer = (await post("/reader/listened", { chatId })) as { listened?: boolean; people?: boolean; tells?: boolean };

      return { listened: answer.listened !== false, people: answer.people === true, tells: answer.tells === true };
    },
    rooms: async (): Promise<Rooms> => {
      const answer = await queue.ask("GET", "/reader/rooms", null);
      const body = answer.body as { rooms?: HistoryRoom[]; error?: string } | null;

      if (answer.status === 503 || body?.rooms === undefined) {
        return { unanswered: body?.error ?? "the service did not say which rooms" };
      }

      return { rooms: bodyOf("/reader/rooms", answer) === null ? [] : body.rooms };
    },
    seen: async () => bodyOf("/reader/seen", await queue.ask("GET", "/reader/seen", null)) as { rooms: number[]; people: number[] },
    avatarsChanged: async (pictures, gone) => {
      await post("/reader/avatars", { pictures, gone });
    },
    reactions: async (seen) => {
      await post("/reader/reactions", seen);
    },
    deleted: async (deletion) => {
      await post("/reader/deleted", deletion);
    },
    typing: async (heard) => {
      await post("/reader/typing", heard);
    },
    presence: async (heard) => {
      await post("/reader/presence", heard);
    },
    reads: async (heard) => {
      await post("/reader/reads", heard);
    },
  };
}
