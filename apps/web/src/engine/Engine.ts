import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  ConfigSection,
  EngineInfo,
  NumericOutputKey,
  PlannerImport,
} from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  configOptions(): Promise<readonly ConfigSection[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown>;
  importPlanner(bytes: Uint8Array): Promise<PlannerImport>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
