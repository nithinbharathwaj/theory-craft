import { EngineError } from "../../engine/EngineError.ts";
import type { OpFault } from "../../engine/contract.ts";
import { TreeXmlError } from "./treeOps.ts";

const NOT_A_TREE_EDIT = "The engine refused this change.";

export const FAULT_MESSAGES: Readonly<Record<OpFault, string>> = {
  UnknownNode: "This passive isn't in the passive tree.",
  NotAllocatable: "This node can't be allocated or removed.",
  Locked:
    "This passive is locked. Allocate the passives it needs, or choose the variant it needs, first.",
  AlreadyAllocated: "This passive is already allocated.",
  Unsettled:
    "Path of Building would change this build's passives when loading it, so this change can't be made yet.",
  NotAdjacent: "This passive isn't next to your allocated passives.",
  NotAllocated: "This passive isn't allocated.",
  HasDependents: "Other allocated passives depend on this one.",
  InvalidModLine: NOT_A_TREE_EDIT,
  InvalidConfigKey: NOT_A_TREE_EDIT,
  NoItemSet: NOT_A_TREE_EDIT,
  UnknownSlot: NOT_A_TREE_EDIT,
  EmptySlot: NOT_A_TREE_EDIT,
  UnknownVariant: "This passive has no such variant.",
  NoPath: "No path connects this passive to your allocated passives.",
  WeaponSetBranch:
    "The path to this passive starts in a weapon set. Allocating through weapon sets isn't supported yet.",
  Unmodelled:
    "This build has a passive or jewel that changes how paths work, which isn't supported yet.",
  UnknownAscendancy: "That ascendancy isn't one of this class's.",
};

export const EDIT_FAILED = "The passive tree couldn't be changed. Try again, or reload the build.";

export const ENGINE_CRASHED =
  "The calculation engine crashed and was restarted. Your build is safe; try again.";

export function isExpectedTreeEditFailure(error: unknown): boolean {
  return error instanceof EngineError || error instanceof TreeXmlError;
}

export function describeTreeEditFailure(error: unknown): string {
  if (!(error instanceof EngineError)) return EDIT_FAILED;
  const { failure } = error;
  if (failure.source === "build" && failure.error.kind === "InvalidOp") {
    return FAULT_MESSAGES[failure.error.fault];
  }
  if (failure.source === "worker" && failure.kind === "crashed") return ENGINE_CRASHED;
  return EDIT_FAILED;
}
