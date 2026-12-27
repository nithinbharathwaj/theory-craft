import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";

import { type BuildText, type CalcResult, MAX_CODE_BYTES } from "../../engine/contract.ts";
import { exportCode } from "../../lib/library/exportCode.ts";
import { BuildStoreProvider, type LoadedBuild, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, fakeEngine } from "../../test/fakeEngine.ts";
import { SkillsPage } from "./SkillsPage.tsx";

function gem(name: string, id: string): string {
  return `<Gem nameSpec="${name}" gemId="Metadata/Items/Gems/${id}" level="20" quality="0" count="1" enabled="true"/>`;
}

function buildXml(main: string): string {
  return (
    `<PathOfBuilding2><Build level="50" mainSocketGroup="${main}"/>` +
    `<Skills activeSkillSet="1"><SkillSet id="1" title="Mapping">` +
    `<Skill enabled="true" includeInFullDPS="true">${gem("Arc", "SkillGemArc")}${gem("Fork", "SupportGemFork")}${gem("Pierce", "SupportGemPierce")}</Skill>` +
    `<Skill enabled="true">${gem("Spark", "SkillGemSpark")}</Skill>` +
    `</SkillSet></Skills></PathOfBuilding2>`
  );
}

const XML = buildXml("1");
const RESULT: CalcResult = { ...CALC_RESULT, output: { Life: 100, ManaCost: 12 } };

function loaded(input: BuildText): LoadedBuild {
  return { id: "b1", origin: "import", input, result: RESULT, createdAt: 0 };
}

function renderSkills(input: BuildText = { format: "xml", text: XML }) {
  const store = createBuildStore({ engine: fakeEngine() });
  store.setState({ build: loaded(input) });
  render(
    <BuildStoreProvider store={store}>
      <MemoryRouter initialEntries={["/b/b1/skills"]}>
        <Routes>
          <Route path="/b/:buildId/skills" element={<SkillsPage />} />
        </Routes>
      </MemoryRouter>
    </BuildStoreProvider>,
  );
}

function rows() {
  return within(screen.getByRole("list", { name: "Skill list" })).getAllByRole("button", {
    name: /^(Arc|Spark)/,
  });
}

function chips() {
  return within(screen.getByRole("list", { name: "Gems" })).getAllByRole("listitem");
}

describe("SkillsPage", () => {
  it("lists the skills with the main one marked and shows its gems and cost beside the stats", () => {
    renderSkills();

    expect(screen.getByRole("heading", { level: 1, name: "Skills" })).toHaveFocus();
    expect(document.title).toBe("Skills · theory-craft");
    expect(screen.getByRole("complementary", { name: "Build stats" })).toBeInTheDocument();
    const [arc, spark] = rows();
    expect(arc).toHaveAccessibleName("Arc (main skill) 20/0 2 supports Cost 12 Mana");
    expect(arc).toHaveAttribute("aria-current", "true");
    expect(spark).toHaveAccessibleName("Spark 20/0 0 supports");
    expect(screen.getByRole("heading", { level: 2, name: "Arc" })).toBeVisible();
    expect(screen.getByText("Main skill")).toBeVisible();
    expect(chips().map((chip) => chip.textContent.trim())).toEqual([
      "Arc 20/0(level 20, quality 0)",
      "Support Fork 20/0(level 20, quality 0)",
      "Support Pierce 20/0(level 20, quality 0)",
    ]);
    expect(screen.getByText("Cost 12 Mana", { selector: "p" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Add skill" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("selecting a row shows its detail and focuses the detail heading", async () => {
    renderSkills();
    const [, spark] = rows();
    if (spark === undefined) throw new Error("no Spark row");

    fireEvent.click(spark);

    const heading = await screen.findByRole("heading", { level: 2, name: "Spark" });
    await expect.poll(() => document.activeElement).toBe(heading);
    expect(spark).toHaveAttribute("aria-current", "true");
    expect(screen.queryByText("Main skill")).not.toBeInTheDocument();
  });

  it("arrow keys move focus along the list, which is one tab stop", () => {
    renderSkills();
    const [arc, spark] = rows();

    expect(arc).toHaveAttribute("tabindex", "0");
    expect(spark).toHaveAttribute("tabindex", "-1");
    arc?.focus();
    fireEvent.keyDown(arc ?? document.body, { key: "ArrowDown" });

    expect(spark).toHaveFocus();
    expect(spark).toHaveAttribute("tabindex", "0");
    expect(arc).toHaveAttribute("tabindex", "-1");
  });

  it("without a main skill, warns and marks no row as main", () => {
    renderSkills({ format: "xml", text: buildXml("0") });

    expect(screen.getByRole("status")).toHaveTextContent(
      "Choose a main skill to calculate damage.",
    );
    expect(rows().map((row) => row.textContent)).not.toContain(expect.stringContaining("main"));
    expect(screen.queryByText("Main skill")).not.toBeInTheDocument();
  });

  it("notes that a granted main skill may be calculated as another", () => {
    renderSkills({
      format: "xml",
      text: XML.replace("<Skill enabled", '<Skill source="Item:1" enabled'),
    });

    expect(screen.getByText(/granted by an item or passive/)).toBeVisible();
  });

  it("a build without skills shows the empty state", () => {
    renderSkills({ format: "xml", text: '<PathOfBuilding2><Build level="1"/></PathOfBuilding2>' });

    expect(screen.getByText("No skills yet")).toBeVisible();
    expect(screen.getByText("This build has no skills.")).toBeVisible();
    expect(screen.queryByRole("list", { name: "Skill list" })).not.toBeInTheDocument();
  });

  it("decodes an imported build code before listing its skills", async () => {
    renderSkills({ format: "code", text: await exportCode({ format: "xml", text: XML }) });

    expect(screen.getByText("Reading the skills…")).toBeInTheDocument();
    expect(await screen.findByRole("heading", { level: 2, name: "Arc" })).toBeVisible();
  });

  it.each([
    [
      "text that is not base64",
      "not a code!",
      "This build's code is damaged, so its skills can't be shown.",
    ],
    [
      "base64 that is not zlib",
      btoa("plain text"),
      "This build's code is damaged, so its skills can't be shown.",
    ],
    [
      "a code over the size limit",
      "A".repeat(MAX_CODE_BYTES + 4),
      "This build's code is too large to read its skills.",
    ],
  ])("a build code that is %s shows why its skills can't be shown", async (_, text, message) => {
    renderSkills({ format: "code", text });

    expect(await screen.findByText(message)).toBeVisible();
    expect(screen.queryByText("Reading the skills…")).not.toBeInTheDocument();
  });

  it("XML the screen can't parse shows the generic error", () => {
    renderSkills({ format: "xml", text: "<PathOfBuilding2>" });

    expect(screen.getByText("This build's skills couldn't be read.")).toBeVisible();
  });
});
