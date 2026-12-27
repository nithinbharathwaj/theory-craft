import { fireEvent, render, screen, within } from "@testing-library/react";
import { useId } from "react";
import { describe, expect, it, vi } from "vitest";

import { Dialog } from "./Dialog.tsx";

function Note({ unsaved, onClose }: { unsaved: string | undefined; onClose: () => void }) {
  const titleId = useId();
  return (
    <Dialog open labelledBy={titleId} unsaved={unsaved} onClose={onClose}>
      <h2 id={titleId}>Note</h2>
      <textarea aria-label="Text" data-initial-focus />
    </Dialog>
  );
}

function renderNote(unsaved?: string) {
  const onClose = vi.fn<() => void>();
  render(<Note unsaved={unsaved} onClose={onClose} />);
  return { onClose, dialog: screen.getByRole("dialog", { name: "Note" }) };
}

describe("Dialog", () => {
  it("opens modal with focus on its initial-focus element", () => {
    const { dialog } = renderNote();

    expect(dialog).toHaveAttribute("open");
    expect(within(dialog).getByRole("textbox", { name: "Text" })).toHaveFocus();
  });

  it("closes on Esc when nothing is unsaved", () => {
    const { dialog, onClose } = renderNote();

    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(onClose).toHaveBeenCalledOnce();
    expect(dialog).not.toHaveAttribute("open");
  });

  it("asks before discarding unsaved input on Esc, and keeps it on Keep editing", () => {
    const { dialog, onClose } = renderNote("Discard your note?");

    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(within(dialog).getByRole("alert")).toHaveTextContent("Discard your note?");
    expect(within(dialog).getByRole("button", { name: "Keep editing" })).toHaveFocus();
    fireEvent.click(within(dialog).getByRole("button", { name: "Keep editing" }));
    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
    expect(dialog).toHaveAttribute("open");
  });

  it("closes once a discard is confirmed", () => {
    const { dialog, onClose } = renderNote("Discard your note?");

    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Discard" }));

    expect(onClose).toHaveBeenCalledOnce();
    expect(dialog).not.toHaveAttribute("open");
  });

  it("dismisses the discard question on a second Esc without closing", () => {
    const { dialog, onClose } = renderNote("Discard your note?");

    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("asks rather than closing when the browser cancels it with unsaved input", () => {
    const { dialog, onClose } = renderNote("Discard your note?");
    const cancel = new Event("cancel", { cancelable: true });

    fireEvent(dialog, cancel);

    expect(cancel.defaultPrevented).toBe(true);
    expect(within(dialog).getByRole("alert")).toBeVisible();
    expect(onClose).not.toHaveBeenCalled();
  });
});
