import { z } from "zod";

export type BuildFormat = "code" | "xml";

export const MAX_CODE_BYTES = 2 * 1024 * 1024;
export const MAX_XML_BYTES = 16 * 1024 * 1024;

export interface BuildText {
  readonly format: BuildFormat;
  readonly text: string;
}

const stat = z.number().optional();
const flag = z.boolean().optional();

export const StatsSchema = z.object({
  ActiveMinionLimit: stat,
  AverageHit: stat,
  PvpAverageHit: stat,
  AverageDamage: stat,
  AverageBurstDamage: stat,
  PvpAverageDamage: stat,
  Speed: stat,
  WarcryCastTime: stat,
  ChannelTime: stat,
  HitSpeed: stat,
  ChannelTimeToTrigger: stat,
  TrapThrowingTime: stat,
  TrapCooldown: stat,
  MineLayingTime: stat,
  TrapThrowCount: stat,
  MineThrowCount: stat,
  TotemPlacementTime: stat,
  FiringRate: stat,
  ReloadTime: stat,
  PreEffectiveCritChance: stat,
  CritChance: stat,
  CritBifurcates: stat,
  CritMultiplier: stat,
  HitChance: stat,
  AccuracyHitChanceUncapped: stat,
  TotalDPS: stat,
  PvpTotalDPS: stat,
  TotalDot: stat,
  WithDotDPS: stat,
  BleedDPS: stat,
  CorruptingBloodDPS: stat,
  BleedDamage: stat,
  WithBleedDPS: stat,
  IgniteDPS: stat,
  IgniteDamage: stat,
  BurningGroundDPS: stat,
  WithIgniteDPS: stat,
  PoisonDPS: stat,
  CausticGroundDPS: stat,
  PoisonDamage: stat,
  WithPoisonDPS: stat,
  DecayDPS: stat,
  DecayInflictedTotal: stat,
  DecayUptimeRatio: stat,
  TotalDotDPS: stat,
  ImpaleDPS: stat,
  WithImpaleDPS: stat,
  CullingDPS: stat,
  ReservationDPS: stat,
  CombinedDPS: stat,
  CombinedAvg: stat,
  ExplodeChance: stat,
  CombinedAvgToMonsterLife: stat,
  Cooldown: stat,
  SealCooldown: stat,
  SealMax: stat,
  TimeMaxSeals: stat,
  AreaOfEffectRadiusMetres: stat,
  BrandAttachmentRangeMetre: stat,
  BrandTicks: stat,
  ManaCost: stat,
  ManaPercentCost: stat,
  ManaPerSecondCost: stat,
  ManaPercentPerSecondCost: stat,
  LifeCost: stat,
  LifePercentCost: stat,
  LifePerSecondCost: stat,
  LifePercentPerSecondCost: stat,
  ESCost: stat,
  ESPerSecondCost: stat,
  ESPercentPerSecondCost: stat,
  WardCost: stat,
  WardPercentCost: stat,
  WardPerSecondCost: stat,
  RageCost: stat,
  RagePerSecondCost: stat,
  SoulCost: stat,
  Str: stat,
  ReqStr: stat,
  Dex: stat,
  ReqDex: stat,
  Int: stat,
  ReqInt: stat,
  Devotion: stat,
  Tribute: stat,
  TotalEHP: stat,
  PvPTotalTakenHit: stat,
  PhysicalMaximumHitTaken: stat,
  LightningMaximumHitTaken: stat,
  FireMaximumHitTaken: stat,
  ColdMaximumHitTaken: stat,
  ChaosMaximumHitTaken: stat,
  MainHandAccuracy: stat,
  OffHandAccuracy: stat,
  Nightguard: stat,
  ReservedNightguard: stat,
  Spirit: stat,
  SpiritUnreserved: stat,
  SpiritUnreservedPercent: stat,
  Life: stat,
  "Spec:LifeInc": stat,
  LifeUnreserved: stat,
  LifeRecoverable: stat,
  LifeUnreservedPercent: stat,
  LifeRegenRecovery: stat,
  LifeLeechGainRate: stat,
  LifeLeechGainPerHit: stat,
  Mana: stat,
  "Spec:ManaInc": stat,
  ManaUnreserved: stat,
  ManaUnreservedPercent: stat,
  ManaRegenRecovery: stat,
  ManaLeechGainRate: stat,
  ManaLeechGainPerHit: stat,
  EnergyShield: stat,
  EnergyShieldRecoveryCap: stat,
  "Spec:EnergyShieldInc": stat,
  EnergyShieldRegenRecovery: stat,
  EnergyShieldLeechGainRate: stat,
  EnergyShieldLeechGainPerHit: stat,
  Ward: stat,
  WardRegenRecovery: stat,
  sharedGuardAbsorb: stat,
  Rage: stat,
  RageRegenRecovery: stat,
  TotalBuildDegen: stat,
  TotalNetRegen: stat,
  NetLifeRegen: stat,
  NetManaRegen: stat,
  NetWardRegen: stat,
  NetEnergyShieldRegen: stat,
  Evasion: stat,
  "Spec:EvasionInc": stat,
  EvadeChance: stat,
  MeleeEvadeChance: stat,
  ProjectileEvadeChance: stat,
  SpellEvadeChance: stat,
  SpellProjectileEvadeChance: stat,
  DeflectionRating: stat,
  DeflectChance: stat,
  Armour: stat,
  "Spec:ArmourInc": stat,
  PhysicalDamageReduction: stat,
  EffectiveBlockChance: stat,
  BlockChanceOverCap: stat,
  EffectiveSpellBlockChance: stat,
  SpellBlockChanceOverCap: stat,
  AttackDodgeChance: stat,
  AttackDodgeChanceOverCap: stat,
  SpellDodgeChance: stat,
  SpellDodgeChanceOverCap: stat,
  EffectiveSpellSuppressionChance: stat,
  SpellSuppressionChanceOverCap: stat,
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
  EffectiveMovementSpeedMod: stat,
  MovementSpeedWhileUsingSkill: stat,
  PresenceRadiusMetres: stat,
  FullDPS: stat,
  FullDotDPS: stat,
});

