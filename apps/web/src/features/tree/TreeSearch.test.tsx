import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { TreeSearch } from "./TreeSearch.tsx";
import { createTreeViewStore } from "./treeViewStore.ts";

const LIFE = [3, 5, 9];
const search = (query: string) => (query.trim().toLowerCase() === "life" ? LIFE : []);

function renderSearch() {
  const store = createTreeViewStore();
  render(<TreeSearch search={search} store={store} />);
  const input = screen.getByRole("searchbox", { name: "Search nodes" });
  const type = (text: string) => {
    fireEvent.change(input, { target: { value: text } });
  };
  return { store, input, type };
}

describe("TreeSearch", () => {
  it("counts the matches live and hands them to the view store", () => {
    const { store, type } = renderSearch();

    type("life");

    expect(screen.getByRole("status")).toHaveTextContent("3 matches");
    expect(store.getState().matches).toEqual(new Set(LIFE));
  });

  it("says No matches with the error border and dims nothing", () => {
    const { store, input, type } = renderSearch();

    type("chaos");

    expect(screen.getByRole("status")).toHaveTextContent("No matches");
    expect(input).toHaveAttribute("data-empty");
    expect(input).not.toHaveAttribute("aria-invalid");
    expect(store.getState().matches).toBeNull();
  });

  it("Enter flies to the next match, wrapping, and Shift+Enter to the previous", () => {
    const { store, input, type } = renderSearch();
    type("life");
    const flights: (number | undefined)[] = [];
    store.subscribe((state, previous) => {
      if (state.focus !== previous.focus) flights.push(state.focus?.node);
    });

    for (let i = 0; i < 4; i += 1) fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });

    expect(flights).toEqual([3, 5, 9, 3, 9]);
  });

  it("the previous and next buttons fly between matches and are disabled without any", () => {
    const { store, type } = renderSearch();
    const previous = screen.getByRole("button", { name: "Previous match" });
    expect(previous).toHaveAttribute("aria-disabled", "true");

    type("life");
    fireEvent.click(previous);

    expect(store.getState().focus).toEqual({ node: 9 });
    fireEvent.click(screen.getByRole("button", { name: "Next match" }));
    expect(store.getState().focus).toEqual({ node: 3 });
  });

  it("Esc clears the search and its matches", () => {
    const { store, input, type } = renderSearch();
    type("life");

    fireEvent.keyDown(input, { key: "Escape" });

    expect(input).toHaveValue("");
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    expect(store.getState().matches).toBeNull();
  });
});
