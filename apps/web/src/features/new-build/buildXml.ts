import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";
import { buildDocumentXml } from "../../lib/build/buildDocument.ts";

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

/** Return the XML of an empty build for `character`, with the class and ascendancy start nodes allocated. Throws `NewCharacterError` as `resolveCharacter` does. */
export function newBuildXml(
  character: NewCharacter,
  classes: readonly ClassInfo[],
  treeVersion: string,
): string {
  const resolved = resolveCharacter(character, classes);
  const { class: chosen, ascendancy } = resolved;
  const nodes = [chosen.startNode, ...(ascendancy === null ? [] : [ascendancy.startNode])].toSorted(
    (a, b) => a - b,
  );
  return buildDocumentXml({
    character: resolved,
    treeVersion,
    nodes,
    spec: ["<Sockets/>", "<Overrides/>"],
    skills: [],
  });
}
