import type { BuildFormat } from "../../engine/contract.ts";

const CODE = /^[A-Za-z0-9+/_-]{20,}=*$/;
const XML = /^(<\?xml[^>]*\?>\s*)?<PathOfBuilding2[\s/>]/;

export function pastedBuildFormat(text: string): BuildFormat | undefined {
  const trimmed = text.trim();
  if (XML.test(trimmed)) return "xml";
  return CODE.test(trimmed) ? "code" : undefined;
}

export function isTextField(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target.closest("input, textarea, select") !== null)
  );
}
