import { z } from "zod";

import { AllocatedNodeSchema, EngineErrorPayloadSchema, StatDeltaSchema } from "./contract.ts";

export const FloatMarkerSchema = z.strictObject({ $f: z.enum(["-0", "inf", "-inf", "nan"]) });

export type FloatMarker = z.infer<typeof FloatMarkerSchema>;

const EmptyTableSchema = z.strictObject({ $t: z.literal("empty") });

const FunctionSchema = z.strictObject({ $fn: z.string(), key: z.string() });

export type CanonValue =
  | number
  | boolean
  | string
  | FloatMarker
  | { readonly $t: "empty" }
  | { readonly $fn: string; readonly key: string }
  | readonly CanonValue[]
  | { readonly [key: string]: CanonValue };

export const CanonValueSchema: z.ZodType<CanonValue> = z.lazy(() =>
  z.union([
    z.number(),
    z.boolean(),
    z.string(),
    FloatMarkerSchema,
    EmptyTableSchema,
    FunctionSchema,
    z.array(CanonValueSchema).min(1).readonly(),
    z
      .record(z.string().regex(/^[^$]/), CanonValueSchema)
      .refine((table) => Object.keys(table).length > 0)
      .readonly(),
  ]),
);

const id = z.number().int().nonnegative();

const LineOriginSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("Custom"), block: id }),
  z.strictObject({ kind: z.literal("TreeNode"), node: id }),
  z.strictObject({ kind: z.literal("Item"), slot: z.string() }),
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
  reported.extend({ kind: z.literal("Failed"), mechanic: z.string(), message: z.string() }),
  reported.extend({ kind: z.literal("Other") }),
]);

export type RawDiagnostic = z.infer<typeof RawDiagnosticSchema>;

export const RawCalculationSchema = z.strictObject({
  output: z.record(z.string(), CanonValueSchema),
  diagnostics: z.array(RawDiagnosticSchema),
  skillFlags: z.array(z.string()),
  allocatedNodes: z.array(AllocatedNodeSchema),
});

export type RawCalculation = z.infer<typeof RawCalculationSchema>;

export const RawComparisonSchema = RawCalculationSchema.extend({
  deltas: z.array(StatDeltaSchema),
});

export const RawEngineErrorSchema = EngineErrorPayloadSchema;

export type RawEngineError = z.infer<typeof RawEngineErrorSchema>;
