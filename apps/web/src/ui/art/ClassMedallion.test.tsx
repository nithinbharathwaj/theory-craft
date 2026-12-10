import { fireEvent, render } from "@testing-library/react";
import type { ReactElement } from "react";
import { MemoryRouter } from "react-router";
import type { StoreApi } from "zustand";
import { describe, expect, it } from "vitest";

import { ART_BASE, loadedArtStore } from "../../test/classArt.ts";
import { ArtCredit } from "./ArtCredit.tsx";
import { type ArtState, ArtStoreProvider } from "./artStore.tsx";
import { ClassMedallion } from "./ClassMedallion.tsx";

const WITCH = { kind: "class", name: "Witch" } as const;
const DIR = `${ART_BASE}art/pob-0ed218c5/`;

function renderWith(store: StoreApi<ArtState> | undefined, ui: ReactElement) {
  const tree = store === undefined ? ui : <ArtStoreProvider store={store}>{ui}</ArtStoreProvider>;
  return render(<MemoryRouter>{tree}</MemoryRouter>);
}

describe("ClassMedallion", () => {
  it("shows the monogram and no image without class art", () => {
    const { container } = renderWith(undefined, <ClassMedallion subject={WITCH} size="xs" />);

    expect(container.querySelector("img")).toBeNull();
    expect(container).toHaveTextContent("W");
  });

  it("shows the medallion art at the medallion's CSS size", async () => {
    const store = await loadedArtStore();
    const { container } = renderWith(store, <ClassMedallion subject={WITCH} size="stack" />);

    const img = container.querySelector("img");
    expect(img).toHaveAttribute("src", `${DIR}witch-medallion-192.0000000000000004.webp`);
    expect(img).toHaveAttribute("sizes", "56px");
    expect(img).toHaveAttribute("alt", "");
  });

  it("falls back to the monogram for the session when its image fails", async () => {
    const store = await loadedArtStore();
    const first = renderWith(store, <ClassMedallion subject={WITCH} size="sm" />);
    const img = first.container.querySelector("img");
    if (img === null) throw new Error("no image rendered");

    fireEvent.error(img);
    first.unmount();
    const again = renderWith(store, <ClassMedallion subject={WITCH} size="sm" />);

    expect(again.container.querySelector("img")).toBeNull();
    expect(again.container).toHaveTextContent("W");
  });

  it("shows no art once game art is turned off", async () => {
    const store = await loadedArtStore();
    store.getState().setEnabled(false);
    const { container } = renderWith(store, <ClassMedallion subject={WITCH} size="sm" />);

    expect(container.querySelector("img")).toBeNull();
  });
});

describe("ArtCredit", () => {
  it("is hidden without class art", () => {
    const { container } = renderWith(undefined, <ArtCredit where="steps" />);

    expect(container).toBeEmptyDOMElement();
  });

  it("credits Grinding Gear Games and links About when art is shown", async () => {
    const store = await loadedArtStore();
    const { getByRole, container } = renderWith(store, <ArtCredit where="start" />);

    expect(container).toHaveTextContent(
      "Class art © Grinding Gear Games, from Path of Building's game files. theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games. About",
    );
    expect(getByRole("link", { name: "About" })).toHaveAttribute("href", "/about");
  });
});
