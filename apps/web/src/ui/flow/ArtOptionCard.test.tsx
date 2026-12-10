import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import type { StoreApi } from "zustand";
import { describe, expect, it, vi } from "vitest";

import { loadedArtStore } from "../../test/classArt.ts";
import { type ArtState, ArtStoreProvider } from "../art/artStore.tsx";
import { ArtOptionCard } from "./ArtOptionCard.tsx";
import css from "./ArtOptionCard.module.css?raw";

const WITCH = { kind: "class", name: "Witch" } as const;
const MONK = { kind: "class", name: "Monk" } as const;

function Group({ onConfirm }: { readonly onConfirm: (value: string) => void }) {
  const [value, setValue] = useState<string | undefined>(undefined);
  return (
    <fieldset>
      <legend>Choose a class</legend>
      {[WITCH, MONK].map((subject, index) => (
        <ArtOptionCard
          key={subject.name}
          name="class"
          value={subject.name.toLowerCase()}
          checked={value === subject.name.toLowerCase()}
          title={subject.name}
          label={`${subject.name}. Intelligence.`}
          face={{ kind: "art", subject, focus: "Intelligence" }}
          index={index}
          onSelect={setValue}
          onConfirm={onConfirm}
        />
      ))}
      <ArtOptionCard
        name="class"
        value="later"
        checked={value === "later"}
        title="Decide later"
        label="Decide later. Start without one."
        face={{ kind: "later", caption: "Start without one." }}
        index={2}
        onSelect={setValue}
      />
    </fieldset>
  );
}

function renderGroup(
  store?: StoreApi<ArtState>,
  onConfirm: (value: string) => void = () => undefined,
) {
  const group = <Group onConfirm={onConfirm} />;
  return render(
    store === undefined ? group : <ArtStoreProvider store={store}>{group}</ArtStoreProvider>,
  );
}

function mediaBlock(query: string): string {
  const start = css.indexOf(`@media ${query} {`);
  return start < 0 ? "" : css.slice(start, css.indexOf("\n}\n", start));
}

describe("ArtOptionCard", () => {
  it("is a native radio in one group, named by its label text", () => {
    renderGroup();

    const radios = screen.getAllByRole("radio");
    expect(radios.map((radio) => radio.getAttribute("name"))).toEqual(["class", "class", "class"]);
    expect(screen.getByRole("radio", { name: "Witch. Intelligence." })).not.toBeChecked();
    expect(screen.getByRole("radio", { name: "Decide later. Start without one." })).toBeVisible();
  });

  it("confirms the card on double-click, after selecting it", () => {
    const confirmed = vi.fn<(value: string) => void>();
    renderGroup(undefined, confirmed);
    const witch = screen.getByRole("radio", { name: "Witch. Intelligence." });
    const label = witch.closest("label");
    if (label === null) throw new Error("the radio is not in a label");

    fireEvent.doubleClick(label);

    expect(confirmed).toHaveBeenCalledWith("witch");
    expect(witch).toBeChecked();
  });

  it("shows monograms and no images without class art", () => {
    const { container } = renderGroup();

    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("W")).toBeInTheDocument();
    expect(screen.getByText("M")).toBeInTheDocument();
  });

  it("shows the card art for a class in the manifest and the monogram for one that is not", async () => {
    const { container } = renderGroup(await loadedArtStore());

    const images = container.querySelectorAll("img");
    expect(images).toHaveLength(1);
    expect(images[0]?.getAttribute("src")).toMatch(/witch-card-480\.[0-9a-f]{16}\.webp$/);
    expect(images[0]).toHaveAttribute("alt", "");
  });

  it("falls back to its monogram when its image fails", async () => {
    const { container } = renderGroup(await loadedArtStore());
    const img = container.querySelector("img");
    if (img === null) throw new Error("no image rendered");

    fireEvent.error(img);

    expect(container.querySelector("img")).toBeNull();
  });

  it("shows no card art with Save-Data on", async () => {
    const store = await loadedArtStore();
    store.setState({ saveData: true });
    const { container } = renderGroup(store);

    expect(container.querySelector("img")).toBeNull();
  });

  it("hides the art and outlines the selected card under forced colours", () => {
    const forced = mediaBlock("(forced-colors: active)");

    expect(forced).toMatch(/\.art \{\s*display: none;/);
    expect(forced).toMatch(/\.selected \.frame \{\s*border: 3px solid Highlight;/);
  });
});
