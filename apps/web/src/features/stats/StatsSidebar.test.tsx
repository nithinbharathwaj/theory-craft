import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { CalcResult, Output } from "../../engine/contract.ts";
import { StatsSidebar } from "./StatsSidebar.tsx";

const BASE: Output = {
  Str: 7,
  Dex: 11,
  Int: 11,
  Life: 1195,
  LifeUnreserved: 1195,
  Mana: 424,
  ManaUnreserved: 424,
  Spirit: 100,
  SpiritUnreserved: 100,
  EnergyShield: 0,
  Evasion: 7,
  Armour: 0,
  FireResist: -50,
  FireResistOverCap: 0,
  MissingFireResist: 126,
  ColdResist: 79,
  ColdResistOverCap: 21,
  MissingColdResist: 0,
  LightningResist: 60,
  LightningResistOverCap: 0,
  MissingLightningResist: 15,
  ChaosResist: 0,
  ChaosResistOverCap: 0,
  MissingChaosResist: 75,
};

function renderSidebar(output: Partial<Output> = {}, diagnostics: CalcResult["diagnostics"] = []) {
  const result: CalcResult = {
    output: { ...BASE, ...output },
    diagnostics,
    skillFlags: [],
    allocatedNodes: [],
    timings: { totalMs: 4 },
  };
  render(<StatsSidebar result={result} history={{}} />);
  return screen.getByRole("complementary", { name: "Build stats" });
}

function rowValue(sidebar: HTMLElement, label: string): string {
  const term = within(sidebar).getByText(label, { selector: "dt" });
  const values = term.parentElement?.querySelectorAll("dd");
  return values?.item(values.length - 1).textContent ?? "";
}

