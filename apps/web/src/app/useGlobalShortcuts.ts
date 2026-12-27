import { useEffect, useEffectEvent } from "react";

import { isTextField } from "../features/start/pastedBuild.ts";
import { useSingleKeyShortcuts } from "../stores/preferencesContext.tsx";
import { useTransitionNavigate } from "../ui/fx/navigate.ts";
import { type ShortcutAction, type ShortcutContext, resolveShortcut } from "./shortcuts.ts";

export function useGlobalShortcuts(context: ShortcutContext, openShortcuts: () => void): void {
  const enabled = useSingleKeyShortcuts();
  const navigate = useTransitionNavigate();

  const resolve = useEffectEvent((event: KeyboardEvent, pendingSince: number | undefined) =>
    resolveShortcut(event, pendingSince, context),
  );
  const run = useEffectEvent((action: ShortcutAction) => {
    if (action.kind === "navigate") navigate(action.to);
    else openShortcuts();
  });

  useEffect(() => {
    if (!enabled) return undefined;
    let pendingSince: number | undefined;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat || isTextField(event.target)) return;
      if (document.querySelector("dialog[open]") !== null) return;
      const result = resolve(event, pendingSince);
      pendingSince = result.pendingSince;
      if (result.action === undefined) return;
      event.preventDefault();
      run(result.action);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [enabled]);
}
