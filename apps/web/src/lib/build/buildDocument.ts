import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";

export interface DocumentCharacter {
  readonly class: ClassInfo;
  readonly ascendancy: AscendancyInfo | null;
  readonly level: number;
}

export interface BuildDocument {
  readonly character: DocumentCharacter;
  readonly treeVersion: string;
  readonly nodes: readonly number[];
  readonly spec: readonly string[];
  readonly skills: readonly string[];
}

const ESCAPES: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&apos;",
};

export function xmlText(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ESCAPES[c] ?? c);
}

export function xmlAttributes(pairs: readonly (readonly [string, string | number])[]): string {
  return pairs.map(([name, value]) => ` ${name}="${xmlText(String(value))}"`).join("");
}

function element(name: string, attributes: string, children: readonly string[]): string[] {
  if (children.length === 0) return [`<${name}${attributes}/>`];
  return [`<${name}${attributes}>`, ...children.map((line) => `  ${line}`), `</${name}>`];
}

export function buildDocumentXml(document: BuildDocument): string {
  const { class: chosen, ascendancy, level } = document.character;
  const build = xmlAttributes([
    ["level", level],
    ["className", chosen.name],
    ["ascendClassName", ascendancy?.name ?? "None"],
    ["characterLevelAutoMode", "false"],
    ["mainSocketGroup", 1],
    ["targetVersion", "0_1"],
    ["viewMode", "TREE"],
  ]);
  const spec = xmlAttributes([
    ["treeVersion", document.treeVersion],
    ["classId", chosen.id],
    ["classInternalId", chosen.id],
    ["ascendClassId", ascendancy?.index ?? 0],
    ["ascendancyInternalId", ascendancy?.internalId ?? ""],
    ["secondaryAscendClassId", "nil"],
    ["masteryEffects", ""],
    ["nodes", document.nodes.join(",")],
  ]);
  const tree = element("Tree", ' activeSpec="1"', element("Spec", spec, document.spec));
  const skills = element(
    "Skills",
    ' activeSkillSet="1"',
    element("SkillSet", ' id="1"', document.skills),
  );
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    "<PathOfBuilding2>",
    `  <Build${build}/>`,
    ...[...tree, ...skills].map((line) => `  ${line}`),
    '  <Items activeItemSet="1">',
    '    <ItemSet id="1"/>',
    "  </Items>",
    '  <Config activeConfigSet="1">',
    '    <ConfigSet id="1"/>',
    "  </Config>",
    "</PathOfBuilding2>",
    "",
  ].join("\n");
}
