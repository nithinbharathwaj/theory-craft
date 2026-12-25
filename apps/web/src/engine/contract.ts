import { z } from "zod";

export type BuildFormat = "code" | "xml";

export const MAX_CODE_BYTES = 2 * 1024 * 1024;
export const MAX_XML_BYTES = 16 * 1024 * 1024;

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
    "pruned-nodes",
    "non-finite-stat",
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

export const ContributionSchema = z
  .strictObject({
    term: z.enum(["Value", "Maximum", "Extra", "Total", "Conversion"]),
    kind: z.enum(["Base", "Inc", "More", "Override"]),
    value: z.number(),
    source: z.string().nullable(),
    sourceName: z.string().nullable(),
    tags: z.array(z.string()).readonly(),
  })
  .readonly();

export type Contribution = z.infer<typeof ContributionSchema>;

export const BreakdownSchema = z.array(ContributionSchema).readonly().nullable();

export type Breakdown = z.infer<typeof BreakdownSchema>;

export const EngineInfoSchema = z.object({
  kind: z.literal("wasm"),
  pobCommit: z.string(),
  treeVersion: z.string(),
});

export type EngineInfo = z.infer<typeof EngineInfoSchema>;

const nodeId = z.number().int().nonnegative();

export const AscendancyInfoSchema = z
  .strictObject({
    index: z.number().int().positive(),
    internalId: z.string().min(1),
    name: z.string().min(1),
    startNode: nodeId,
    replaces: z.string().nullable(),
  })
  .readonly();

export type AscendancyInfo = z.infer<typeof AscendancyInfoSchema>;

export const ClassInfoSchema = z
  .strictObject({
    id: z.number().int().nonnegative(),
    name: z.string().min(1),
    base: z.strictObject({ str: z.number(), dex: z.number(), int: z.number() }).readonly(),
    startNode: nodeId,
    ascendancies: z.array(AscendancyInfoSchema).readonly(),
  })
  .readonly();

export type ClassInfo = z.infer<typeof ClassInfoSchema>;

export const ClassListSchema = z.array(ClassInfoSchema).readonly();

const COUNTERS = [
  "ScheduleSteps",
  "ModEvals",
  "Iterations",
  "Memory",
  "InflateBytes",
  "XmlNodes",
  "ParsedLines",
] as const;

const limit = z.strictObject({ max: z.number() });
const field = z.strictObject({ element: z.string(), field: z.string() });
const budgetExceeded = z.strictObject({
  kind: z.literal("BudgetExceeded"),
  stage: z.string(),
  counter: z.enum(COUNTERS),
});
const other = z.strictObject({ kind: z.literal("Other"), message: z.string() });

export const BuildErrorSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("CodeTooLarge"), len: z.number(), max: z.number() }),
  z.strictObject({ kind: z.literal("Corrupt") }),
  z.strictObject({ kind: z.literal("Truncated") }),
  limit.extend({ kind: z.literal("XmlTooLarge") }),
  z.strictObject({ kind: z.literal("OutOfMemory") }),
  z.strictObject({ kind: z.literal("InvalidUtf8") }),
  z.strictObject({
    kind: z.literal("Xml"),
    fault: z.enum(["CloseWithoutOpen", "MismatchedClose", "Unclosed", "MissingRoot"]),
  }),
  limit.extend({ kind: z.literal("TooDeep") }),
  limit.extend({ kind: z.literal("TooManyElements") }),
  limit.extend({ kind: z.literal("TooManyAttributes") }),
  limit.extend({ kind: z.literal("FieldTooLarge") }),
  limit.extend({ kind: z.literal("TextTooLarge") }),
  limit.extend({ kind: z.literal("TreeTooLarge") }),
  z.strictObject({ kind: z.literal("NotABuild") }),
  z.strictObject({ kind: z.literal("MissingElement"), element: z.string() }),
  field.extend({ kind: z.literal("MissingField") }),
  field.extend({ kind: z.literal("InvalidField") }),
  z.strictObject({ kind: z.literal("UnsupportedTreeVersion") }),
  z.strictObject({ kind: z.literal("Unsupported"), feature: z.string() }),
  budgetExceeded,
  other,
]);

