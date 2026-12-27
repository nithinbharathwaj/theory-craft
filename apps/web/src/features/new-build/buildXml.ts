import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";

export interface NewCharacter {
  readonly classId: number;
  readonly ascendancy: string | null;
  readonly level: number;
}

export interface ResolvedCharacter {
  readonly class: ClassInfo;
  readonly ascendancy: AscendancyInfo | null;
  readonly level: number;
}

const ESCAPES: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&apos;",
};

function attributes(pairs: readonly (readonly [string, string | number])[]): string {
  return pairs
    .map(([name, value]) => {
      const escaped = String(value).replace(/[&<>"']/g, (c) => ESCAPES[c] ?? c);
      return ` ${name}="${escaped}"`;
    })
    .join("");
}

export class NewCharacterError extends Error {
  override readonly name = "NewCharacterError";
}

/** Throw `NewCharacterError` unless `level` is a whole number from 1 to 100. */
export function checkLevel(level: number): void {
  if (!Number.isInteger(level) || level < 1 || level > 100) {
    throw new NewCharacterError(`level ${String(level)} is not a whole number from 1 to 100`);
  }
}

/** Look up the class and ascendancy of `character` in `classes`. Throws `NewCharacterError` for an unknown choice or a bad level. */
export function resolveCharacter(
  character: NewCharacter,
  classes: readonly ClassInfo[],
): ResolvedCharacter {
  const { level } = character;
  checkLevel(level);
  const found = classes.find((c) => c.id === character.classId);
  if (found === undefined) {
    throw new NewCharacterError(`class ${String(character.classId)} is not in the data`);
  }
  if (character.ascendancy === null) return { class: found, ascendancy: null, level };
  const ascendancy = found.ascendancies.find((a) => a.internalId === character.ascendancy);
  if (ascendancy === undefined) {
    throw new NewCharacterError(
      `ascendancy ${character.ascendancy} is not one of the ${found.name}'s`,
    );
  }
  return { class: found, ascendancy, level };
}

/** The class start node and any ascendancy start node of the character, ascending. */
export function startNodes({ class: chosen, ascendancy }: ResolvedCharacter): readonly number[] {
  return [chosen.startNode, ...(ascendancy === null ? [] : [ascendancy.startNode])].toSorted(
    (a, b) => a - b,
  );
}

/** Return the XML of an empty build for `character`, with the class and ascendancy start nodes allocated. Throws `NewCharacterError` as `resolveCharacter` does. */
export function newBuildXml(
  character: NewCharacter,
  classes: readonly ClassInfo[],
  treeVersion: string,
): string {
  const resolved = resolveCharacter(character, classes);
  const { class: chosen, ascendancy, level } = resolved;
  const nodes = startNodes(resolved).join(",");
  const build = attributes([
    ["level", level],
    ["className", chosen.name],
    ["ascendClassName", ascendancy?.name ?? "None"],
    ["characterLevelAutoMode", "false"],
    ["mainSocketGroup", 1],
    ["targetVersion", "0_1"],
    ["viewMode", "TREE"],
  ]);
  const spec = attributes([
    ["treeVersion", treeVersion],
    ["classId", chosen.id],
    ["classInternalId", chosen.id],
    ["ascendClassId", ascendancy?.index ?? 0],
    ["ascendancyInternalId", ascendancy?.internalId ?? ""],
    ["secondaryAscendClassId", "nil"],
    ["masteryEffects", ""],
    ["nodes", nodes],
  ]);
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    "<PathOfBuilding2>",
    `  <Build${build}/>`,
    '  <Tree activeSpec="1">',
    `    <Spec${spec}>`,
    "      <Sockets/>",
    "      <Overrides/>",
    "    </Spec>",
    "  </Tree>",
    '  <Skills activeSkillSet="1">',
    '    <SkillSet id="1"/>',
    "  </Skills>",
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
