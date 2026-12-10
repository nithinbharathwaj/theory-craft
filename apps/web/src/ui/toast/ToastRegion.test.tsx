import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AUTO_DISMISS_MS, EXIT_MS, ToastRegion } from "./ToastRegion.tsx";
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
    expect(screen.getByRole("status")).toHaveTextContent("Build saved");

    advance(1);
    advance(EXIT_MS);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("pauses the timer while hovered and resumes with the time left", () => {
    setup(SAVED);
    const toast = screen.getByRole("status");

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
    expect(screen.getByRole("status")).toBeInTheDocument();

    act(() => {
      close.blur();
    });
    advance(AUTO_DISMISS_MS);
    advance(EXIT_MS);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it.each([
    ["warning", "status"],
    ["error", "alert"],
  ] as const)("keeps a %s toast until it is closed, as role %s", (tone, role) => {
    setup({ tone, title: "Engine restarted" });

    advance(60_000);
    expect(screen.getByRole(role)).toHaveTextContent("Engine restarted");

    fireEvent.click(screen.getByRole("button", { name: "Dismiss notification" }));
    advance(EXIT_MS);
    expect(screen.queryByRole(role)).not.toBeInTheDocument();
  });

  it("keeps only the newest 3 toasts", () => {
    setup(
      ...["One", "Two", "Three", "Four"].map((title): ToastInput => ({ tone: "warning", title })),
    );

    expect(screen.getAllByRole("status").map((t) => t.querySelector("p")?.textContent)).toEqual([
      "Two",
      "Three",
      "Four",
    ]);
  });

  it("runs the action and closes the toast", () => {
    const onAction = vi.fn();
    setup({ tone: "info", title: "Build deleted", action: { label: "Undo", onAction } });

    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    advance(EXIT_MS);

    expect(onAction).toHaveBeenCalledOnce();
    expect(screen.queryByRole("region", { name: "Notifications" })).not.toBeInTheDocument();
  });
});
