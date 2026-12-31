import type { EngineFailure } from "../../engine/EngineError.ts";
import type { BuildError, BuildFormat, CalcError } from "../../engine/contract.ts";

export const NOT_DECODABLE =
  "This doesn't look like a Path of Building code. Check that you copied the whole code.";
export const NOT_READABLE_XML =
  "This isn't Path of Building XML that theory-craft can read. Check that you copied the whole file.";
export const ENGINE_DATA_FAILED =
  "The calculation engine couldn't start. Check your connection and reload.";
export const TOO_COMPLEX = "This build is too large or complex to import.";
export const CALCULATION_FAILED =
  "The build was read, but the calculation failed. You can try again or report the problem.";

const CONVERT_TREE =
  "Open it in the current Path of Building, convert the tree, then export it again.";
const OLDER_OR_NEWER =
  "If the build is older, open it in the current Path of Building, convert the tree, then export it again. If it's newer, support is coming.";

function megabytes(bytes: number): string {
  return String(Math.round(bytes / (1024 * 1024)));
}

function parseTreeVersion(version: string): readonly [number, number] | undefined {
  const match = /^(\d+)_(\d+)$/.exec(version);
  if (match?.[1] === undefined || match[2] === undefined) return undefined;
  return [Number(match[1]), Number(match[2])];
}

function treeAge(version: string, supported: string | undefined): "older" | "newer" | "unknown" {
  const build = parseTreeVersion(version);
  const site = supported === undefined ? undefined : parseTreeVersion(supported);
  if (build === undefined || site === undefined) return "unknown";
  const order = build[0] - site[0] || build[1] - site[1];
  if (order < 0) return "older";
  return order > 0 ? "newer" : "unknown";
}

function supportedClause(supported: string | undefined): string {
  return supported === undefined ? "" : `; it currently supports passive tree ${supported}`;
}

function describeTreeUnavailable(version: string, supported: string | undefined): string {
  const head =
    supported === undefined
      ? `This build uses passive tree ${version}, which theory-craft doesn't support.`
      : `This build uses passive tree ${version}, and theory-craft currently supports passive tree ${supported}.`;
  switch (treeAge(version, supported)) {
    case "older":
      return `${head} ${CONVERT_TREE}`;
    case "newer":
      return `${head} Support for passive tree ${version} is coming.`;
    case "unknown":
      return `${head} ${OLDER_OR_NEWER}`;
  }
}

function describeTreeVersionUnknown(supported: string | undefined): string {
  return `This build uses a passive tree version theory-craft doesn't support${supportedClause(supported)}. ${OLDER_OR_NEWER}`;
}

function describeInactiveSpecTree(supported: string | undefined): string {
  return `Another passive tree in this build uses a tree version theory-craft doesn't support${supportedClause(supported)}. Open the build in the current Path of Building, convert or delete that tree, then export it again.`;
}

function describeCalcError(error: CalcError, supported: string | undefined): string {
  if (error.kind !== "InvalidBuild") return CALCULATION_FAILED;
  switch (error.build.kind) {
    case "TreeUnavailable":
      return describeTreeUnavailable(error.build.version, supported);
    case "InactiveSpecTree":
      return describeInactiveSpecTree(supported);
    case "UnknownClass":
    case "UnknownAscendancy":
    case "InactiveSpecClass":
    case "Other":
      return CALCULATION_FAILED;
  }
}

function describeBuildError(
  error: BuildError,
  format: BuildFormat,
  treeVersion: string | undefined,
): string {
  switch (error.kind) {
    case "CodeTooLarge":
    case "XmlTooLarge":
      return `This build is too large to import (over ${megabytes(error.max)} MB).`;
    case "UnsupportedTreeVersion":
      return describeTreeVersionUnknown(treeVersion);
    case "Unsupported":
      return `theory-craft can't read this build yet: it uses ${error.feature}.`;
    case "MissingElement":
    case "MissingField":
    case "InvalidField":
      return `This build is missing information theory-craft needs (${error.element}). Export it again from Path of Building.`;
    case "BudgetExceeded":
      return TOO_COMPLEX;
    case "Corrupt":
    case "Truncated":
    case "OutOfMemory":
    case "InvalidUtf8":
    case "Xml":
    case "TooDeep":
    case "TooManyElements":
    case "TooManyAttributes":
    case "FieldTooLarge":
    case "TextTooLarge":
    case "TreeTooLarge":
    case "NotABuild":
    case "InvalidPlanner":
    case "Other":
      return format === "code" ? NOT_DECODABLE : NOT_READABLE_XML;
  }
}

/** Return the user-facing import error copy for an engine failure. */
export function describeImportFailure(
  failure: EngineFailure,
  format: BuildFormat,
  treeVersion: string | undefined,
): string {
  switch (failure.source) {
    case "data":
      return ENGINE_DATA_FAILED;
    case "build":
      return describeBuildError(failure.error, format, treeVersion);
    case "calc":
      return describeCalcError(failure.error, treeVersion);
    case "worker":
      switch (failure.kind) {
        case "timeout":
          return "The calculation took longer than 10 seconds and was stopped.";
        case "load-timeout":
          return ENGINE_DATA_FAILED;
        case "crashed":
          return "The calculation engine crashed and was restarted. Your build is safe; results may be missing.";
        case "invalid-response":
          return CALCULATION_FAILED;
      }
  }
}

/** Guess a pasted build's format: `xml` if it starts with `<`, else `code`; `undefined` if blank. */
export function detectFormat(text: string): BuildFormat | undefined {
  const trimmed = text.trimStart();
  if (trimmed === "") return undefined;
  return trimmed.startsWith("<") ? "xml" : "code";
}
