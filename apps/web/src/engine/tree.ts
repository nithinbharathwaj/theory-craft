import { z } from "zod";

import {
  buildTreeModel,
  type NodeKind,
  type TreeEdge,
  type TreeModel,
  type TreeNode,
} from "../features/tree/render/model.ts";

export const TREE_PAYLOAD_VERSION = 1;

const id = z.number().int().nonnegative();
const text = z.string().min(1);

const RawNodeSchema = z.object({
  id,
  x: z.number(),
  y: z.number(),
  angle: z.number(),
  group: id,
  kind: z.enum([
    "normal",
    "attribute",
    "notable",
    "keystone",
    "jewelSocket",
    "onlyImage",
    "ascendancyStart",
    "classStart",
  ]),
  name: z.string(),
  ascendancy: text.nullable(),
  icon: text.nullable(),
  nodeOverlay: z.object({ alloc: text, path: text, unalloc: text }).nullable(),
  activeEffectImage: text.nullable(),
  unlockConstraint: z.array(id),
  classesStart: z.array(text),
  variants: z.array(
    z.object({ effectId: id, name: z.string().nullable(), stats: z.array(z.string()) }),
  ),
  variantRequirement: z.object({ node: id, effect: id.nullable() }).nullable(),
  stats: z.array(z.string()),
});

type RawNode = z.infer<typeof RawNodeSchema>;

const RawEdgeSchema = z.discriminatedUnion("shape", [
  z.object({ shape: z.literal("line"), from: id, to: id }),
  z.object({
    shape: z.literal("arc"),
    from: id,
    to: id,
    centre: z.tuple([z.number(), z.number()]),
    radius: z.number().positive(),
    start: z.number(),
    sweep: z.number(),
  }),
]);

type RawEdge = z.infer<typeof RawEdgeSchema>;

const RawTreeSchema = z.object({
  version: z.literal(TREE_PAYLOAD_VERSION),
  nodes: z.array(RawNodeSchema).min(1),
  groups: z.array(z.object({ id, x: z.number(), y: z.number() })),
  edges: z.array(RawEdgeSchema),
});

function kindOf(raw: RawNode): NodeKind {
  const inAscendancy = raw.ascendancy !== null;
  switch (raw.kind) {
    case "normal":
      return inAscendancy ? "ascendancySmall" : "small";
    case "notable":
      return inAscendancy ? "ascendancyNotable" : "notable";
    case "onlyImage":
      return "centreArt";
    case "attribute":
    case "keystone":
    case "jewelSocket":
    case "ascendancyStart":
    case "classStart":
      return raw.kind;
  }
}

function toNode(raw: RawNode): TreeNode {
  const kind = kindOf(raw);
  return {
    id: raw.id,
    position: { x: raw.x, y: raw.y },
    kind,
    hasEffectArt: raw.activeEffectImage !== null && kind !== "centreArt",
    group: raw.group,
    name: raw.name,
    ascendancy: raw.ascendancy,
    art: { icon: raw.icon, overlay: raw.nodeOverlay, effect: raw.activeEffectImage },
    unlockConstraint: raw.unlockConstraint,
    classes: raw.classesStart,
    variants: raw.variants,
    variantRequirement: raw.variantRequirement,
    stats: raw.stats,
  };
}

function toEdge(raw: RawEdge): TreeEdge {
  if (raw.shape === "line") return { shape: "line", from: raw.from, to: raw.to };
  const [x, y] = raw.centre;
  return {
    shape: "arc",
    from: raw.from,
    to: raw.to,
    arc: { centre: { x, y }, radius: raw.radius, start: raw.start, sweep: raw.sweep },
  };
}

export const TreeSchema: z.ZodType<TreeModel> = RawTreeSchema.transform((raw) =>
  buildTreeModel(
    raw.nodes.map(toNode),
    raw.edges.map(toEdge),
    raw.groups.map((group) => ({ id: group.id, centre: { x: group.x, y: group.y } })),
  ),
);
