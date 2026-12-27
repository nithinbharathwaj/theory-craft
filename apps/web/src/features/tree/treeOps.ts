import type { AscendancyInfo, ClassInfo, TreeOp } from "../../engine/contract.ts";
import type { TreeModel, TreeNode } from "./render/model.ts";

export class TreeXmlError extends Error {
  override readonly name = "TreeXmlError";
}

const ATTRIBUTE_LISTS = ["strNodes", "dexNodes", "intNodes"] as const;

function children(parent: Element, name: string): Element[] {
  return Array.from(parent.children).filter((child) => child.tagName === name);
}

function readList(element: Element, name: string): number[] {
  const value = element.getAttribute(name) ?? "";
  return value === "" ? [] : value.split(",").map(Number);
}

function writeList(element: Element, name: string, ids: readonly number[]): void {
  element.setAttribute(name, ids.join(","));
}

function without(element: Element, name: string, id: number): void {
  const ids = readList(element, name);
  if (ids.includes(id))
    writeList(
      element,
      name,
      ids.filter((other) => other !== id),
    );
}

function activeSpec(doc: Document): Element {
  const tree = children(doc.documentElement, "Tree")[0];
  const specs = tree === undefined ? [] : children(tree, "Spec");
  const requested = Math.trunc(Number(tree?.getAttribute("activeSpec") ?? "1"));
  const index = Math.min(Number.isFinite(requested) ? Math.max(1, requested) : 1, specs.length);
  const spec = specs[index - 1];
  if (spec === undefined) throw new TreeXmlError("the build has no passive spec");
  return spec;
}

function child(parent: Element, name: string): Element {
  const found = children(parent, name)[0];
  if (found !== undefined) return found;
  const created = parent.ownerDocument.createElement(name);
  parent.appendChild(created);
  return created;
}

class SpecEditor {
  readonly #spec: Element;
  readonly #nodes: ReadonlyMap<number, TreeNode>;

  constructor(spec: Element, model: TreeModel) {
    this.#spec = spec;
    this.#nodes = new Map(model.nodes.map((node) => [node.id, node]));
  }

  apply(op: TreeOp): void {
    switch (op.op) {
      case "alloc":
        this.#alloc(op.node_id);
        return;
      case "dealloc":
        this.#dealloc(op.node_id);
        return;
      case "set_variant":
        this.#setVariant(op.node_id, op.effect_id);
        return;
    }
  }

