import type { TreeModel } from "../features/tree/render/model.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  EngineInfo,
  NumericOutputKey,
  TreeEdit,
  TreeOps,
  TreePath,
} from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  tree(): Promise<TreeModel>;
  editTree(xml: string, edit: TreeEdit): Promise<TreeOps>;
  treePath(xml: string, node: number): Promise<TreePath>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
