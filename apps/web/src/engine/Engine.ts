import type { TreeModel } from "../features/tree/render/model.ts";
import type { BuildText, CalcResult, ClassInfo, EngineInfo } from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  tree(): Promise<TreeModel>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
