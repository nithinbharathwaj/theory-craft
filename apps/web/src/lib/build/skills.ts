export interface SkillGem {
  readonly name: string;
  readonly level: number | undefined;
  readonly quality: number | undefined;
  readonly enabled: boolean;
  readonly count: number;
  readonly support: boolean;
}

export interface SkillGroup {
  readonly label: string | undefined;
  readonly source: string | undefined;
  readonly enabled: boolean;
  readonly includeInFullDps: boolean;
  readonly gems: readonly SkillGem[];
}

export interface SkillSet {
  readonly id: string;
  readonly title: string | undefined;
}

export interface BuildSkills {
  readonly sets: readonly SkillSet[];
  readonly activeSet: string | undefined;
  readonly groups: readonly SkillGroup[];
  readonly main: number | undefined;
}

export type SkillEdit =
  | { readonly kind: "setMain"; readonly group: number }
  | { readonly kind: "setActiveSet"; readonly id: string }
  | { readonly kind: "setGroupEnabled"; readonly group: number; readonly enabled: boolean }
  | { readonly kind: "setFullDps"; readonly group: number; readonly include: boolean }
  | {
      readonly kind: "setGemEnabled";
      readonly group: number;
      readonly gem: number;
      readonly enabled: boolean;
    }
  | {
      readonly kind: "setGemCount";
      readonly group: number;
      readonly gem: number;
      readonly count: number;
    }
  | { readonly kind: "removeGem"; readonly group: number; readonly gem: number }
  | {
      readonly kind: "insertGem";
      readonly group: number;
      readonly gem: number;
      readonly element: string;
    };

export type UndoableEdit = Extract<SkillEdit, { readonly kind: "setGemEnabled" | "removeGem" }>;

export type InverseEdit = Extract<SkillEdit, { readonly kind: "setGemEnabled" | "insertGem" }>;

export class BuildXmlError extends Error {
  override readonly name = "BuildXmlError";
}

function parse(xml: string): Element {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) {
    throw new BuildXmlError("the build XML does not parse");
  }
  return doc.documentElement;
}

function children(parent: Element, name: string): Element[] {
  return Array.from(parent.children).filter((child) => child.tagName === name);
}

function number(element: Element, name: string): number | undefined {
  const text = element.getAttribute(name);
  if (text === null || text.trim() === "") return undefined;
  const value = Number(text);
  return Number.isFinite(value) ? value : undefined;
}

function text(element: Element, name: string): string | undefined {
  const value = element.getAttribute(name)?.trim();
  return value === undefined || value === "" ? undefined : value;
}

interface SetElement {
  readonly id: string;
  readonly element: Element;
}

function skillSets(skills: Element): SetElement[] {
  const sets = children(skills, "SkillSet");
  if (sets.length === 0)
    return children(skills, "Skill").length > 0 ? [{ id: "1", element: skills }] : [];
  const byId = new Map<number, SetElement>();
  for (const element of sets) {
    const id = number(element, "id");
    if (id === undefined) continue;
    byId.set(id, { id: String(id), element });
  }
  return [...byId.values()];
}

function activeSet(skills: Element, sets: readonly SetElement[]): SetElement | undefined {
  const requested = number(skills, "activeSkillSet") ?? 1;
  return sets.find((set) => Number(set.id) === requested) ?? sets[0];
}

function groupElements(set: SetElement | undefined): Element[] {
  if (set === undefined) return [];
  return children(set.element, "Skill").filter((skill) => skill.getAttribute("removed") !== "true");
}

function isSupport(gem: Element): boolean {
  const gemId = gem.getAttribute("gemId");
  if (gemId !== null) return gemId.includes("/SupportGem");
  return gem.getAttribute("skillId")?.startsWith("Support") ?? false;
}

function readGem(gem: Element): SkillGem {
  return {
    name: gem.getAttribute("nameSpec") ?? "",
    level: number(gem, "level"),
    quality: number(gem, "quality"),
    enabled: gem.getAttribute("enabled") !== "false",
    count: number(gem, "count") ?? 1,
    support: isSupport(gem),
  };
}

function readGroup(skill: Element): SkillGroup {
  return {
    label: text(skill, "label"),
    source: text(skill, "source"),
    enabled: skill.getAttribute("enabled") === "true" || skill.getAttribute("active") === "true",
    includeInFullDps: skill.getAttribute("includeInFullDPS") === "true",
    gems: Array.from(skill.children).map(readGem),
  };
}

