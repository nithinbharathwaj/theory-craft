import { useRef } from "react";

import { EngineError } from "../../engine/EngineError.ts";
import { type ItemEdit, applyItemEdit } from "../../lib/build/items.ts";
import { BuildXmlError } from "../../lib/library/characterXml.ts";
import { BuildCodeError } from "../../lib/library/exportCode.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { type ToastAction, toast } from "../../ui/toast/toastStore.ts";

export interface Undo {
  readonly title: string;
  readonly edit: ItemEdit;
}

export interface ItemEditor {
  readonly edit: (edit: ItemEdit, undo?: Undo) => Promise<boolean>;
}

function fail(err: unknown): false {
  const expected =
    err instanceof EngineError || err instanceof BuildXmlError || err instanceof BuildCodeError;
  if (!expected) globalThis.reportError(err);
  toast({
    tone: "error",
    title: "That change couldn't be calculated.",
    body: "The build is unchanged.",
  });
  return false;
}

export function useItemEditor(buildId: string): ItemEditor {
  const editBuild = useBuildStore((s) => s.editBuild);
  const busy = useRef(false);

  const run = async (edit: ItemEdit, undo?: Undo): Promise<boolean> => {
    if (busy.current) return false;
    busy.current = true;
    try {
      const build = await editBuild(buildId, (xml) => applyItemEdit(xml, edit));
      if (build !== undefined && undo !== undefined) {
        const action: ToastAction = {
          label: "Undo",
          onAction: () => {
            void run(undo.edit);
          },
        };
        toast({ tone: "info", title: undo.title, action });
      }
      return build !== undefined;
    } catch (err: unknown) {
      return fail(err);
    } finally {
      busy.current = false;
    }
  };

  return { edit: run };
}
