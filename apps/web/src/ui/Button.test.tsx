import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Button } from "./Button.tsx";

describe("Button", () => {
  it("runs onClick when enabled", () => {
    const onClick = vi.fn();
    render(<Button onClick={onClick}>Import build</Button>);

    fireEvent.click(screen.getByRole("button", { name: "Import build" }));

    expect(onClick).toHaveBeenCalledOnce();
  });

  it("stays focusable but ignores clicks when disabled", () => {
    const onClick = vi.fn();
    render(
      <Button variant="primary" disabled onClick={onClick}>
        Import build
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Import build" });

    fireEvent.click(button);

    expect(onClick).not.toHaveBeenCalled();
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).not.toHaveAttribute("disabled");
  });

  it("keeps its label and content box while busy and ignores clicks", () => {
    const onClick = vi.fn();
    const { rerender } = render(
      <Button variant="primary" busy={false} onClick={onClick}>
        Import build
      </Button>,
    );
    const idle = screen.getByRole("button", { name: "Import build" });
    const idleContent = idle.innerHTML.replaceAll(' aria-hidden="true"', "");

    rerender(
      <Button variant="primary" busy onClick={onClick}>
        Import build
      </Button>,
    );
    const busy = screen.getByRole("button", { name: "Import build" });
    fireEvent.click(busy);

    expect(busy).toHaveAttribute("aria-busy", "true");
    expect(busy.innerHTML.replaceAll(' aria-hidden="true"', "")).toBe(idleContent);
    expect(onClick).not.toHaveBeenCalled();
  });

  it("does not submit its form while disabled", () => {
    const onSubmit = vi.fn();
    render(
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        <Button type="submit" disabled>
          Save
        </Button>
      </form>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).not.toHaveBeenCalled();
  });
});
