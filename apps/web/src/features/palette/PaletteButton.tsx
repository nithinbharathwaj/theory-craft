import { Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";
import { useNavigate } from "react-router";

import { EngineError } from "../../engine/EngineError.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { useSingleKeyShortcuts } from "../../stores/preferencesContext.tsx";
import { Kbd, isApplePlatform } from "../../ui/Kbd.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
import { describeImportFailure } from "../import/importErrors.ts";
import { OPEN_FILE_TYPES } from "../import/OpenFileButton.tsx";
import { isTextField } from "../start/pastedBuild.ts";
import { CommandPalette } from "./CommandPalette.tsx";
import styles from "./PaletteButton.module.css";
import type { PaletteItem } from "./search.ts";

export const EXAMPLE_FAILED =
  "Something went wrong while opening it. Try again or reload the page.";

function isToggle(event: KeyboardEvent): boolean {
  return (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "k";
}

function isSlash(event: KeyboardEvent): boolean {
  return (
    event.key === "/" &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !isTextField(event.target) &&
    document.querySelector("dialog[open]") === null
  );
}

export function PaletteButton({ onOpenShortcuts }: { readonly onOpenShortcuts: () => void }) {
  const [open, setOpen] = useState(false);
  const navigate = useNavigate();
  const importBuild = useBuildStore((s) => s.importBuild);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion);
  const slashOpens = useSingleKeyShortcuts();
  const picker = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isToggle(event)) {
        event.preventDefault();
        setOpen((wasOpen) => !wasOpen);
      } else if (slashOpens && isSlash(event)) {
        event.preventDefault();
        setOpen(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [slashOpens]);

  const openExample = async (code: string) => {
    try {
      const build = await importBuild({ format: "code", text: code });
      if (build !== undefined) await navigate(`/b/${build.id}`);
    } catch (err: unknown) {
      toast({
        tone: "error",
        title: "Couldn't open the example",
        body:
          err instanceof EngineError
            ? describeImportFailure(err.failure, "code", treeVersion)
            : EXAMPLE_FAILED,
      });
    }
  };

  const run = (item: PaletteItem) => {
    flushSync(() => {
      setOpen(false);
    });
    switch (item.action.kind) {
      case "navigate":
        void navigate(item.action.to);
        break;
      case "example":
        void openExample(item.action.code);
        break;
      case "shortcuts":
        onOpenShortcuts();
        break;
      case "planner-file":
        picker.current?.click();
        break;
    }
  };

  return (
    <>
      <input
        ref={picker}
        type="file"
        accept={OPEN_FILE_TYPES}
        hidden
        onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = "";
          if (file !== undefined) void navigate("/import", { state: { file } });
        }}
      />
      <button
        type="button"
        className={styles.button}
        aria-haspopup="dialog"
        aria-keyshortcuts="Control+K Meta+K"
        onClick={() => {
          setOpen(true);
        }}
      >
        <Search size={16} strokeWidth={1.5} aria-hidden="true" />
        <span className={styles.text}>Search</span>
        <span className={styles.hint} aria-hidden="true">
          <Kbd>{isApplePlatform() ? "⌘ K" : "Ctrl K"}</Kbd>
        </span>
      </button>
      {open &&
        createPortal(
          <CommandPalette
            onClose={() => {
              setOpen(false);
            }}
            onRun={run}
          />,
          document.body,
        )}
    </>
  );
}
