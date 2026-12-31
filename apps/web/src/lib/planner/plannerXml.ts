import type { PlannerImport } from "../../engine/contract.ts";
import {
  type DocumentCharacter,
  buildDocumentXml,
  xmlAttributes,
  xmlText,
} from "../build/buildDocument.ts";

const WEAPON_SETS = [1, 2, 3] as const;

function specChildren(planner: PlannerImport): string[] {
  const lines: string[] = [];
  for (const set of WEAPON_SETS) {
    const nodes = planner.weapon_sets.filter((entry) => entry.weapon_set === set);
    if (nodes.length === 0) continue;
    const ids = nodes.map((entry) => entry.node_id).join(",");
    lines.push(`<WeaponSet${String(set)}${xmlAttributes([["nodes", ids]])}/>`);
  }
  const attributeNodes = (attribute: string) =>
    planner.attribute_overrides
      .filter((entry) => entry.attribute === attribute)
      .map((entry) => entry.node_id)
      .join(",");
  lines.push(
    "<Sockets/>",
    "<Overrides>",
    ...planner.variant_overrides.map(
      (entry) =>
        `  <VariantOverride${xmlAttributes([
          ["nodeId", entry.node_id],
          ["effectId", entry.effect_id],
        ])}/>`,
    ),
    `  <AttributeOverride${xmlAttributes([
      ["strNodes", attributeNodes("Strength")],
      ["dexNodes", attributeNodes("Dexterity")],
      ["intNodes", attributeNodes("Intelligence")],
    ])}/>`,
    "</Overrides>",
  );
  const notes = planner.notes.filter((note) => note.text !== "");
  if (notes.length > 0) {
    lines.push(
      "<Notes>",
      ...notes.map(
        (note) =>
          `  <Note${xmlAttributes([["nodeId", note.node_id]])}>${xmlText(note.text)}</Note>`,
      ),
      "</Notes>",
    );
  }
  return lines;
}

function skillChildren(planner: PlannerImport): string[] {
  const group = xmlAttributes([
    ["enabled", "true"],
    ["includeInFullDPS", "false"],
    ["label", ""],
    ["set1", "true"],
    ["set2", "true"],
    ["set3", "true"],
    ["mainActiveSkill", 1],
    ["mainActiveSkillCalcs", 1],
  ]);
  return planner.groups.flatMap(({ gems }) => [
    `<Skill${group}>`,
    ...gems.map(
      (gem) =>
        `  <Gem${xmlAttributes([
          ["nameSpec", gem.name_spec],
          ["skillId", gem.skill_id],
          ["gemId", gem.gem_id],
          ["variantId", gem.variant_id],
          ["level", gem.level],
          ["quality", gem.quality],
          ["enabled", "true"],
          ["enableGlobal1", "true"],
          ["enableGlobal2", "true"],
          ["count", 1],
          ["corrupted", "false"],
        ])}/>`,
    ),
    "</Skill>",
  ]);
}

export function plannerBuildXml(
  planner: PlannerImport,
  character: DocumentCharacter,
  treeVersion: string,
): string {
  const ascendancy = character.ascendancy?.internalId ?? null;
  if (character.class.id !== planner.class || ascendancy !== planner.ascendancy) {
    throw new Error("the character is not the imported class and ascendancy");
  }
  return buildDocumentXml({
    character,
    treeVersion,
    nodes: planner.nodes,
    spec: specChildren(planner),
    skills: skillChildren(planner),
  });
}
