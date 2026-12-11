import type { EngineFailure } from "../../engine/EngineError.ts";
import type { BuildError, BuildFormat } from "../../engine/contract.ts";

export const NOT_DECODABLE =
  "This doesn't look like a Path of Building code. Check that you copied the whole code.";
export const NOT_READABLE_XML =
  "This isn't Path of Building XML that theory-craft can read. Check that you copied the whole file.";
export const ENGINE_DATA_FAILED =
  "The calculation engine couldn't start. Check your connection and reload.";
export const TOO_COMPLEX = "This build is too large or complex to import.";
export const CALCULATION_FAILED =
  "The build was read, but the calculation failed. You can try again or report the problem.";

function megabytes(bytes: number): string {
  return String(Math.round(bytes / (1024 * 1024)));
}

function describeBuildError(error: BuildError, format: BuildFormat, treeVersion: string): string {
  switch (error.kind) {
    case "CodeTooLarge":
    case "XmlTooLarge":
      return `This build is too large to import (over ${megabytes(error.max)} MB).`;
    case "UnsupportedTreeVersion":
      return `This build uses a passive tree version that isn't supported. Only ${treeVersion} is supported. Open it in Path of Building and convert the tree, then export again.`;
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
    case "Other":
      return format === "code" ? NOT_DECODABLE : NOT_READABLE_XML;
  }
}

/** Return the user-facing import error copy for an engine failure. */
export function describeImportFailure(
  failure: EngineFailure,
  format: BuildFormat,
  treeVersion: string,
): string {
  switch (failure.source) {
    case "data":
      return ENGINE_DATA_FAILED;
    case "build":
      return describeBuildError(failure.error, format, treeVersion);
    case "calc":
      return CALCULATION_FAILED;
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