const ConditionsSchema = z.object({
  AverageBurstHits: stat,
  TriggerTime: stat,
  CritForks: stat,
  TotalPoisonDPS: stat,
  TotalIgniteDPS: stat,
  LifeRecovery: stat,
  ManaRecovery: stat,
  EnergyShieldRecovery: stat,
  WardRecovery: stat,
  ChaosInoculation: flag,
  ManaHasCost: flag,
  ManaPercentHasCost: flag,
  ManaPerSecondHasCost: flag,
  ManaPercentPerSecondHasCost: flag,
  LifeHasCost: flag,
  LifePercentHasCost: flag,
  LifePerSecondHasCost: flag,
  LifePercentPerSecondHasCost: flag,
  ESHasCost: flag,
  ESPerSecondHasCost: flag,
  ESPercentPerSecondHasCost: flag,
  WardHasCost: flag,
  WardPercentHasCost: flag,
  WardPerSecondHasCost: flag,
  RageHasCost: flag,
  RagePerSecondHasCost: flag,
  SoulHasCost: flag,
  CappingES: flag,
  noSplitEvade: flag,
  splitEvade: flag,
  enemyHasSpellBlock: flag,
  showTotalDotDPS: flag,
  PreciseTechnique: flag,
});

export const OutputSchema = z.object({ ...StatsSchema.shape, ...ConditionsSchema.shape });

export type Output = z.infer<typeof OutputSchema>;
export type NumericOutputKey = keyof z.infer<typeof StatsSchema>;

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
  /** The engine's mechanic id, set only when an engine `Unsupported` diagnostic is the source. */
  mechanic: z.string().optional(),
});

export type Diagnostic = z.infer<typeof DiagnosticSchema>;

/** A passive node the active spec has allocated; `weaponSet` is its weapon set's number, or
 * `null` when it is allocated for both sets (PoB `allocMode` 0). */
export const AllocatedNodeSchema = z
  .strictObject({
    node: z.number().int().nonnegative(),
    weaponSet: z.number().int().positive().nullable(),
  })
  .readonly();

export type AllocatedNode = z.infer<typeof AllocatedNodeSchema>;

export const CalcResultSchema = z.object({
  output: OutputSchema,
  diagnostics: z.array(DiagnosticSchema),
  /** The main skill's true PoB `skillFlags` after the calculation pass, ascending; may be empty. */
  skillFlags: z.array(z.string()).readonly(),
  /** Ascending by node id, class and ascendancy starts included; unknown ids and nodes PoB
   * deallocates on load (unconnected, or a required variant not chosen) are left out. */
  allocatedNodes: z.array(AllocatedNodeSchema).readonly(),
  timings: z.object({ totalMs: z.number().nonnegative() }),
});

export type CalcResult = z.infer<typeof CalcResultSchema>;

export const StatDeltaSchema = z
  .strictObject({ stat: z.string(), base: z.number(), compare: z.number() })
  .readonly();

export type StatDelta = z.infer<typeof StatDeltaSchema>;

export const ComparisonSchema = z.object({
  deltas: z.array(StatDeltaSchema).readonly(),
  result: CalcResultSchema,
});

export type Comparison = z.infer<typeof ComparisonSchema>;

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

export type TreeEdit =
  | { readonly kind: "alloc"; readonly node: number }
  | { readonly kind: "dealloc"; readonly node: number }
  | { readonly kind: "setVariant"; readonly node: number; readonly effect: number };

export const TreeOpSchema = z.discriminatedUnion("op", [
  z.strictObject({ op: z.literal("alloc"), node_id: nodeId }).readonly(),
  z.strictObject({ op: z.literal("dealloc"), node_id: nodeId }).readonly(),
  z.strictObject({ op: z.literal("set_variant"), node_id: nodeId, effect_id: nodeId }).readonly(),
]);

export type TreeOp = z.infer<typeof TreeOpSchema>;