function mainIndex(root: Element, groups: number): number | undefined {
  const build = children(root, "Build")[0];
  const saved =
    build === undefined
      ? 1
      : (number(build, "mainSkillIndex") ?? number(build, "mainSocketGroup") ?? 1);
  const clamped = Math.min(Math.max(groups, 1), saved);
  return Number.isInteger(clamped) && clamped >= 1 && clamped <= groups ? clamped - 1 : undefined;
}

export function readSkills(xml: string): BuildSkills {
  const root = parse(xml);
  const skills = children(root, "Skills")[0];
  if (skills === undefined) return { sets: [], activeSet: undefined, groups: [], main: undefined };
  const sets = skillSets(skills);
  const active = activeSet(skills, sets);
  const groups = groupElements(active).map(readGroup);
  return {
    sets: sets.map(({ id, element }) => ({ id, title: text(element, "title") })),
    activeSet: active?.id,
    groups,
    main: mainIndex(root, groups.length),
  };
}

function required<T>(value: T | undefined, what: string): T {
  if (value === undefined) throw new BuildXmlError(`the build has no ${what}`);
  return value;
}

function skillsElement(root: Element): Element {
  return required(children(root, "Skills")[0], "Skills section");
}

function groupElement(root: Element, group: number): Element {
  const skills = skillsElement(root);
  return required(
    groupElements(activeSet(skills, skillSets(skills)))[group],
    `skill group ${String(group)}`,
  );
}

function gemElement(root: Element, group: number, gem: number): Element {
  return required(
    groupElement(root, group).children[gem],
    `gem ${String(gem)} in group ${String(group)}`,
  );
}

function apply(root: Element, edit: SkillEdit): void {
  switch (edit.kind) {
    case "setMain": {
      groupElement(root, edit.group);
      const build = required(children(root, "Build")[0], "Build element");
      build.removeAttribute("mainSkillIndex");
      build.setAttribute("mainSocketGroup", String(edit.group + 1));
      return;
    }
    case "setActiveSet": {
      const skills = skillsElement(root);
      required(
        skillSets(skills).find((set) => set.id === edit.id),
        `skill set ${edit.id}`,
      );
      skills.setAttribute("activeSkillSet", edit.id);
      return;
    }
    case "setGroupEnabled": {
      const skill = groupElement(root, edit.group);
      skill.removeAttribute("active");
      skill.setAttribute("enabled", String(edit.enabled));
      return;
    }
    case "setFullDps":
      groupElement(root, edit.group).setAttribute("includeInFullDPS", String(edit.include));
      return;
    case "setGemEnabled":
      gemElement(root, edit.group, edit.gem).setAttribute("enabled", String(edit.enabled));
      return;
    case "setGemCount":
      if (!Number.isInteger(edit.count) || edit.count < 1) {
        throw new BuildXmlError(`gem count ${String(edit.count)} is not a whole number from 1`);
      }
      gemElement(root, edit.group, edit.gem).setAttribute("count", String(edit.count));
      return;
    case "removeGem":
      gemElement(root, edit.group, edit.gem).remove();
      return;
    case "insertGem": {
      const skill = groupElement(root, edit.group);
      if (edit.gem > skill.children.length) {
        throw new BuildXmlError(
          `gem ${String(edit.gem)} is past the end of group ${String(edit.group)}`,
        );
      }
      const gem = root.ownerDocument.importNode(parse(edit.element), true);
      skill.insertBefore(gem, skill.children[edit.gem] ?? null);
      return;
    }
    default: {
      const unreachable: never = edit;
      throw new Error(`unknown skill edit ${JSON.stringify(unreachable)}`);
    }
  }
}

export function applySkillEdit(xml: string, edit: SkillEdit): string {
  const root = parse(xml);
  apply(root, edit);
  return new XMLSerializer().serializeToString(root.ownerDocument);
}

export function invertSkillEdit(xml: string, edit: UndoableEdit): InverseEdit {
  const gem = gemElement(parse(xml), edit.group, edit.gem);
  switch (edit.kind) {
    case "setGemEnabled":
      return { ...edit, enabled: gem.getAttribute("enabled") !== "false" };
    case "removeGem":
      return { ...edit, kind: "insertGem", element: new XMLSerializer().serializeToString(gem) };
    default: {
      const unreachable: never = edit;
      throw new Error(`unknown undoable edit ${JSON.stringify(unreachable)}`);
    }
  }
}

export function groupName(group: SkillGroup): string {
  const active = group.gems.find((gem) => !gem.support) ?? group.gems[0];
  const name = active?.name;
  return group.label ?? (name === undefined || name === "" ? "Empty skill" : name);
}
