import type { TreeModel } from "../features/tree/render/model.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  ConfigSection,
  EngineInfo,
  ItemRead,
  NumericOutputKey,
} from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  configOptions(): Promise<readonly ConfigSection[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  tree(): Promise<TreeModel>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown>;
  readItems(texts: readonly string[]): Promise<readonly ItemRead[]>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
