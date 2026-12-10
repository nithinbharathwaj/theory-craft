import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ANNOUNCE_DELAY_MS, AUTO_DISMISS_MS, EXIT_MS, ToastRegion } from "./ToastRegion.tsx";
import { type ToastInput, createToastStore } from "./toastStore.ts";

function setup(...toasts: ToastInput[]) {
  const store = createToastStore();
  render(<ToastRegion store={store} />);
  act(() => {
    for (const input of toasts) store.getState().push(input);
  });
  return store;
}

function advance(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}

function titles() {
  return screen
    .queryAllByRole("listitem")
    .flatMap((item) => item.querySelector("p")?.textContent ?? []);
}

function card(title: string): Element {
  const found = screen.getByText(title).closest("li")?.firstElementChild;
  if (found == null) throw new Error(`no toast titled ${title}`);
  return found;
}

const SAVED: ToastInput = { tone: "success", title: "Build saved" };

describe("ToastRegion", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("dismisses a success toast after 5s and its exit fade", () => {
    setup(SAVED);

    advance(AUTO_DISMISS_MS - 1);
    expect(titles()).toEqual(["Build saved"]);

    advance(1);
    advance(EXIT_MS);
    expect(titles()).toEqual([]);
  });

  it("pauses the timer while hovered and resumes with the time left", () => {
    setup(SAVED);
    const toast = card("Build saved");

    advance(3000);
    fireEvent.pointerEnter(toast);
    advance(10_000);
    advance(EXIT_MS);
    expect(toast).toBeInTheDocument();

    fireEvent.pointerLeave(toast);
    advance(2000 - 1);
    expect(toast).toBeInTheDocument();
    advance(1);
    advance(EXIT_MS);
    expect(toast).not.toBeInTheDocument();
  });

  it("pauses the timer while focus is inside", () => {
    setup(SAVED);
    const close = screen.getByRole("button", { name: "Dismiss notification" });

    act(() => {
      close.focus();
    });
    advance(10_000);
    advance(EXIT_MS);
    expect(titles()).toEqual(["Build saved"]);

    act(() => {
      close.blur();
    });
    advance(AUTO_DISMISS_MS);
    advance(EXIT_MS);
    expect(titles()).toEqual([]);
  });

  it.each(["warning", "error"] as const)("keeps a %s toast until it is closed", (tone) => {
    setup({ tone, title: "Engine restarted" });

    advance(60_000);
    expect(titles()).toEqual(["Engine restarted"]);

    fireEvent.click(screen.getByRole("button", { name: "Dismiss notification" }));
    advance(EXIT_MS);
    expect(titles()).toEqual([]);
  });

  it.each([
    ["success", "status", "alert"],
    ["warning", "status", "alert"],
    ["error", "alert", "status"],
  ] as const)("announces a %s toast once, in the %s region", (tone, role, other) => {
    setup({ tone, title: "Engine restarted", body: "Your build is safe." });

    advance(ANNOUNCE_DELAY_MS);

    expect(screen.getByRole(role)).toHaveTextContent(/^Engine restarted\. Your build is safe\.$/);
    expect(screen.getByRole(other)).toBeEmptyDOMElement();
    expect(card("Engine restarted")).not.toHaveAttribute("role");
  });

  it("announces the same message again when it is pushed twice", () => {
    const store = setup(SAVED);
    advance(ANNOUNCE_DELAY_MS);

    act(() => {
      store.getState().push(SAVED);
    });
    expect(screen.getByRole("status")).toBeEmptyDOMElement();

    advance(ANNOUNCE_DELAY_MS);
    expect(screen.getByRole("status")).toHaveTextContent("Build saved");
  });

  it("folds persistent toasts past 5 into one row and shows them all on request", () => {
    setup(
      ...Array.from({ length: 10 }, (_, i): ToastInput => ({
        tone: "warning",
        title: `W${String(i + 1)}`,
      })),
    );

    expect(titles()).toEqual(["W6", "W7", "W8", "W9", "W10"]);

    fireEvent.click(screen.getByRole("button", { name: "+5 more" }));

    expect(titles()).toHaveLength(10);
    expect(screen.queryByRole("button", { name: "+5 more" })).not.toBeInTheDocument();
  });

  it("evicts the oldest auto-dismissing toast past 3, never a warning or error", () => {
    setup(
      { tone: "warning", title: "One" },
      { tone: "success", title: "Two" },
      { tone: "error", title: "Three" },
      { tone: "info", title: "Four" },
    );

    expect(titles()).toEqual(["One", "Three", "Four"]);
  });

  it("collapses older persistent toasts instead of dropping them", () => {
    setup(
      ...["One", "Two", "Three", "Four"].map((title): ToastInput => ({ tone: "warning", title })),
    );

    expect(titles()).toEqual(["One", "Two", "Three", "Four"]);
    expect(
      ["One", "Two", "Three", "Four"].map((t) => card(t).className.includes("collapsed")),
    ).toEqual([true, false, false, false]);
  });

  it("never evicts the toast that has focus", () => {
    const store = setup(
      { tone: "success", title: "One" },
      { tone: "success", title: "Two" },
      { tone: "success", title: "Three" },
    );
    act(() => {
      screen.getAllByRole("button", { name: "Dismiss notification" })[0]?.focus();
    });

    act(() => {
      store.getState().push({ tone: "success", title: "Four" });
    });

    expect(titles()).toEqual(["One", "Three", "Four"]);
  });

  it("keeps the region and its two live regions in the page while empty", () => {
    setup();

    const region = screen.getByRole("region", { name: "Notifications" });
    expect(region).toContainElement(screen.getByRole("status"));
    expect(region).toContainElement(screen.getByRole("alert"));
    expect(region.querySelector("ol")).not.toHaveAttribute("aria-live");
  });

  it.each([
    ["the previous toast", 2, "Dismiss notification"],
    ["the main content", 1, "main"],
  ])("moves focus to %s when a toast is closed from the keyboard", (_name, count, expected) => {
    render(<main id="main" tabIndex={-1} aria-label="main" />);
    setup(
      ...["One", "Two"].slice(0, count).map((title): ToastInput => ({ tone: "warning", title })),
    );
    const close = screen.getAllByRole("button", { name: "Dismiss notification" }).at(-1);
    act(() => {
      close?.focus();
    });

    fireEvent.click(close ?? document.body);

    expect(document.activeElement).not.toBe(close);
    expect(document.activeElement).toBe(
      expected === "main"
        ? screen.getByRole("main")
        : screen.getAllByRole("button", { name: "Dismiss notification" })[0],
    );
  });

  it("runs the action and closes the toast", () => {
    const onAction = vi.fn();
    setup({ tone: "info", title: "Build deleted", action: { label: "Undo", onAction } });

    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    advance(EXIT_MS);

    expect(onAction).toHaveBeenCalledOnce();
    expect(titles()).toEqual([]);
  });
});
