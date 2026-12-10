import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Menu, type MenuContent } from "./Menu.tsx";

const ITEMS: MenuContent = {
  kind: "items",
  items: [
    { id: "monk", label: "Monk" },
    { id: "mercenary", label: "Mercenary" },
    { id: "witch", label: "Witch" },
  ],
};

function renderMenu(content: MenuContent = ITEMS, onSelect = vi.fn<(id: string) => void>()) {
  render(
    <Menu
      label="Try an example"
      disabled={false}
      content={content}
      onOpen={vi.fn()}
      onSelect={onSelect}
    />,
  );
  const trigger = screen.getByRole("button", { name: "Try an example" });
  fireEvent.click(trigger);
  return { trigger, menu: screen.getByRole("menu", { name: "Try an example" }) };
}

describe("Menu", () => {
  it("opens with the first item focused", () => {
    const { trigger } = renderMenu();

    expect(trigger).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("menuitem", { name: "Monk" })).toHaveFocus();
  });

  it.each([
    ["ArrowUp", "Witch"],
    ["End", "Witch"],
    ["ArrowDown", "Mercenary"],
    ["w", "Witch"],
  ])("moves focus on %s", (key, expected) => {
    const { menu } = renderMenu();

    fireEvent.keyDown(menu, { key });

    expect(screen.getByRole("menuitem", { name: expected })).toHaveFocus();
  });

  it("closes on Escape and returns focus to its button", () => {
    const { trigger, menu } = renderMenu();

    fireEvent.keyDown(menu, { key: "Escape" });

    expect(menu).not.toBeVisible();
    expect(trigger).toHaveFocus();
  });

  it("closes on a pointer press outside it", () => {
    const { menu } = renderMenu();

    fireEvent.pointerDown(document.body);

    expect(menu).not.toBeVisible();
  });

  it("reports the picked item and closes", () => {
    const onSelect = vi.fn<(id: string) => void>();
    const { menu } = renderMenu(ITEMS, onSelect);

    fireEvent.click(screen.getByRole("menuitem", { name: "Witch" }));

    expect(onSelect).toHaveBeenCalledWith("witch");
    expect(menu).not.toBeVisible();
  });

  it("shows a message as a disabled item and keeps focus on the menu", () => {
    const { menu } = renderMenu({ kind: "message", text: "Loading examples…" });

    expect(screen.getByRole("menuitem", { name: "Loading examples…" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(menu).toHaveFocus();
  });
});