describe("StatsSidebar", () => {
  it("formats rows like PoB and hides zero rows that have no condition", () => {
    const sidebar = renderSidebar();

    expect(rowValue(sidebar, "Total Life")).toBe("1,195");
    expect(rowValue(sidebar, "Fire Resistance")).toBe("−50%, Below 0%");
    expect(within(sidebar).queryByText("Armour", { selector: "dt" })).toBeNull();
    expect(within(sidebar).queryByText("Unreserved Life", { selector: "dt" })).toBeNull();
  });

  it("shows the over-cap figure after a capped resistance and describes the meter", () => {
    const sidebar = renderSidebar();

    expect(rowValue(sidebar, "Cold Resistance")).toBe("79% (+21%)");
    expect(within(sidebar).getByRole("meter", { name: "Cold Resistance" })).toHaveAttribute(
      "aria-valuetext",
      "79%, capped, 21% over cap",
    );
  });

  it("explains a resistance below its cap and clamps a negative meter to zero", () => {
    const sidebar = renderSidebar();

    expect(within(sidebar).getByRole("meter", { name: "Lightning Resistance" })).toHaveAttribute(
      "aria-valuetext",
      "60%, 15% below the 75% cap",
    );
    expect(within(sidebar).getByRole("meter", { name: "Fire Resistance" })).toHaveAttribute(
      "aria-valuenow",
      "0",
    );
  });

  it("shows the unreserved rows and KPI line only when below the total", () => {
    const sidebar = renderSidebar({ LifeUnreserved: 900, LifeUnreservedPercent: 75 });

    const rows = within(sidebar).getAllByText("Unreserved Life", { selector: "dt" });
    expect(rows.map((term) => term.nextElementSibling?.textContent)).toEqual(["900", "75%"]);
    expect(within(sidebar).getByText("Unreserved 900")).toBeInTheDocument();
  });

  it("collects an unmet attribute requirement into the issues banner", () => {
    const sidebar = renderSidebar({ ReqStr: 40 });

    expect(within(sidebar).getByRole("status")).toHaveTextContent(
      "1 issueYou do not meet the Strength requirement.",
    );
    expect(rowValue(sidebar, "Strength Required")).toBe(
      "40, You do not meet the Strength requirement.",
    );
  });

  it("shows a stat row's over-cap figure after its value", () => {
    const sidebar = renderSidebar({ EffectiveBlockChance: 75, BlockChanceOverCap: 12 });

    expect(rowValue(sidebar, "Block Chance")).toBe("75.000% (+12%)");
  });

  it("says in the footer that some stats aren't calculated when a mechanic is unsupported", () => {
    const sidebar = renderSidebar({}, [
      { code: "unsupported-mechanic", severity: "warning", message: "Keystones" },
    ]);

    expect(sidebar.querySelector("footer")).toHaveTextContent(
      /^Calculated in 4 ms · Some stats aren't calculated yet$/,
    );
  });

  it("keeps the footer to the timing when every mechanic is supported", () => {
    const sidebar = renderSidebar({}, [
      { code: "unparsed-mod", severity: "warning", message: "1 modifier isn't understood" },
    ]);

    expect(sidebar.querySelector("footer")).toHaveTextContent(/^Calculated in 4 ms$/);
  });

  it("shows chaos resistance with an immune note under Chaos Inoculation", () => {
    const sidebar = renderSidebar({ ChaosInoculation: true, ChaosResist: -12.5 });

    expect(rowValue(sidebar, "Chaos Resistance")).toBe("−12.5% (Immune)");
  });

  it("lists a stat the engine couldn't calculate with the requirement issues", () => {
    const sidebar = renderSidebar({ ReqStr: 40 }, [
      {
        code: "non-finite-stat",
        severity: "warning",
        message: "Armour couldn't be calculated",
        source: "Engine",
      },
      { code: "unparsed-mod", severity: "warning", message: "1 modifier isn't understood" },
    ]);

    expect(
      within(within(sidebar).getByRole("status"))
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual(["Armour couldn't be calculated", "You do not meet the Strength requirement."]);
  });

  it("lists an engine error as an issue", () => {
    const sidebar = renderSidebar({}, [
      { code: "tree-version", severity: "error", message: "The tree version is unknown" },
    ]);

    expect(within(sidebar).getByRole("status")).toHaveTextContent(
      "1 issueThe tree version is unknown",
    );
  });

  it("shows a dash for a headline stat that is not a finite number", () => {
    const sidebar = renderSidebar({ Life: Number.NaN });

    expect(
      within(sidebar).getByText("Life", { selector: "dt" }).nextElementSibling,
    ).toHaveTextContent("—");
  });
});

describe("StatsSidebar KPI tiles", () => {
  const result = (life: number): CalcResult => ({
    output: { ...BASE, Life: life },
    diagnostics: [],
    skillFlags: [],
    allocatedNodes: [],
    timings: { totalMs: 4 },
  });
  const lifeTile = (): HTMLElement => {
    const sidebar = screen.getByRole("complementary", { name: "Build stats" });
    const value = within(sidebar).getByText("Life", { selector: "dt" }).nextElementSibling;
    if (!(value instanceof HTMLElement)) throw new Error("the Life tile has no value");
    return value;
  };

  const frames = vi.fn<(callback: FrameRequestCallback) => number>().mockReturnValue(1);

  beforeEach(() => {
    frames.mockClear();
    document.documentElement.style.setProperty("--tc-motion-duration-countUp", "640ms");
    vi.spyOn(window, "requestAnimationFrame").mockImplementation(frames);
    vi.spyOn(window, "cancelAnimationFrame").mockReturnValue(undefined);
  });

  afterEach(() => {
    document.documentElement.style.removeProperty("--tc-motion-duration-countUp");
    vi.restoreAllMocks();
  });

  it("shows the first value as is, without counting", () => {
    render(<StatsSidebar result={result(1195)} history={{}} />);

    expect(frames).not.toHaveBeenCalled();
    expect(lifeTile().querySelector("[aria-hidden]")).toHaveTextContent("1,195");
  });

  it("counts towards a committed change while naming the new value at once", () => {
    const { rerender } = render(<StatsSidebar result={result(1195)} history={{}} />);

    rerender(<StatsSidebar result={result(1300)} history={{}} />);

    expect(frames).toHaveBeenCalled();
    expect(lifeTile().querySelector("[aria-hidden]")).toHaveTextContent("1,195");
    expect(within(lifeTile()).getByText("1,300")).toHaveClass("visually-hidden");
  });
});

describe("StatsSidebar loading", () => {
  it("shows skeletons and says it is calculating before the first result", () => {
    render(<StatsSidebar result={undefined} history={{}} />);
    const sidebar = screen.getByRole("complementary", { name: "Build stats" });

    expect(sidebar).toHaveTextContent("Calculating…");
    expect(
      within(sidebar).getByText("Loading build stats").closest('[aria-busy="true"]'),
    ).not.toBeNull();
    expect(within(sidebar).queryByRole("meter")).toBeNull();
  });

  it("has a collapsed Stats disclosure that controls the stats body", () => {
    const sidebar = renderSidebar();
    const toggle = within(sidebar).getByRole("button", { name: "Stats" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    const body = document.getElementById(toggle.getAttribute("aria-controls") ?? "");
    expect(body).toContainElement(within(sidebar).getByText("Strength"));

    fireEvent.click(toggle);

    expect(toggle).toHaveAttribute("aria-expanded", "true");
  });

  it("makes the stats body a focusable region only while it scrolls", () => {
    expect(within(renderSidebar()).queryByRole("region")).toBeNull();
    cleanup();

    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(900);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(400);
    try {
      const region = within(renderSidebar()).getByRole("region", { name: "Build stats" });
      expect(region).toHaveAttribute("tabindex", "0");
    } finally {
      vi.restoreAllMocks();
    }
  });
});