export type BuildError = z.infer<typeof BuildErrorSchema>;

const InvalidBuildSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("TreeUnavailable"), version: z.string() }),
  z.strictObject({ kind: z.literal("UnknownClass"), class: z.number() }),
  z.strictObject({ kind: z.literal("UnknownAscendancy") }),
  z.strictObject({ kind: z.literal("InactiveSpecClass"), index: z.number() }),
  z.strictObject({ kind: z.literal("InactiveSpecTree"), index: z.number() }),
  other,
]);

const staged = z.strictObject({ stage: z.string() });

export const CalcErrorSchema = z.discriminatedUnion("kind", [
  budgetExceeded,
  z.strictObject({ kind: z.literal("ModDb"), stage: z.string().nullable() }),
  staged.extend({ kind: z.literal("UndeclaredWrite"), family: z.string() }),
  staged.extend({ kind: z.literal("WrongKind"), stat: z.string(), expected: z.string() }),
  staged.extend({ kind: z.literal("NotANumber"), stat: z.string() }),
  z.strictObject({ kind: z.literal("Projection") }),
  z.strictObject({ kind: z.literal("UnknownActor"), actor: z.string() }),
  z.strictObject({ kind: z.literal("DuplicateActor"), actor: z.string() }),
  z.strictObject({ kind: z.literal("UnknownSkill") }),
  z.strictObject({ kind: z.literal("InvalidSkillId") }),
  z.strictObject({ kind: z.literal("InvalidBuild"), build: InvalidBuildSchema }),
  z.strictObject({ kind: z.literal("MissingData"), table: z.string(), key: z.string() }),
  staged.extend({ kind: z.literal("ModSource") }),
  z.strictObject({ kind: z.literal("LuaTable") }),
  z.strictObject({
    kind: z.literal("Schedule"),
    problem: z.enum(["RunOutsidePass", "NestedPass", "EndOutsidePass", "UnclosedPass"]),
  }),
  other,
]);

export type CalcError = z.infer<typeof CalcErrorSchema>;

export const DataErrorSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.enum([
      "ManifestTooLarge",
      "ManifestSyntax",
      "Manifest",
      "MissingFile",
      "Digest",
      "Records",
      "Record",
      "TreeVersion",
      "Count",
      "Other",
    ]),
    message: z.string(),
  }),
  z.strictObject({ kind: z.literal("NotBytes"), path: z.string() }),
]);

export type DataError = z.infer<typeof DataErrorSchema>;

export const FetchErrorSchema = z.strictObject({ kind: z.literal("Fetch"), path: z.string() });

export type FetchError = z.infer<typeof FetchErrorSchema>;

function errorPayloadSchema<D extends z.ZodType>(data: D) {
  return z.discriminatedUnion("source", [
    z.strictObject({ source: z.literal("data"), error: data }),
    z.strictObject({ source: z.literal("build"), error: BuildErrorSchema }),
    z.strictObject({ source: z.literal("calc"), error: CalcErrorSchema }),
  ]);
}

export const EngineErrorPayloadSchema = errorPayloadSchema(DataErrorSchema);

export const ErrorPayloadSchema = errorPayloadSchema(z.union([DataErrorSchema, FetchErrorSchema]));

export type ErrorPayload = z.infer<typeof ErrorPayloadSchema>;

export type Reply<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: ErrorPayload }
  | { readonly ok: false; readonly violation: string };

export interface EngineImpl {
  load(): Promise<Reply<EngineInfo>>;
  classes(): Promise<Reply<readonly ClassInfo[]>>;
  calculate(build: BuildText): Promise<Reply<CalcResult>>;
  explain(build: BuildText, stat: NumericOutputKey): Promise<Reply<Breakdown>>;
}
