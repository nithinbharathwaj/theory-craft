import { describe, expect, it } from "vitest";

import { BuildXmlError, replaceCharacter } from "./characterXml.ts";

const CURRENT =
  '<PathOfBuilding2><Build level="1" className="Witch"/><Tree activeSpec="1"><Spec nodes="1"/></Tree>' +
  '<Skills><SkillSet id="1"><Skill/></SkillSet></Skills><Config><ConfigSet id="1"/></Config></PathOfBuilding2>';
const FRESH =
  '<PathOfBuilding2><Build level="90" className="Ranger"/><Tree activeSpec="1"><Spec nodes="2"/></Tree>' +
  "<Skills/><Config/></PathOfBuilding2>";

describe("replaceCharacter", () => {
  it("takes the Build and Tree of the new character and keeps everything else", () => {
    expect(replaceCharacter(CURRENT, FRESH)).toBe(
      '<PathOfBuilding2><Build level="90" className="Ranger"/><Tree activeSpec="1"><Spec nodes="2"/></Tree>' +
        '<Skills><SkillSet id="1"><Skill/></SkillSet></Skills><Config><ConfigSet id="1"/></Config></PathOfBuilding2>',
    );
  });

  it("adds a Build or Tree the current XML lacks", () => {
    expect(replaceCharacter("<PathOfBuilding2><Config/></PathOfBuilding2>", FRESH)).toBe(
      '<PathOfBuilding2><Tree activeSpec="1"><Spec nodes="2"/></Tree><Build level="90" className="Ranger"/><Config/></PathOfBuilding2>',
    );
  });

  it("throws BuildXmlError for XML that does not parse or a character without a Tree", () => {
    expect(() => replaceCharacter("<PathOfBuilding2>", FRESH)).toThrow(BuildXmlError);
    expect(() => replaceCharacter(CURRENT, "<PathOfBuilding2><Build/></PathOfBuilding2>")).toThrow(
      BuildXmlError,
    );
  });
});
