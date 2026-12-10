import { z } from "zod";

export type BuildFormat = "code" | "xml";

export interface BuildText {
  readonly format: BuildFormat;
  readonly text: string;
}

const stat = z.number().optional();

export const OutputSchema = z.object({
  Str: stat,
  Dex: stat,
  Int: stat,
  ReqStr: stat,
  ReqDex: stat,
  ReqInt: stat,
  Life: stat,
  LifeUnreserved: stat,
  LifeUnreservedPercent: stat,
  Mana: stat,
  ManaUnreserved: stat,
  ManaUnreservedPercent: stat,
  Spirit: stat,
  SpiritUnreserved: stat,
  SpiritUnreservedPercent: stat,
  EnergyShield: stat,
  Evasion: stat,
  Armour: stat,
  FireResist: stat,
  FireResistOverCap: stat,
  MissingFireResist: stat,
  ColdResist: stat,
  ColdResistOverCap: stat,
  MissingColdResist: stat,
  LightningResist: stat,
  LightningResistOverCap: stat,
  MissingLightningResist: stat,
  ChaosResist: stat,
  ChaosResistOverCap: stat,
  MissingChaosResist: stat,
  ChaosInoculation: z.boolean().optional(),
});

export type Output = z.infer<typeof OutputSchema>;
export type NumericOutputKey = Exclude<keyof Output, "ChaosInoculation">;

export const DiagnosticSchema = z.object({
  code: z.enum([
    "tree-version",
    "unsupported-mechanic",
    "unparsed-mod",
    "unknown-item",
    "unknown-gem",
    "requirement",
  ]),
  severity: z.enum(["error", "warning", "info"]),
  message: z.string(),
  source: z.string().optional(),
});

export type Diagnostic = z.infer<typeof DiagnosticSchema>;

export const CalcResultSchema = z.object({
  output: OutputSchema,
  diagnostics: z.array(DiagnosticSchema),
  timings: z.object({ totalMs: z.number().nonnegative() }),
});

export type CalcResult = z.infer<typeof CalcResultSchema>;

export const EngineInfoSchema = z.object({
  kind: z.enum(["mock", "wasm"]),
  pobCommit: z.string(),
  treeVersion: z.string(),
});

export type EngineInfo = z.infer<typeof EngineInfoSchema>;

const limit = z.object({ max: z.number() });
const field = z.object({ element: z.string(), field: z.string() });

export const BuildErrorSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("CodeTooLarge"), len: z.number(), max: z.number() }),
  z.object({ kind: z.literal("Corrupt") }),
  z.object({ kind: z.literal("Truncated") }),
  limit.extend({ kind: z.literal("XmlTooLarge") }),
  z.object({ kind: z.literal("OutOfMemory") }),
  z.object({ kind: z.literal("InvalidUtf8") }),
  z.object({
    kind: z.literal("Xml"),
    fault: z.enum(["CloseWithoutOpen", "MismatchedClose", "Unclosed", "MissingRoot"]),
  }),
  limit.extend({ kind: z.literal("TooDeep") }),
  limit.extend({ kind: z.literal("TooManyElements") }),
  limit.extend({ kind: z.literal("TooManyAttributes") }),
  limit.extend({ kind: z.literal("FieldTooLarge") }),
  limit.extend({ kind: z.literal("TextTooLarge") }),
  limit.extend({ kind: z.literal("TreeTooLarge") }),
  z.object({ kind: z.literal("NotABuild") }),
  z.object({ kind: z.literal("MissingElement"), element: z.string() }),
  field.extend({ kind: z.literal("MissingField") }),
  field.extend({ kind: z.literal("InvalidField") }),
  z.object({ kind: z.literal("UnsupportedTreeVersion") }),
  z.object({ kind: z.literal("Unsupported"), feature: z.string() }),
]);

export type BuildError = z.infer<typeof BuildErrorSchema>;

export const CalcErrorSchema = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("BudgetExceeded"),
    stage: z.string(),
    counter: z.enum(["ScheduleSteps", "ModEvals", "Iterations", "Memory"]),
  }),
  z.object({ kind: z.literal("ModDb"), stage: z.string().nullable() }),
  z.object({ kind: z.literal("UndeclaredWrite"), stage: z.string(), family: z.string() }),
  z.object({ kind: z.literal("NotANumber"), stage: z.string(), stat: z.string() }),
  z.object({ kind: z.literal("UnknownActor"), actor: z.string() }),
  z.object({ kind: z.literal("DuplicateActor"), actor: z.string() }),
  z.object({ kind: z.literal("UnknownSkill") }),
  z.object({ kind: z.literal("InvalidSkillId") }),
  z.object({
    kind: z.literal("Schedule"),
    problem: z.enum(["RunOutsidePass", "NestedPass", "EndOutsidePass", "UnclosedPass"]),
  }),
]);

export type CalcError = z.infer<typeof CalcErrorSchema>;

export const ErrorPayloadSchema = z.discriminatedUnion("source", [
  z.object({ source: z.literal("build"), error: BuildErrorSchema }),
  z.object({ source: z.literal("calc"), error: CalcErrorSchema }),
]);

export type ErrorPayload = z.infer<typeof ErrorPayloadSchema>;

export type Reply<T> =
  { readonly ok: true; readonly value: T } | { readonly ok: false; readonly error: ErrorPayload };

export interface EngineImpl {
  load(): Promise<Reply<EngineInfo>>;
  calculate(build: BuildText): Promise<Reply<CalcResult>>;
}
