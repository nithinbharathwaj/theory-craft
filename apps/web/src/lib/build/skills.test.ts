import { describe, expect, it } from "vitest";

import {
  BuildXmlError,
  type SkillEdit,
  type UndoableEdit,
  applySkillEdit,
  groupName,
  invertSkillEdit,
  readSkills,
} from "./skills.ts";

function gem(name: string, id: string, enabled = true): string {
  return `<Gem nameSpec="${name}" gemId="Metadata/Items/Gems/${id}" level="20" quality="0" count="1" enabled="${String(enabled)}"/>`;
}

const ARC = gem("Arc", "SkillGemArc");
const FORK = gem("Fork", "SupportGemFork");

function build(skills: string, buildAttrs = 'mainSocketGroup="1"'): string {
  return `<PathOfBuilding2><Build level="50" ${buildAttrs}/>${skills}</PathOfBuilding2>`;
}

const TWO_GROUPS = build(
  `<Skills activeSkillSet="1"><SkillSet id="1">` +
    `<Skill enabled="true" includeInFullDPS="true">${ARC}${FORK}</Skill>` +
    `<Skill enabled="false" label="Spark set">${gem("Spark", "SkillGemSpark", false)}</Skill>` +
    `</SkillSet></Skills>`,
);

describe("readSkills", () => {
  it("reads the active set's groups, gems and main skill", () => {
    expect(readSkills(TWO_GROUPS)).toEqual({
      sets: [{ id: "1", title: undefined }],
      activeSet: "1",
      main: 0,
      groups: [
        {
          label: undefined,
          source: undefined,
          enabled: true,
          includeInFullDps: true,
          gems: [
            { name: "Arc", level: 20, quality: 0, enabled: true, count: 1, support: false },
            { name: "Fork", level: 20, quality: 0, enabled: true, count: 1, support: true },
          ],
        },
        {
          label: "Spark set",
          source: undefined,
          enabled: false,
          includeInFullDps: false,
          gems: [
            { name: "Spark", level: 20, quality: 0, enabled: false, count: 1, support: false },
          ],
        },
      ],
    });
  });

  it("reads the set activeSkillSet names, and the first set when it names none", () => {
    const sets =
      `<SkillSet id="1" title="Leveling"><Skill>${ARC}</Skill></SkillSet>` +
      `<SkillSet id="2" title="Endgame"><Skill>${FORK}</Skill><Skill>${ARC}</Skill></SkillSet>`;

    const second = readSkills(build(`<Skills activeSkillSet="2">${sets}</Skills>`));
    const missing = readSkills(build(`<Skills activeSkillSet="7">${sets}</Skills>`));

    expect(second.sets).toEqual([
      { id: "1", title: "Leveling" },
      { id: "2", title: "Endgame" },
    ]);
    expect(second).toMatchObject({ activeSet: "2", groups: [{}, {}] });
    expect(missing).toMatchObject({ activeSet: "1", groups: [{ gems: [{ name: "Arc" }] }] });
  });

  it("reads skills saved outside a skill set as set 1, and skips removed groups", () => {
    const skills = readSkills(
      build(
        `<Skills><Skill removed="true">${FORK}</Skill><Skill active="true">${ARC}</Skill></Skills>`,
      ),
    );

    expect(skills).toMatchObject({
      sets: [{ id: "1" }],
      activeSet: "1",
      groups: [{ enabled: true, gems: [{ name: "Arc" }] }],
    });
  });

  it("reads gem defaults: enabled, one copy, and unknown level and quality", () => {
    const skills = readSkills(
      build(
        `<Skills><Skill><Gem nameSpec="Odd" skillId="SupportOddPlayer" level="nil"/></Skill></Skills>`,
      ),
    );

    expect(skills.groups[0]?.gems).toEqual([
      { name: "Odd", level: undefined, quality: undefined, enabled: true, count: 1, support: true },
    ]);
  });

  it.each([
    ["mainSkillIndex wins over mainSocketGroup", 'mainSkillIndex="2" mainSocketGroup="1"', 1],
    ["no saved main skill means the first group", "", 0],
    [
      "a main group past the last group means the last, as the engine clamps it",
      'mainSocketGroup="3"',
      1,
    ],
    ["a fractional main group means none", 'mainSocketGroup="1.5"', undefined],
    ["a main group of zero means none", 'mainSocketGroup="0"', undefined],
  ])("%s", (_, attrs, main) => {
    const xml = build(`<Skills><Skill>${ARC}</Skill><Skill>${ARC}</Skill></Skills>`, attrs);

    expect(readSkills(xml).main).toBe(main);
  });

  it("clamps the main group to the active set after a skill set switch", () => {
    const five = `<Skill>${ARC}</Skill>`.repeat(5);
    const xml = build(
      `<Skills activeSkillSet="2"><SkillSet id="1"><Skill>${ARC}</Skill><Skill>${ARC}</Skill></SkillSet>` +
        `<SkillSet id="2">${five}</SkillSet></Skills>`,
      'mainSocketGroup="4"',
    );

    expect(readSkills(xml).main).toBe(3);
    expect(readSkills(applySkillEdit(xml, { kind: "setActiveSet", id: "1" })).main).toBe(1);
  });

  it("reads what granted a group", () => {
    const xml = build(`<Skills><Skill source="Item:3:Ring 1">${ARC}</Skill></Skills>`);

    expect(readSkills(xml).groups[0]?.source).toBe("Item:3:Ring 1");
  });

  it("reads a build without a Skills section as having no skills", () => {
    expect(readSkills(build(""))).toEqual({
      sets: [],
      activeSet: undefined,
      groups: [],
      main: undefined,
    });
  });

  it("rejects XML that does not parse with BuildXmlError", () => {
    expect(() => readSkills("<PathOfBuilding2>")).toThrow(BuildXmlError);
  });
});

