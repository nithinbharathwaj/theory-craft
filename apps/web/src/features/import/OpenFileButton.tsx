import { FileUp } from "lucide-react";
import { useEffect, useRef } from "react";

import { Button } from "../../ui/Button.tsx";
import { shortcutBlocked } from "../../ui/shortcutGuard.ts";

export const OPEN_FILE_TYPES = ".build,.json,.xml,.txt,application/json,text/plain,application/xml";

interface OpenFileButtonProps {
  readonly disabled: boolean;
  readonly onFile: (file: File) => void;
}

export function OpenFileButton({ disabled, onFile }: OpenFileButtonProps) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (disabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const isOpen = event.key.toLowerCase() === "o" && (event.ctrlKey || event.metaKey);
      if (!isOpen || event.altKey || shortcutBlocked(event)) return;
      event.preventDefault();
      input.current?.click();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [disabled]);
  return (
    <>
      <input
        ref={input}
        type="file"
        accept={OPEN_FILE_TYPES}
        hidden
        onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = "";
          if (file !== undefined) onFile(file);
        }}
      />
      <Button
        variant="ghost"
        size="lg"
        disabled={disabled}
        icon={<FileUp size={16} strokeWidth={1.5} aria-hidden="true" />}
        aria-keyshortcuts="Control+O Meta+O"
        onClick={() => input.current?.click()}
      >
        Open file…
      </Button>
    </>
  );
}
