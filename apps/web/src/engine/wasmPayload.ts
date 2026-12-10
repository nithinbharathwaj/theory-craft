import { z } from "zod";

import { BuildErrorSchema, CalcErrorSchema, DataErrorSchema } from "./contract.ts";

export const FloatMarkerSchema = z.strictObject({ $f: z.enum(["-0", "inf", "-inf", "nan"]) });

export type FloatMarker = z.infer<typeof FloatMarkerSchema>;

const EmptyTableSchema = z.strictObject({ $t: z.literal("empty") });

export const RawOutputValueSchema = z.union([
  z.number(),
  z.boolean(),
  FloatMarkerSchema,
  EmptyTableSchema,
]);

export type RawOutputValue = z.infer<typeof RawOutputValueSchema>;

const id = z.number().int().nonnegative();

const LineOriginSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("Custom"), block: id }),
  z.strictObject({ kind: z.literal("TreeNode"), node: id }),
  z.strictObject({ kind: z.literal("Other") }),
]);

const reported = z.strictObject({ invocation: z.string() });

export const RawDiagnosticSchema = z.discriminatedUnion("kind", [
  reported.extend({ kind: z.literal("Unsupported"), mechanic: z.string() }),
  reported.extend({
    kind: z.literal("ModLine"),
    origin: LineOriginSchema,
    line: z.string(),
    problem: z.enum(["NotInSource", "NotParsed", "PartlyParsed"]),
  }),
  reported.extend({ kind: z.literal("PrunedNodes"), nodes: z.array(id) }),
  reported.extend({ kind: z.literal("Other") }),
]);

export type RawDiagnostic = z.infer<typeof RawDiagnosticSchema>;

export const RawCalculationSchema = z.strictObject({
  output: z.record(z.string(), RawOutputValueSchema),
  diagnostics: z.array(RawDiagnosticSchema),
});

export type RawCalculation = z.infer<typeof RawCalculationSchema>;

export const RawEngineErrorSchema = z.discriminatedUnion("source", [
  z.strictObject({ source: z.literal("data"), error: DataErrorSchema }),
  z.strictObject({ source: z.literal("build"), error: BuildErrorSchema }),
  z.strictObject({ source: z.literal("calc"), error: CalcErrorSchema }),
]);

export type RawEngineError = z.infer<typeof RawEngineErrorSchema>;
