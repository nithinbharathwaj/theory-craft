import { afterEach, describe, expect, it, vi } from "vitest";

import type { BuildText } from "../../engine/contract.ts";
import { exportCode } from "../../lib/library/exportCode.ts";
import { toastStore } from "../../ui/toast/toastStore.ts";
import { copyBuildCode } from "./copyBuildCode.ts";

const XML: BuildText = { format: "xml", text: "<PathOfBuilding2/>" };

class FakeClipboardItem {
  readonly data: Readonly<Record<string, unknown>>;

  constructor(data: Readonly<Record<string, unknown>>) {
    this.data = data;
  }
}

function stubClipboard(clipboard: {
  readonly write?: (items: readonly unknown[]) => Promise<void>;
  readonly writeText?: (text: string) => Promise<void>;
}) {
  Object.defineProperty(navigator, "clipboard", { value: clipboard, configurable: true });
}

function lastToast() {
  return toastStore().getState().items.at(-1);
}

describe("copyBuildCode", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    Reflect.deleteProperty(navigator, "clipboard");
  });

  it("writes a pending clipboard item before the code is ready, so the click still counts", async () => {
    vi.stubGlobal("ClipboardItem", FakeClipboardItem);
    const written: unknown[] = [];
    stubClipboard({
      write: (items) => {
        written.push(...items);
        return Promise.resolve();
      },
    });

    const copying = copyBuildCode(XML);

    expect(written).toHaveLength(1);
    await copying;
    const [item] = written;
    if (!(item instanceof FakeClipboardItem)) throw new Error("no clipboard item written");
    const blob = item.data["text/plain"];
    if (!(blob instanceof Promise)) throw new Error("the item's text is not pending");
    const resolved: unknown = await blob;
    if (!(resolved instanceof Blob)) throw new Error("the item's text is not a Blob");
    expect(resolved.type).toBe("text/plain");
    expect(await resolved.text()).toBe(await exportCode(XML));
    expect(lastToast()).toMatchObject({ tone: "success", title: "Build code copied" });
  });

  it("falls back to writeText where ClipboardItem is missing", async () => {
    const copied: string[] = [];
    stubClipboard({
      writeText: (text) => {
        copied.push(text);
        return Promise.resolve();
      },
    });

    await copyBuildCode(XML);

    expect(copied).toEqual([await exportCode(XML)]);
    expect(lastToast()).toMatchObject({ tone: "success", title: "Build code copied" });
  });

  it("reports a rejected clipboard item with an error toast", async () => {
    vi.stubGlobal("ClipboardItem", FakeClipboardItem);
    stubClipboard({ write: () => Promise.reject(new DOMException("denied", "NotAllowedError")) });

    await copyBuildCode(XML);

    expect(lastToast()).toMatchObject({ tone: "error", title: "Couldn't copy the build code" });
  });
});