export const TreeOpsSchema = z.strictObject({ ops: z.array(TreeOpSchema).readonly() }).readonly();

export type TreeOps = z.infer<typeof TreeOpsSchema>;

export const TreePathSchema = z
  .strictObject({ path: z.array(nodeId).readonly().nullable() })
  .readonly();

export type TreePath = z.infer<typeof TreePathSchema>;

export type TreeChange =
  TreeEdit | { readonly kind: "setAscendancy"; readonly ascendancy: string | null };

export const TreeXmlSchema = z.strictObject({ xml: z.string().min(1) }).readonly();

export type TreeXml = z.infer<typeof TreeXmlSchema>;

export const TreeVariantSchema = z.strictObject({ variant: nodeId.nullable() }).readonly();

export type TreeVariant = z.infer<typeof TreeVariantSchema>;

export const TreeSpecSchema = z
  .strictObject({
    classId: z.number().int().nonnegative(),
    ascendancy: z.string().min(1).nullable(),
  })
  .readonly();

export type TreeSpec = z.infer<typeof TreeSpecSchema>;

export const ConfigValueSchema = z.union([z.number(), z.string(), z.boolean()]);

export type ConfigValue = z.infer<typeof ConfigValueSchema>;

export const CONFIG_GATE_KINDS = [
  "Node",
  "Option",
  "Cond",
  "MinionCond",
  "EnemyCond",
  "Mult",
  "EnemyMult",
  "Stat",
  "EnemyStat",
  "TagType",
  "Flag",
  "PlayerFlag",
  "MinionFlag",
  "Mod",
  "Skill",
  "SkillType",
  "SkillFlag",
  "SkillData",
  "GemFamily",
] as const;

const ConfigGateSchema = z
  .strictObject({ kind: z.enum(CONFIG_GATE_KINDS), names: z.array(z.string()).readonly() })
  .readonly();

export type ConfigGate = z.infer<typeof ConfigGateSchema>;

const ConfigControlSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.enum(["check", "count", "countAllowZero", "integer", "float", "text"]),
  }),
  z.strictObject({
    kind: z.literal("list"),
    items: z
      .array(z.strictObject({ label: z.string(), value: ConfigValueSchema }).readonly())
      .readonly(),
  }),
]);

export type ConfigControl = z.infer<typeof ConfigControlSchema>;

const ConfigOptionSchema = z
  .strictObject({
    kind: z.literal("option"),
    var: z.string().min(1),
    label: z.string(),
    help: z.string().nullable(),
    control: ConfigControlSchema.readonly(),
    defaultValue: ConfigValueSchema,
    defaultPlaceholder: z.number().nullable(),
    gates: z.array(ConfigGateSchema).readonly(),
    legacy: z.boolean(),
    hideIfInvalid: z.boolean(),
  })
  .readonly();

export type ConfigOption = z.infer<typeof ConfigOptionSchema>;

const ConfigLabelSchema = z
  .strictObject({
    kind: z.literal("label"),
    text: z.string(),
    gates: z.array(ConfigGateSchema).readonly(),
  })
  .readonly();

const ConfigSectionSchema = z
  .strictObject({
    title: z.string().min(1),
    column: z.number().int().positive(),
    entries: z.array(z.union([ConfigOptionSchema, ConfigLabelSchema])).readonly(),
  })
  .readonly();

export type ConfigSection = z.infer<typeof ConfigSectionSchema>;

export const ConfigSectionListSchema = z.array(ConfigSectionSchema).readonly();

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

export const OP_FAULTS = [
  "UnknownNode",
  "NotAllocatable",
  "Locked",
  "AlreadyAllocated",
  "Unsettled",
  "NotAdjacent",
  "NotAllocated",
  "HasDependents",
  "InvalidModLine",
  "InvalidConfigKey",
  "NoItemSet",
  "UnknownSlot",
  "EmptySlot",
  "UnknownVariant",
  "NoPath",
  "WeaponSetBranch",
  "Unmodelled",
  "UnknownAscendancy",
] as const;

export type OpFault = (typeof OP_FAULTS)[number];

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
  z.strictObject({ kind: z.literal("InvalidOp"), fault: z.enum(OP_FAULTS) }),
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
  configOptions(): Promise<Reply<readonly ConfigSection[]>>;
  calculate(build: BuildText): Promise<Reply<CalcResult>>;
  tree(): Promise<Reply<unknown>>;
  editTree(xml: string, edit: TreeEdit): Promise<Reply<TreeOps>>;
  treePath(xml: string, node: number): Promise<Reply<TreePath>>;
  editXml(xml: string, edits: readonly TreeChange[]): Promise<Reply<TreeXml>>;
  treeVariant(xml: string, node: number): Promise<Reply<TreeVariant>>;
  treeSpec(xml: string): Promise<Reply<TreeSpec>>;
  diff(base: string, candidate: string): Promise<Reply<Comparison>>;

  explain(build: BuildText, stat: NumericOutputKey): Promise<Reply<Breakdown>>;
}
