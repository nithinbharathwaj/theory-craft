import { FileUp } from "lucide-react";
import { useRef } from "react";

import { Button } from "../../ui/Button.tsx";

interface OpenFileButtonProps {
  readonly disabled: boolean;
  readonly onText: (text: string) => void;
}

export function OpenFileButton({ disabled, onText }: OpenFileButtonProps) {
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
          if (file !== undefined) file.text().then(onText, () => undefined);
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
