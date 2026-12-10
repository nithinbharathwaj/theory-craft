import { describe, expect, it } from "vitest";

import type { ClassInfo } from "../../engine/contract.ts";
import { WITCH } from "../../test/fakeEngine.ts";
import { type NewCharacter, NewCharacterError, newBuildXml } from "./buildXml.ts";

const MONK: ClassInfo = {
  id: 10,
  name: "Monk",
  base: { str: 7, dex: 11, int: 11 },
  startNode: 44683,
  ascendancies: [],
};

describe("newBuildXml", () => {
  it("writes a Witch with Infernalist byte for byte", () => {
    expect(newBuildXml({ classId: 1, ascendancy: "Witch1", level: 1 }, [MONK, WITCH], "0_5"))
      .toBe(`<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="1" className="Witch" ascendClassName="Infernalist" characterLevelAutoMode="false" mainSocketGroup="1" targetVersion="0_1" viewMode="TREE"/>
  <Tree activeSpec="1">
    <Spec treeVersion="0_5" classId="1" classInternalId="1" ascendClassId="1" ascendancyInternalId="Witch1" secondaryAscendClassId="nil" masteryEffects="" nodes="32699,54447">
      <Sockets/>
      <Overrides/>
    </Spec>
  </Tree>
  <Skills activeSkillSet="1">
    <SkillSet id="1"/>
  </Skills>
  <Items activeItemSet="1">
    <ItemSet id="1"/>
  </Items>
  <Config activeConfigSet="1">
    <ConfigSet id="1"/>
  </Config>
</PathOfBuilding2>
`);
  });

  it("writes Decide later as no ascendancy and only the class start node", () => {
    expect(newBuildXml({ classId: 1, ascendancy: null, level: 90 }, [WITCH], "0_5"))
      .toBe(`<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="90" className="Witch" ascendClassName="None" characterLevelAutoMode="false" mainSocketGroup="1" targetVersion="0_1" viewMode="TREE"/>
  <Tree activeSpec="1">
    <Spec treeVersion="0_5" classId="1" classInternalId="1" ascendClassId="0" ascendancyInternalId="" secondaryAscendClassId="nil" masteryEffects="" nodes="54447">
      <Sockets/>
      <Overrides/>
    </Spec>
  </Tree>
  <Skills activeSkillSet="1">
    <SkillSet id="1"/>
  </Skills>
  <Items activeItemSet="1">
    <ItemSet id="1"/>
  </Items>
  <Config activeConfigSet="1">
    <ConfigSet id="1"/>
  </Config>
</PathOfBuilding2>
`);
  });

  it("escapes attribute values", () => {
    const odd: ClassInfo = { ...MONK, name: `A&B <"C">'` };

    const xml = newBuildXml({ classId: 10, ascendancy: null, level: 1 }, [odd], "0_5");

    expect(xml).toContain(`className="A&amp;B &lt;&quot;C&quot;&gt;&apos;"`);
  });

  it.each<[string, NewCharacter, string]>([
    ["level 0", { classId: 1, ascendancy: null, level: 0 }, "level 0"],
    ["level 101", { classId: 1, ascendancy: null, level: 101 }, "level 101"],
    ["a fractional level", { classId: 1, ascendancy: null, level: 1.5 }, "level 1.5"],
    ["a class not in the data", { classId: 3, ascendancy: null, level: 1 }, "class 3"],
    [
      "another class's ascendancy",
      { classId: 1, ascendancy: "Monk1", level: 1 },
      "ascendancy Monk1",
    ],
  ])("rejects %s", (_, character, message) => {
    const render = () => newBuildXml(character, [WITCH, MONK], "0_5");

    expect(render).toThrow(NewCharacterError);
    expect(render).toThrow(message);
  });

  it("accepts levels 1 and 100", () => {
    for (const level of [1, 100]) {
      expect(newBuildXml({ classId: 1, ascendancy: null, level }, [WITCH], "0_5")).toContain(
        `<Build level="${String(level)}" `,
      );
    }
  });
});
