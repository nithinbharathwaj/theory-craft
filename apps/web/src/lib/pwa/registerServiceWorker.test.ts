import { describe, expect, it, vi } from "vitest";

import { isSkipWaiting } from "../../sw/policy.ts";
import {
  SKIP_WAITING,
  type ContainerLike,
  type RegistrationLike,
  type WorkerLike,
  registerServiceWorker,
} from "./registerServiceWorker.ts";

class FakeWorker extends EventTarget implements WorkerLike {
  state: ServiceWorkerState = "installing";
  readonly messages: unknown[] = [];

  postMessage(message: unknown): void {
    this.messages.push(message);
  }

  become(state: ServiceWorkerState): void {
    this.state = state;
    this.dispatchEvent(new Event("statechange"));
  }
}

class FakeRegistration extends EventTarget implements RegistrationLike {
  installing: FakeWorker | null = null;
  waiting: FakeWorker | null = null;

  find(worker: FakeWorker): void {
    this.installing = worker;
    this.dispatchEvent(new Event("updatefound"));
  }
}

class FakeContainer extends EventTarget implements ContainerLike {
  readonly registration = new FakeRegistration();
  readonly registered: [string, RegistrationOptions][] = [];
  readonly controller: WorkerLike | null;

  constructor(controller: WorkerLike | null) {
    super();
    this.controller = controller;
  }

  register(scriptUrl: string, options: RegistrationOptions): Promise<RegistrationLike> {
    this.registered.push([scriptUrl, options]);
    return Promise.resolve(this.registration);
  }
}

async function setup(controlled: boolean) {
  const container = new FakeContainer(controlled ? new FakeWorker() : null);
  const updates: (() => void)[] = [];
  const reload = vi.fn<() => void>();
  await registerServiceWorker({
    container,
    base: "/theory-craft/",
    onUpdateReady: (apply) => updates.push(apply),
    reload,
  });
  return { container, updates, reload };
}

describe("registerServiceWorker", () => {
  it("registers sw.js under the base path with the base path as scope", async () => {
    const { container } = await setup(false);

    expect(container.registered).toEqual([["/theory-craft/sw.js", { scope: "/theory-craft/" }]]);
  });

  it("offers an update once a new worker installs behind the controlling one", async () => {
    const { container, updates } = await setup(true);
    const next = new FakeWorker();

    container.registration.find(next);
    expect(updates).toHaveLength(0);
    next.become("installed");

    expect(updates).toHaveLength(1);
  });

  it("offers no update for the first install, which has no controller", async () => {
    const { container, updates } = await setup(false);
    const first = new FakeWorker();

    container.registration.find(first);
    first.become("installed");

    expect(updates).toHaveLength(0);
  });

  it("offers an update for a worker already waiting at registration", async () => {
    const container = new FakeContainer(new FakeWorker());
    container.registration.waiting = new FakeWorker();
    const updates: (() => void)[] = [];

    await registerServiceWorker({
      container,
      base: "/",
      onUpdateReady: (apply) => updates.push(apply),
      reload: () => undefined,
    });

    expect(updates).toHaveLength(1);
  });

  it("activates the waiting worker and reloads only after the user applies the update", async () => {
    const { container, updates, reload } = await setup(true);
    const next = new FakeWorker();
    container.registration.find(next);
    next.become("installed");

    container.dispatchEvent(new Event("controllerchange"));
    expect(reload).not.toHaveBeenCalled();
    updates[0]?.();
    container.dispatchEvent(new Event("controllerchange"));

    expect(next.messages).toEqual([SKIP_WAITING]);
    expect(isSkipWaiting(next.messages[0])).toBe(true);
    expect(reload).toHaveBeenCalledOnce();
  });

  it("reloads at once when another tab already activated the offered worker", async () => {
    const { container, updates, reload } = await setup(true);
    const next = new FakeWorker();
    container.registration.find(next);
    next.become("installed");
    next.become("activated");

    updates[0]?.();

    expect(next.messages).toEqual([]);
    expect(reload).toHaveBeenCalledOnce();
  });
});
