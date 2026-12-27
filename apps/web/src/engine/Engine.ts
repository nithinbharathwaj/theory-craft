import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  EngineInfo,
  NumericOutputKey,
} from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
