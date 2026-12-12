import type { BuildError, CalcError, DataError, FetchError } from "./contract.ts";

export type WorkerFailureKind = "timeout" | "load-timeout" | "crashed" | "invalid-response";

export type EngineFailure =
  | { readonly source: "data"; readonly error: DataError | FetchError }
  | { readonly source: "build"; readonly error: BuildError }
  | { readonly source: "calc"; readonly error: CalcError }
  | { readonly source: "worker"; readonly kind: WorkerFailureKind };

function describe(failure: EngineFailure): string {
  switch (failure.source) {
    case "data":
      return `game data failed to load: ${failure.error.kind}`;
    case "build":
      return `build rejected: ${failure.error.kind}`;
    case "calc":
      return `calculation failed: ${failure.error.kind}`;
    case "worker":
      return `engine worker failed: ${failure.kind}`;
  }
}

export class EngineError extends Error {
  override readonly name = "EngineError";
  readonly failure: EngineFailure;

  constructor(failure: EngineFailure, options?: ErrorOptions) {
    super(describe(failure), options);
    this.failure = failure;
  }
}
