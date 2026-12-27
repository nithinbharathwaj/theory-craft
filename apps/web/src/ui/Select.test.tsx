import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Select, type SelectOption } from "./Select.tsx";

const OPTIONS: readonly SelectOption[] = [
  { value: "", label: "No ascendancy" },
  { value: "Witch1", label: "Infernalist" },
  { value: "Witch2", label: "Blood Mage" },
  { value: "Witch3", label: "Lich" },
];

function renderSelect({ value = "Witch1", busy = false } = {}) {
  const onChange = vi.fn<(value: string) => void>();
  const view = render(
    <Select label="Ascendancy" value={value} options={OPTIONS} busy={busy} onChange={onChange} />,
  );
  const combobox = screen.getByRole("combobox", { name: "Ascendancy" });
  combobox.focus();
  return { combobox, onChange, view };
}

function activeOption(combobox: HTMLElement): string | null {
  const id = combobox.getAttribute("aria-activedescendant");
  return id === null ? null : (document.getElementById(id)?.textContent ?? null);
}

describe("Select", () => {
  it("shows the chosen option's label and opens on ArrowDown with it active", () => {
    const { combobox } = renderSelect();

    expect(combobox).toHaveTextContent("Infernalist");
    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    expect(combobox).toHaveAttribute("aria-expanded", "true");
    expect(activeOption(combobox)).toBe("Infernalist");
    expect(screen.getByRole("option", { name: "Infernalist" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("moving through the options commits nothing until one is chosen, and keeps focus", () => {
    const { combobox, onChange } = renderSelect();

    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    expect(activeOption(combobox)).toBe("Lich");
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(onChange).toHaveBeenCalledExactlyOnceWith("Witch3");
    expect(combobox).toHaveAttribute("aria-expanded", "false");
    expect(combobox).toHaveFocus();
  });

  it.each([
    ["Home", "No ascendancy"],
    ["End", "Lich"],
    ["b", "Blood Mage"],
  ])("moves to the option %s names while open", (key, want) => {
    const { combobox } = renderSelect();
    fireEvent.keyDown(combobox, { key: " " });

    fireEvent.keyDown(combobox, { key });

    expect(activeOption(combobox)).toBe(want);
  });

  it("stops at the last option instead of wrapping", () => {
    const { combobox } = renderSelect({ value: "Witch3" });
    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    expect(activeOption(combobox)).toBe("Lich");
  });

  it.each(["Escape", "Tab"])("closes on %s without committing", (key) => {
    const { combobox, onChange } = renderSelect();
    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    fireEvent.keyDown(combobox, { key });

    expect(combobox).toHaveAttribute("aria-expanded", "false");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("commits a clicked option and keeps focus on the combobox", () => {
    const { combobox, onChange } = renderSelect();
    fireEvent.click(combobox);

    fireEvent.click(screen.getByRole("option", { name: "Blood Mage" }));

    expect(onChange).toHaveBeenCalledExactlyOnceWith("Witch2");
    expect(combobox).toHaveFocus();
  });

  it("choosing the option already chosen commits nothing", () => {
    const { combobox, onChange } = renderSelect();
    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(onChange).not.toHaveBeenCalled();
  });

  it("closes on a pointer press outside it", () => {
    const { combobox } = renderSelect();
    fireEvent.click(combobox);

    fireEvent.pointerDown(document.body);

    expect(combobox).toHaveAttribute("aria-expanded", "false");
  });

  it("while busy stays focusable but aria-disabled and does not open", () => {
    const { combobox, onChange } = renderSelect({ busy: true });

    fireEvent.keyDown(combobox, { key: "ArrowDown" });
    fireEvent.click(combobox);

    expect(combobox).toHaveFocus();
    expect(combobox).toHaveAttribute("aria-disabled", "true");
    expect(combobox).not.toBeDisabled();
    expect(combobox).toHaveAttribute("aria-expanded", "false");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("an open list closes when it turns busy and keeps focus", () => {
    const { combobox, onChange, view } = renderSelect();
    fireEvent.keyDown(combobox, { key: "ArrowDown" });

    view.rerender(
      <Select label="Ascendancy" value="Witch1" options={OPTIONS} busy onChange={onChange} />,
    );
    fireEvent.keyDown(combobox, { key: "Enter" });

    expect(combobox).toHaveAttribute("aria-expanded", "false");
    expect(combobox).toHaveFocus();
    expect(onChange).not.toHaveBeenCalled();
  });
});