describe("applySkillEdit", () => {
  const edited = (edit: SkillEdit) => readSkills(applySkillEdit(TWO_GROUPS, edit));

  it("setMain saves the main socket group from 1 and drops mainSkillIndex", () => {
    const xml = applySkillEdit(
      build(`<Skills><Skill>${ARC}</Skill><Skill>${ARC}</Skill></Skills>`, 'mainSkillIndex="1"'),
      { kind: "setMain", group: 1 },
    );

    expect(xml).toContain('mainSocketGroup="2"');
    expect(xml).not.toContain("mainSkillIndex");
    expect(readSkills(xml).main).toBe(1);
  });

  it("setActiveSet switches the active skill set", () => {
    const xml = build(
      `<Skills activeSkillSet="1"><SkillSet id="1"><Skill>${ARC}</Skill></SkillSet><SkillSet id="2"/></Skills>`,
    );

    expect(readSkills(applySkillEdit(xml, { kind: "setActiveSet", id: "2" }))).toMatchObject({
      activeSet: "2",
      groups: [],
    });
  });

  it("setGroupEnabled saves enabled and drops the older active attribute", () => {
    const xml = applySkillEdit(build(`<Skills><Skill active="true">${ARC}</Skill></Skills>`), {
      kind: "setGroupEnabled",
      group: 0,
      enabled: false,
    });

    expect(xml).not.toContain("active=");
    expect(readSkills(xml).groups[0]?.enabled).toBe(false);
  });

  it("setFullDps saves whether the group counts towards Full DPS", () => {
    expect(
      edited({ kind: "setFullDps", group: 1, include: true }).groups[1]?.includeInFullDps,
    ).toBe(true);
  });

  it("setGemEnabled turns one gem off", () => {
    const gems = edited({ kind: "setGemEnabled", group: 0, gem: 1, enabled: false }).groups[0]
      ?.gems;

    expect(gems?.map((g) => g.enabled)).toEqual([true, false]);
  });

  it("setGemCount saves a whole count", () => {
    expect(
      edited({ kind: "setGemCount", group: 0, gem: 0, count: 3 }).groups[0]?.gems[0]?.count,
    ).toBe(3);
  });

  it.each([0, 1.5])("setGemCount rejects a count of %s", (count) => {
    expect(() =>
      applySkillEdit(TWO_GROUPS, { kind: "setGemCount", group: 0, gem: 0, count }),
    ).toThrow(BuildXmlError);
  });

  it("removeGem removes the gem and keeps the others in order", () => {
    const gems = edited({ kind: "removeGem", group: 0, gem: 1 }).groups[0]?.gems;

    expect(gems?.map((g) => g.name)).toEqual(["Arc"]);
  });

  it.each<[string, SkillEdit]>([
    ["a group past the last", { kind: "setMain", group: 2 }],
    ["a gem past the last", { kind: "removeGem", group: 0, gem: 2 }],
    ["an unknown skill set", { kind: "setActiveSet", id: "9" }],
  ])("rejects %s with BuildXmlError", (_, edit) => {
    expect(() => applySkillEdit(TWO_GROUPS, edit)).toThrow(BuildXmlError);
  });

  it("keeps the rest of the build unchanged", () => {
    const xml = applySkillEdit(TWO_GROUPS, { kind: "setMain", group: 1 });

    expect(xml).toBe(TWO_GROUPS.replace('mainSocketGroup="1"', 'mainSocketGroup="2"'));
  });
});

