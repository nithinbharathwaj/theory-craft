import { render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";

import type { Output } from "../../engine/contract.ts";
import { ResistancesTile } from "./ResistancesTile.tsx";
import { AttributesTile, DefencesTile, PoolsTile } from "./StatTiles.tsx";

const OUTPUT: Output = {
  Str: 7,
  Dex: 11,
  Int: 11,
  Life: 1195,
  Mana: 424,
  Spirit: 100,
  EnergyShield: 0,
  Evasion: 7,
  Armour: 0,
  FireResist: -50,
  FireResistOverCap: 0,
  MissingFireResist: 125,
  ColdResist: 79,
  ColdResistOverCap: 21,
  MissingColdResist: 0,
  LightningResist: 75,
  LightningResistOverCap: 0,
  MissingLightningResist: 0,
  ChaosResist: 0,
  ChaosResistOverCap: 0,
  MissingChaosResist: 75,
};

function renderTiles(output: Output | undefined) {
  const tiles = (
    <>
      <ResistancesTile output={output} />
      <AttributesTile output={output} />
      <DefencesTile output={output} />
      <PoolsTile output={output} history={{}} />
    </>
  );
  render(
    <MemoryRouter initialEntries={["/b/b1"]}>
      <Routes>
        <Route path="/b/:buildId" element={tiles} />
      </Routes>
    </MemoryRouter>,
  );
}

function tile(name: string): HTMLElement {
  return screen.getByRole("region", { name });
}

function statValues(region: HTMLElement): (string | null)[][] {
  return within(region)
    .getAllByRole("term")
    .map((term) => [
      term.textContent,
      term.nextElementSibling?.querySelector(".visually-hidden")?.textContent ?? null,
    ]);
}

describe("stat tiles", () => {
  it("counts resistances at cap and captions each meter", () => {
    renderTiles(OUTPUT);

    const resistances = tile("Resistances");
    expect(resistances).toHaveTextContent("2 of 4 at cap");
    expect(resistances).toHaveTextContent("125% below the 75% cap");
    expect(resistances).toHaveTextContent("Capped, 21% over");
    expect(within(resistances).getByText("Capped")).toBeInTheDocument();
    expect(within(resistances).getByRole("meter", { name: "Fire" })).toHaveAttribute(
      "aria-valuetext",
      "-50%, Below 0%",
    );
  });

  it("links the resistances to the fire resistance breakdown", () => {
    renderTiles(OUTPUT);

    expect(within(tile("Resistances")).getByRole("link", { name: "Breakdown" })).toHaveAttribute(
      "href",
      "/b/b1/calcs?stat=FireResist",
    );
  });

  it("shows chaos resistance as Immune and at cap under Chaos Inoculation", () => {
    renderTiles({ ...OUTPUT, ChaosInoculation: true, ChaosResist: -12.5 });

    const resistances = tile("Resistances");
    expect(resistances).toHaveTextContent("3 of 4 at cap");
    expect(within(resistances).getByText("Immune")).toBeInTheDocument();
  });

  it("lists attributes and defences with their values", () => {
    renderTiles(OUTPUT);

    expect(statValues(tile("Attributes"))).toEqual([
      ["Strength", "7"],
      ["Dexterity", "11"],
      ["Intelligence", "11"],
    ]);
    expect(statValues(tile("Defences"))).toEqual([
      ["Armour", "0"],
      ["Evasion", "7"],
      ["Energy shield", "0"],
    ]);
  });

  it("shows the four pools in the Pools tile", () => {
    renderTiles(OUTPUT);

    expect(
      within(tile("Pools"))
        .getAllByRole("term")
        .map((term) => term.textContent),
    ).toEqual(["Life", "Energy Shield", "Mana", "Spirit"]);
  });

  it("shows busy skeletons while there is no result", () => {
    renderTiles(undefined);

    for (const name of ["Resistances", "Attributes", "Defences", "Pools"]) {
      expect(tile(name)).toHaveAttribute("aria-busy", "true");
    }
    expect(screen.queryByText(/of 4/)).toBeNull();
  });
});
