import type { TreeModel } from "../features/tree/render/model.ts";
import type {
  Breakdown,
  BuildText,
  CalcResult,
  ClassInfo,
  Comparison,
  ConfigSection,
  EngineInfo,
  NumericOutputKey,
  TreeChange,
  TreeEdit,
  TreeOps,
  TreePath,
  TreeSpec,
  TreeVariant,
  TreeXml,
} from "./contract.ts";

export interface Engine {
  load(): Promise<EngineInfo>;
  classes(): Promise<readonly ClassInfo[]>;
  configOptions(): Promise<readonly ConfigSection[]>;
  calculate(build: BuildText): Promise<CalcResult>;
  tree(): Promise<TreeModel>;
  editTree(xml: string, edit: TreeEdit): Promise<TreeOps>;
  treePath(xml: string, node: number): Promise<TreePath>;
  editXml(xml: string, edits: readonly TreeChange[]): Promise<TreeXml>;
  treeVariant(xml: string, node: number): Promise<TreeVariant>;
  treeSpec(xml: string): Promise<TreeSpec>;
  diff(base: string, candidate: string): Promise<Comparison>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Breakdown>;
}

export interface EngineClient extends Engine {
  readonly restarts: number;
  dispose(): void;
}
