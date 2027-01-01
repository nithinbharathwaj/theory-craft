import type { ConfigValue } from "../../engine/contract.ts";

export interface SavedConfig {
  readonly inputs: ReadonlyMap<string, ConfigValue>;
  readonly placeholders: ReadonlyMap<string, number>;
}

export class ConfigXmlError extends Error {
  override readonly name = "ConfigXmlError";
}

function parse(xml: string): XMLDocument {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) {
    throw new ConfigXmlError("the build XML does not parse");
  }
  return doc;
}

function children(parent: Element, name: string): Element[] {
  return Array.from(parent.children).filter((child) => child.tagName === name);
}

function activeSet(doc: XMLDocument): Element | undefined {
  const config = doc.documentElement.getElementsByTagName("Config")[0];
  if (config === undefined) return undefined;
  const sets = children(config, "ConfigSet");
  const requested = Number(config.getAttribute("activeConfigSet") ?? "1");
  return sets.find((set) => Number(set.getAttribute("id")) === requested) ?? sets[0];
}

function inputValue(entry: Element): ConfigValue | undefined {
  const number = entry.getAttribute("number");
  if (number !== null) {
    const value = Number(number);
    return number.trim() === "" || Number.isNaN(value) ? undefined : value;
  }
  return entry.getAttribute("string") ?? boolean(entry.getAttribute("boolean"));
}

function boolean(text: string | null): boolean | undefined {
  return text === null ? undefined : text === "true";
}

export function readConfig(xml: string): SavedConfig {
  const inputs = new Map<string, ConfigValue>();
  const placeholders = new Map<string, number>();
  const set = activeSet(parse(xml));
  for (const entry of set === undefined ? [] : Array.from(set.children)) {
    const name = entry.getAttribute("name");
    if (name === null) continue;
    const value = inputValue(entry);
    if (entry.tagName === "Input") {
      if (value === undefined) inputs.delete(name);
      else inputs.set(name, value);
    } else if (entry.tagName === "Placeholder") {
      if (typeof value === "number") placeholders.set(name, value);
      else if (typeof value === "string") inputs.set(name, value);
    }
  }
  return { inputs, placeholders };
}

function ensureActiveSet(doc: XMLDocument): Element {
  const found = activeSet(doc);
  if (found !== undefined) return found;
  const root = doc.documentElement;
  const config =
    root.getElementsByTagName("Config")[0] ?? root.appendChild(doc.createElement("Config"));
  config.setAttribute("activeConfigSet", "1");
  const set = doc.createElement("ConfigSet");
  set.setAttribute("id", "1");
  return config.appendChild(set);
}

function attribute(value: ConfigValue): string {
  if (typeof value === "number") return "number";
  return typeof value === "string" ? "string" : "boolean";
}

export function writeConfigInputs(
  xml: string,
  changes: ReadonlyMap<string, ConfigValue | undefined>,
): string {
  const doc = parse(xml);
  const set = ensureActiveSet(doc);
  for (const entry of children(set, "Input")) {
    const name = entry.getAttribute("name");
    if (name !== null && changes.has(name)) entry.remove();
  }
  for (const [name, value] of changes) {
    if (value === undefined) continue;
    const entry = doc.createElement("Input");
    entry.setAttribute("name", name);
    entry.setAttribute(attribute(value), String(value));
    set.appendChild(entry);
  }
  return new XMLSerializer().serializeToString(doc);
}
