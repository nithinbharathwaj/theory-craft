export const SKIP_WAITING = { type: "skip-waiting" } as const;

export interface WorkerLike extends EventTarget {
  readonly state: ServiceWorkerState;
  postMessage(message: unknown): void;
}

export interface RegistrationLike extends EventTarget {
  readonly installing: WorkerLike | null;
  readonly waiting: WorkerLike | null;
}

export interface ContainerLike extends EventTarget {
  readonly controller: WorkerLike | null;
  register(scriptUrl: string, options: RegistrationOptions): Promise<RegistrationLike>;
}

export interface RegisterDeps {
  readonly container: ContainerLike;
  readonly base: string;
  readonly onUpdateReady: (apply: () => void) => void;
  readonly reload: () => void;
}

export async function registerServiceWorker({
  container,
  base,
  onUpdateReady,
  reload,
}: RegisterDeps): Promise<void> {
  let applying = false;
  container.addEventListener("controllerchange", () => {
    if (applying) reload();
  });
  const offer = (worker: WorkerLike) => {
    onUpdateReady(() => {
      if (worker.state !== "installed") {
        reload();
        return;
      }
      applying = true;
      worker.postMessage(SKIP_WAITING);
    });
  };

  const registration = await container.register(`${base}sw.js`, { scope: base });
  if (registration.waiting !== null && container.controller !== null) offer(registration.waiting);
  registration.addEventListener("updatefound", () => {
    const worker = registration.installing;
    if (worker === null) return;
    worker.addEventListener("statechange", () => {
      if (worker.state === "installed" && container.controller !== null) offer(worker);
    });
  });
}
