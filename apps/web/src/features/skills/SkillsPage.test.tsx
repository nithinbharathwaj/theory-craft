import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { beforeEach, describe, expect, it } from "vitest";

import type { EngineClient } from "../../engine/Engine.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { type BuildText, type CalcResult, MAX_CODE_BYTES } from "../../engine/contract.ts";
import { exportCode } from "../../lib/library/exportCode.ts";
import { BuildStoreProvider, type LoadedBuild, createBuildStore } from "../../stores/build.tsx";
import { CALC_RESULT, fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { SkillsPage } from "./SkillsPage.tsx";

function gem(name: string, id: string): string {
  return `<Gem nameSpec="${name}" gemId="Metadata/Items/Gems/${id}" level="20" quality="0" count="1" enabled="true"/>`;
}

function buildXml(main: string, sets = 1): string {
  const extra = sets > 1 ? `<SkillSet id="2" title="Bossing"/>` : "";
  return (
    `<PathOfBuilding2><Build level="50" mainSocketGroup="${main}"/>` +
    `<Skills activeSkillSet="1"><SkillSet id="1" title="Mapping">` +
    `<Skill enabled="true" includeInFullDPS="true">${gem("Arc", "SkillGemArc")}${gem("Fork", "SupportGemFork")}${gem("Pierce", "SupportGemPierce")}</Skill>` +
    `<Skill enabled="true">${gem("Spark", "SkillGemSpark")}</Skill>` +
    `</SkillSet>${extra}</Skills></PathOfBuilding2>`
  );
}

const XML = buildXml("1");
const RESULT: CalcResult = { ...CALC_RESULT, output: { Life: 100, ManaCost: 12 } };

function loaded(input: BuildText): LoadedBuild {
  return { id: "b1", origin: "import", input, result: RESULT, createdAt: 0 };
}

function renderSkills(input: BuildText = { format: "xml", text: XML }, engine?: EngineClient) {
  const calculated: BuildText[] = [];
  const store = createBuildStore({
    newId: () => "b1",
    engine:
      engine ??
      fakeEngine({
        calculate: (build) => {
          calculated.push(build);
          return Promise.resolve(RESULT);
        },
      }),
  });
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
  return { store, calculated };
}

function lastXml(calculated: readonly BuildText[]) {
  return expect.poll(() => (calculated.at(-1)?.format === "xml" ? calculated.at(-1)?.text : ""));
}

function rows() {
  return within(screen.getByRole("list", { name: "Skill list" })).getAllByRole("button", {
    name: /^(Arc|Spark)/,
  });
}

function chips() {
  return within(screen.getByRole("list", { name: "Gems" })).getAllByRole("button");
}

beforeEach(() => {
  const toasts = toastStore().getState();
  for (const item of toasts.items) toasts.dismiss(item.id);
});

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
    const [arcChip, forkChip, pierceChip] = chips();
    expect(arcChip).toHaveAccessibleName("Arc (level 20, quality 0)");
    expect(forkChip).toHaveAccessibleName("Support Fork (level 20, quality 0)");
    expect(pierceChip).toHaveAccessibleName("Support Pierce (level 20, quality 0)");
    expect(forkChip).toHaveTextContent("20/0");
    expect(screen.getByText("Cost 12 Mana", { selector: "p" })).toBeVisible();
    expect(screen.getByRole("combobox", { name: "Skill set" })).toHaveDisplayValue("Mapping");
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
    expect(screen.getByRole("button", { name: "Set as main" })).toBeVisible();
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

  it("M on a focused row sets it as the main skill and recalculates", async () => {
    const { calculated } = renderSkills();
    const [, spark] = rows();
    spark?.focus();

    fireEvent.keyDown(spark ?? document.body, { key: "m" });

    await lastXml(calculated).toContain('mainSocketGroup="2"');
  });

  it("turning a gem off recalculates, and Undo restores the previous build", async () => {
    const { calculated } = renderSkills();
    const fork = chips()[1];

    fireEvent.click(fork ?? document.body);

    await lastXml(calculated).toMatch(/nameSpec="Fork"[^>]*enabled="false"/);
    await expect
      .poll(() => toastStore().getState().items.at(-1))
      .toMatchObject({ tone: "info", title: "Fork turned off" });
    toastStore().getState().items.at(-1)?.action?.onAction();
    await lastXml(calculated).toBe(XML);
  });

  it("Delete removes a support but not the active gem", async () => {
    const { calculated } = renderSkills();
    const [arc, fork] = chips();

    fireEvent.keyDown(arc ?? document.body, { key: "Delete" });
    expect(calculated).toEqual([]);
    fireEvent.keyDown(fork ?? document.body, { key: "Delete" });

    await lastXml(calculated).toMatch(/^(?!.*nameSpec="Fork")/s);
    expect(calculated).toHaveLength(1);
    await expect.poll(() => toastStore().getState().items.at(-1)?.title).toBe("Fork removed");
  });

  it("a second Delete while the first is calculating is ignored, so only the targeted gem goes", async () => {
    const { calculated } = renderSkills();
    const [, fork, pierce] = chips();

    fireEvent.keyDown(fork ?? document.body, { key: "Delete" });
    fireEvent.keyDown(pierce ?? document.body, { key: "Delete" });

    await lastXml(calculated).toMatch(/^(?!.*nameSpec="Fork").*nameSpec="Pierce"/s);
    await expect.poll(() => toastStore().getState().items.at(-1)?.title).toBe("Fork removed");
    expect(calculated).toHaveLength(1);
  });

  it("Undo reverts only its own edit, keeping a later one", async () => {
    const { calculated } = renderSkills();

    fireEvent.click(chips()[1] ?? document.body);
    await expect.poll(() => toastStore().getState().items.at(-1)?.title).toBe("Fork turned off");
    const forkUndo = toastStore().getState().items.at(-1)?.action;
    fireEvent.click(chips()[2] ?? document.body);
    await expect.poll(() => toastStore().getState().items.at(-1)?.title).toBe("Pierce turned off");

    forkUndo?.onAction();

    await lastXml(calculated).toMatch(
      /nameSpec="Fork"[^>]*enabled="true".*nameSpec="Pierce"[^>]*enabled="false"/s,
    );
    expect(calculated).toHaveLength(3);
  });

  it.each([
    [
      "succeeds",
      (resolve: (r: CalcResult) => void) => {
        resolve(RESULT);
      },
    ],
    [
      "is rejected",
      (_: unknown, reject: (e: unknown) => void) => {
        reject(new EngineError({ source: "build", error: { kind: "Corrupt" } }));
      },
    ],
  ])("an edit overtaken by another calculation that %s offers no Undo", async (_, settle) => {
    const pending: { resolve: (r: CalcResult) => void; reject: (e: unknown) => void }[] = [];
    const engine = fakeEngine({
      calculate: () =>
        new Promise<CalcResult>((resolve, reject) => {
          pending.push({ resolve, reject });
        }),
    });
    const { store } = renderSkills(undefined, engine);

    fireEvent.click(chips()[1] ?? document.body);
    await expect.poll(() => pending.length).toBe(1);
    const overtaking = store
      .getState()
      .importBuild({ format: "xml", text: XML })
      .catch(() => undefined);
    await expect.poll(() => pending.length).toBe(2);
    const [edit, other] = pending;
    settle(other?.resolve ?? (() => undefined), other?.reject ?? (() => undefined));
    await overtaking;
    edit?.resolve(RESULT);

    await expect.poll(() => store.getState().engineStatus).toBe("ready");
    expect(toastStore().getState().items).toEqual([]);
    expect(store.getState().build?.input.text).not.toMatch(/nameSpec="Fork"[^>]*enabled="false"/);
  });

  it("arrow keys move focus along the gem chips", () => {
    renderSkills();
    const [arc, fork] = chips();
    arc?.focus();

    fireEvent.keyDown(arc ?? document.body, { key: "ArrowRight" });

    expect(fork).toHaveFocus();
  });

  it.each([
    ["Enabled", /<Skill enabled="false" includeInFullDPS="true">/],
    ["Include in Full DPS", /<Skill enabled="true" includeInFullDPS="false">/],
  ])("the %s option saves the change and recalculates", async (name, saved) => {
    const { calculated } = renderSkills();

    fireEvent.click(screen.getByRole("checkbox", { name }));

    await lastXml(calculated).toMatch(saved);
  });

  it("Count saves a whole number on blur and resets anything else", async () => {
    const { calculated } = renderSkills();
    const count = screen.getByRole("spinbutton", { name: "Count" });

    fireEvent.change(count, { target: { value: "0" } });
    fireEvent.blur(count);
    expect(count).toHaveValue(1);
    expect(calculated).toEqual([]);

    fireEvent.change(count, { target: { value: "3" } });
    fireEvent.blur(count);
    await lastXml(calculated).toMatch(/nameSpec="Arc"[^>]*count="3"/);
    expect(calculated).toHaveLength(1);
  });

  it("choosing another skill set saves it as the active set", async () => {
    const { calculated } = renderSkills({ format: "xml", text: buildXml("1", 2) });

    fireEvent.change(screen.getByRole("combobox", { name: "Skill set" }), {
      target: { value: "2" },
    });

    await lastXml(calculated).toContain('activeSkillSet="2"');
  });

  it("without a main skill, warns and offers Set as main on every row", async () => {
    const { calculated } = renderSkills({ format: "xml", text: buildXml("0") });

    expect(screen.getByRole("status")).toHaveTextContent(
      "Choose a main skill to calculate damage.",
    );
    fireEvent.click(screen.getByRole("button", { name: "Set as main: Spark" }));

    expect(screen.getByRole("button", { name: "Set as main: Arc" })).toBeVisible();
    await lastXml(calculated).toContain('mainSocketGroup="2"');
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

  it("an edit the engine rejects keeps the build and says so", async () => {
    const engine = fakeEngine({
      calculate: () =>
        Promise.reject(new EngineError({ source: "build", error: { kind: "Corrupt" } })),
    });
    const { store } = renderSkills(undefined, engine);
    const before = store.getState().build;

    fireEvent.click(screen.getByRole("checkbox", { name: "Enabled" }));

    await expect
      .poll(() => toastStore().getState().items.at(-1))
      .toMatchObject({ tone: "error", title: "That change couldn't be calculated." });
    expect(store.getState().build).toBe(before);
  });

  it("XML the screen can't parse shows the generic error", () => {
    renderSkills({ format: "xml", text: "<PathOfBuilding2>" });

    expect(screen.getByText("This build's skills couldn't be read.")).toBeVisible();
  });
});
