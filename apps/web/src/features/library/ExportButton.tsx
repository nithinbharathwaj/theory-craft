import { Share } from "lucide-react";
import { useState } from "react";

import { exportCode } from "../../lib/library/exportCode.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { Button } from "../../ui/Button.tsx";
import { toast } from "../../ui/toast/toastStore.ts";

const COPIED = "Build code copied";
const COPIED_BODY = "Paste it into Path of Building or theory-craft to open the build.";
const COPY_FAILED = "Couldn't copy the build code";
const COPY_FAILED_BODY =
  "This browser blocked the clipboard. Allow clipboard access and try again.";

export function ExportButton() {
  const input = useBuildStore((s) => s.build?.input);
  const [busy, setBusy] = useState(false);
  if (input === undefined) return null;

  const copy = async () => {
    setBusy(true);
    try {
      await navigator.clipboard.writeText(await exportCode(input));
      toast({ tone: "success", title: COPIED, body: COPIED_BODY });
    } catch {
      toast({ tone: "error", title: COPY_FAILED, body: COPY_FAILED_BODY });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Button
      variant="secondary"
      icon={<Share size={16} strokeWidth={1.5} aria-hidden="true" />}
      busy={busy}
      onClick={() => void copy()}
    >
      Export
    </Button>
  );
}
