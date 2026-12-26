import { Share } from "lucide-react";
import { useState } from "react";

import { useBuildStore } from "../../stores/build.tsx";
import { Button } from "../../ui/Button.tsx";
import { copyBuildCode } from "./copyBuildCode.ts";

export function ExportButton() {
  const input = useBuildStore((s) => s.build?.input);
  const [busy, setBusy] = useState(false);
  if (input === undefined) return null;

  const copy = () => {
    const copying = copyBuildCode(input);
    setBusy(true);
    void copying.finally(() => {
      setBusy(false);
    });
  };

  return (
    <Button
      variant="secondary"
      icon={<Share size={16} strokeWidth={1.5} aria-hidden="true" />}
      busy={busy}
      onClick={copy}
    >
      Export
    </Button>
  );
}
