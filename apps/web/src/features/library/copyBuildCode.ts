import type { BuildText } from "../../engine/contract.ts";
import { exportCode } from "../../lib/library/exportCode.ts";
import { toast } from "../../ui/toast/toastStore.ts";

function writeCode(code: Promise<string>): Promise<void> {
  if ("ClipboardItem" in globalThis) {
    const blob = code.then((text) => new Blob([text], { type: "text/plain" }));
    return navigator.clipboard.write([new ClipboardItem({ "text/plain": blob })]);
  }
  return code.then((text) => navigator.clipboard.writeText(text));
}

export async function copyBuildCode(input: BuildText): Promise<void> {
  try {
    await writeCode(exportCode(input));
    toast({
      tone: "success",
      title: "Build code copied",
      body: "Paste it into Path of Building or theory-craft to open the build.",
    });
  } catch {
    toast({
      tone: "error",
      title: "Couldn't copy the build code",
      body: "This browser blocked the clipboard. Allow clipboard access and try again.",
    });
  }
}