  #node(id: number): TreeNode {
    const node = this.#nodes.get(id);
    if (node === undefined) throw new TreeXmlError(`the passive tree has no node ${String(id)}`);
    return node;
  }

  get #overrides(): Element {
    return child(this.#spec, "Overrides");
  }

  #variantOverrides(id: number): Element[] {
    return children(this.#overrides, "VariantOverride").filter(
      (o) => Number(o.getAttribute("nodeId")) === id,
    );
  }

  #addVariantOverride(id: number, effect: number): void {
    const override = this.#spec.ownerDocument.createElement("VariantOverride");
    override.setAttribute("effectId", String(effect));
    override.setAttribute("nodeId", String(id));
    this.#overrides.appendChild(override);
  }

  #leaveWeaponSets(id: number): void {
    for (const set of Array.from(this.#spec.children)) {
      if (set.tagName.startsWith("WeaponSet")) without(set, "nodes", id);
    }
  }

  #alloc(id: number): void {
    const node = this.#node(id);
    const nodes = readList(this.#spec, "nodes");
    if (nodes.includes(id)) throw new TreeXmlError(`node ${String(id)} is already allocated`);
    writeList(this.#spec, "nodes", [...nodes, id]);
    this.#leaveWeaponSets(id);
    if (node.kind === "attribute") {
      const attributes = child(this.#overrides, "AttributeOverride");
      for (const list of ATTRIBUTE_LISTS) without(attributes, list, id);
      writeList(attributes, "strNodes", [...readList(attributes, "strNodes"), id]);
    }
    const effects = new Set(node.variants.map((variant) => variant.effectId));
    const chosen = this.#variantOverrides(id).some((o) =>
      effects.has(Number(o.getAttribute("effectId"))),
    );
    const first = node.variants[0];
    if (!chosen && first !== undefined) this.#addVariantOverride(id, first.effectId);
  }

  #dealloc(id: number): void {
    const nodes = readList(this.#spec, "nodes");
    if (!nodes.includes(id)) throw new TreeXmlError(`node ${String(id)} is not allocated`);
    writeList(
      this.#spec,
      "nodes",
      nodes.filter((other) => other !== id),
    );
    this.#leaveWeaponSets(id);
    for (const override of this.#variantOverrides(id)) override.remove();
    if (this.#node(id).kind === "attribute") {
      for (const attributes of children(this.#overrides, "AttributeOverride")) {
        for (const list of ATTRIBUTE_LISTS) without(attributes, list, id);
      }
    }
  }

  #setVariant(id: number, effect: number): void {
    if (!this.#node(id).variants.some((variant) => variant.effectId === effect)) {
      throw new TreeXmlError(`node ${String(id)} has no variant ${String(effect)}`);
    }
    for (const override of this.#variantOverrides(id)) override.remove();
    this.#addVariantOverride(id, effect);
  }
}

const DECLARATION = /^\s*<\?xml[^>]*\?>/;

function parse(xml: string): Document {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) {
    throw new TreeXmlError("the build XML does not parse");
  }
  return doc;
}

function serialize(doc: Document, xml: string): string {
  const out = new XMLSerializer().serializeToString(doc);
  const declaration = DECLARATION.exec(xml)?.[0];
  return declaration === undefined || DECLARATION.test(out) ? out : `${declaration.trim()}\n${out}`;
}

export function applyTreeOps(xml: string, ops: readonly TreeOp[], model: TreeModel): string {
  const doc = parse(xml);
  const editor = new SpecEditor(activeSpec(doc), model);
  for (const op of ops) editor.apply(op);
  return serialize(doc, xml);
}

export interface SpecClass {
  readonly classId: number;
  readonly ascendancy: string | null;
}

export function readSpecClass(xml: string): SpecClass {
  const spec = activeSpec(parse(xml));
  const classText = spec.getAttribute("classInternalId") ?? "";
  if (!/^\d+$/.test(classText)) throw new TreeXmlError("the passive spec has no class");
  const classId = Number(classText);
  const ascendancy = spec.getAttribute("ascendancyInternalId") ?? "";
  return { classId, ascendancy: ascendancy === "" ? null : ascendancy };
}

export function readVariant(xml: string, node: number): number | null {
  const spec = activeSpec(parse(xml));
  const override = Array.from(spec.getElementsByTagName("VariantOverride")).find(
    (o) => o.getAttribute("nodeId") === String(node),
  );
  const effect = override?.getAttribute("effectId") ?? "";
  return /^\d+$/.test(effect) ? Number(effect) : null;
}

export function setAscendancy(
  xml: string,
  model: TreeModel,
  chosen: ClassInfo,
  next: AscendancyInfo | null,
): string {
  const doc = parse(xml);
  const spec = activeSpec(doc);
  const previous = chosen.ascendancies.find(
    (a) => a.internalId === spec.getAttribute("ascendancyInternalId"),
  );
  const dropped = new Set(
    previous === undefined
      ? []
      : [
          previous.startNode,
          ...model.nodes.filter((n) => n.ascendancy === previous.name).map((n) => n.id),
        ],
  );
  const kept = readList(spec, "nodes").filter((id) => !dropped.has(id));
  writeList(spec, "nodes", next === null ? kept : [...kept, next.startNode]);
  for (const set of Array.from(spec.children)) {
    if (set.tagName.startsWith("WeaponSet")) {
      writeList(
        set,
        "nodes",
        readList(set, "nodes").filter((id) => !dropped.has(id)),
      );
    }
  }
  for (const override of Array.from(spec.getElementsByTagName("VariantOverride"))) {
    if (dropped.has(Number(override.getAttribute("nodeId")))) override.remove();
  }
  spec.setAttribute("ascendClassId", String(next?.index ?? 0));
  spec.setAttribute("ascendancyInternalId", next?.internalId ?? "");
  for (const build of children(doc.documentElement, "Build")) {
    build.setAttribute("ascendClassName", next?.name ?? "None");
  }
  return serialize(doc, xml);
}