describe("invertSkillEdit", () => {
  it.each<[string, UndoableEdit]>([
    ["turning a gem off", { kind: "setGemEnabled", group: 0, gem: 1, enabled: false }],
    ["removing a support", { kind: "removeGem", group: 0, gem: 1 }],
    ["removing the last gem of a group", { kind: "removeGem", group: 1, gem: 0 }],
  ])("undoes %s exactly", (_, edit) => {
    const inverse = invertSkillEdit(TWO_GROUPS, edit);

    expect(applySkillEdit(applySkillEdit(TWO_GROUPS, edit), inverse)).toBe(TWO_GROUPS);
  });

  it("undoes only its own edit after a later one", () => {
    const remove = { kind: "removeGem", group: 0, gem: 1 } as const;
    const inverse = invertSkillEdit(TWO_GROUPS, remove);
    const later = applySkillEdit(applySkillEdit(TWO_GROUPS, remove), {
      kind: "setFullDps",
      group: 1,
      include: true,
    });

    const undone = readSkills(applySkillEdit(later, inverse));

    expect(undone.groups[0]?.gems.map((g) => g.name)).toEqual(["Arc", "Fork"]);
    expect(undone.groups[1]?.includeInFullDps).toBe(true);
  });

  it("rejects inserting past the end of a group", () => {
    const inverse = invertSkillEdit(TWO_GROUPS, { kind: "removeGem", group: 0, gem: 1 });

    expect(() => applySkillEdit(TWO_GROUPS, { ...inverse, gem: 3 })).toThrow(BuildXmlError);
  });
});

describe("groupName", () => {
  const base = { source: undefined, enabled: true, includeInFullDps: false };
  const support = { name: "Fork", level: 1, quality: 0, enabled: true, count: 1, support: true };

  it.each([
    ["the label when there is one", { ...base, label: "Clear", gems: [support] }, "Clear"],
    [
      "the first active gem otherwise",
      { ...base, label: undefined, gems: [support, { ...support, name: "Arc", support: false }] },
      "Arc",
    ],
    ["the first gem when all are supports", { ...base, label: undefined, gems: [support] }, "Fork"],
    ["a placeholder for an empty group", { ...base, label: undefined, gems: [] }, "Empty skill"],
  ])("names a group by %s", (_, group, name) => {
    expect(groupName(group)).toBe(name);
  });
});
