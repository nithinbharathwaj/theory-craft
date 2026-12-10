import { FileUp } from "lucide-react";
import { useRef } from "react";

import { Button } from "../../ui/Button.tsx";

interface OpenFileButtonProps {
  readonly disabled: boolean;
  readonly onFile: (file: File) => void;
}

export function OpenFileButton({ disabled, onFile }: OpenFileButtonProps) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <input
        ref={input}
        type="file"
        accept=".xml,.txt,text/plain,application/xml"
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
        onClick={() => input.current?.click()}
      >
        Open file…
      </Button>
    </>
  );
}
