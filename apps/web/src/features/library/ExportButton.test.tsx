import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { BuildText } from "../../engine/contract.ts";
import { BuildStoreProvider, createBuildStore } from "../../stores/build.tsx";
import { fakeEngine } from "../../test/fakeEngine.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { ExportButton } from "./ExportButton.tsx";

const CODE: BuildText = { format: "code", text: "eJw-abc=" };

function stubClipboard(writeText: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
}

async function renderWithBuild(input?: BuildText) {
  const store = createBuildStore({ engine: fakeEngine() });
  if (input !== undefined) await store.getState().importBuild(input);
  render(
    <BuildStoreProvider store={store}>
      <ExportButton />
    </BuildStoreProvider>,
  );
}

function lastToast() {
  return toastStore().getState().items.at(-1);
}

describe("ExportButton", () => {
  afterEach(() => {
    Reflect.deleteProperty(navigator, "clipboard");
  });

  it("copies the open build's code and confirms with a toast", async () => {
    const copied: string[] = [];
    stubClipboard((text) => {
      copied.push(text);
      return Promise.resolve();
    });
    await renderWithBuild(CODE);

    fireEvent.click(screen.getByRole("button", { name: "Export" }));

    await expect.poll(lastToast).toMatchObject({ tone: "success", title: "Build code copied" });
    expect(copied).toEqual(["eJw-abc="]);
  });

  it("explains a blocked clipboard with an error toast", async () => {
    stubClipboard(() => Promise.reject(new DOMException("denied", "NotAllowedError")));
    await renderWithBuild(CODE);

    fireEvent.click(screen.getByRole("button", { name: "Export" }));

    await expect.poll(lastToast).toMatchObject({
      tone: "error",
      title: "Couldn't copy the build code",
    });
  });

  it("renders nothing without an open build", async () => {
    await renderWithBuild();

    expect(screen.queryByRole("button", { name: "Export" })).toBeNull();
  });
});
