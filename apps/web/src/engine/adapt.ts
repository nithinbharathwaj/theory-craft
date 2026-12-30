import { z } from "zod";

import { statLabel } from "../features/stats/displayStats.ts";
import {
  type CalcResult,
  type Diagnostic,
  type NumericOutputKey,
  type Output,
  OutputSchema,
  StatsSchema,
} from "./contract.ts";
import { mechanicMessage } from "./mechanics.ts";
import {
  type CanonValue,
  CanonValueSchema,
  type FloatMarker,
  FloatMarkerSchema,
  type RawCalculation,
  type RawDiagnostic,
} from "./wasmPayload.ts";

const NOT_FINITE: Readonly<Record<Exclude<FloatMarker["$f"], "-0">, string>> = {
  inf: "infinite",
  "-inf": "negative infinity",
  nan: "not a number",
};

type Decoded =
  | { readonly kind: "value"; readonly value: number | boolean }
  | { readonly kind: "not-finite"; readonly label: string }
  | { readonly kind: "not-scalar" };

function decode(value: CanonValue): Decoded {
  if (typeof value === "number" || typeof value === "boolean") return { kind: "value", value };
  const marker = FloatMarkerSchema.safeParse(value);
  if (!marker.success) return { kind: "not-scalar" };
  if (marker.data.$f === "-0") return { kind: "value", value: -0 };
  return { kind: "not-finite", label: NOT_FINITE[marker.data.$f] };
}

function isOutputKey(key: string): key is keyof Output {
  return Object.hasOwn(OutputSchema.shape, key);
}

function isStatKey(key: string): key is NumericOutputKey {
  return Object.hasOwn(StatsSchema.shape, key);
}

function nonFinite(key: NumericOutputKey, label: string): Diagnostic {
  return {
    code: "non-finite-stat",
    severity: "warning",
    message: `${statLabel(key) ?? "A stat"} couldn't be calculated (the result was ${label}), so it isn't shown.`,
    source: "Engine",
  };
}

function unparsedMod(raw: Extract<RawDiagnostic, { kind: "ModLine" }>): Diagnostic {
  const line = `‘${raw.line}’`;
  switch (raw.origin.kind) {
    case "Custom":
      return {
        code: "unparsed-mod",
        severity: "warning",
        message: `1 custom modifier isn't understood and was ignored: ${line}`,
        source: "Config · Custom modifiers",
      };
    case "TreeNode":
      return {
        code: "unparsed-mod",
        severity: "warning",
        message: `1 modifier on passive node ${String(raw.origin.node)} isn't understood and was ignored: ${line}`,
        source: "Tree",
      };
    case "Item":
      return {
        code: "unparsed-mod",
        severity: "warning",
        message: `1 modifier on the item in ${raw.origin.slot} isn't understood and was ignored: ${line}`,
        source: "Items",
      };
    case "Other":
      return {
        code: "unparsed-mod",
        severity: "warning",
        message: `1 modifier isn't understood and was ignored: ${line}`,
      };
  }
}

function toDiagnostic(raw: RawDiagnostic): Diagnostic {
  switch (raw.kind) {
    case "Unsupported":
      return {
        code: "unsupported-mechanic",
        severity: "warning",
        message: mechanicMessage(raw.mechanic),
        mechanic: raw.mechanic,
      };
    case "Failed":
      return {
        code: "unsupported-mechanic",
        severity: "error",
        message: mechanicMessage(raw.mechanic),
      };
    case "ModLine":
      return unparsedMod(raw);
    case "PrunedNodes": {
      const count = raw.nodes.length;
      return {
        code: "pruned-nodes",
        severity: "info",
        message:
          count === 1
            ? "1 passive node isn't connected to the tree and was left out."
            : `${String(count)} passive nodes aren't connected to the tree and were left out.`,
        source: "Tree",
      };
    }
    case "Other":
      return {
        code: "unsupported-mechanic",
        severity: "warning",
        message: "The engine reported a problem this version of theory-craft can't describe.",
      };
  }
}

const HAND_ACCURACY = {
  MainHand: "MainHandAccuracy",
  OffHand: "OffHandAccuracy",
} as const satisfies Readonly<Record<string, NumericOutputKey>>;

const HandSchema = z.object({ Accuracy: CanonValueSchema });

function flattenHands(output: RawCalculation["output"]): [string, CanonValue][] {
  return Object.entries(output).flatMap(([key, value]): [string, CanonValue][] => {
    if (key !== "MainHand" && key !== "OffHand") return [[key, value]];
    const hand = HandSchema.safeParse(value);
    return hand.success ? [[HAND_ACCURACY[key], hand.data.Accuracy]] : [];
  });
}

export function toCalcResult(raw: RawCalculation, totalMs: number): CalcResult {
  const values: [string, number | boolean][] = [];
  const notFinite: Diagnostic[] = [];
  for (const [key, value] of flattenHands(raw.output)) {
    if (!isOutputKey(key)) continue;
    const decoded = decode(value);
    if (decoded.kind === "value") values.push([key, decoded.value]);
    else if (decoded.kind === "not-finite" && isStatKey(key)) {
      notFinite.push(nonFinite(key, decoded.label));
    }
  }
  return {
    output: OutputSchema.parse(Object.fromEntries(values)),
    diagnostics: [...raw.diagnostics.map(toDiagnostic), ...notFinite],
    skillFlags: raw.skillFlags,
    allocatedNodes: raw.allocatedNodes,
    timings: { totalMs },
  };
}
