import { useRef } from "react";

import { EngineError } from "../../engine/EngineError.ts";
import {
  BuildXmlError,
  type SkillEdit,
  type UndoableEdit,
  applySkillEdit,
  invertSkillEdit,
} from "../../lib/build/skills.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { toast } from "../../ui/toast/toastStore.ts";

const EDIT_FAILED = "That change couldn't be calculated.";
const EDIT_FAILED_BODY = "The build is unchanged.";

export interface SkillEditor {
  readonly edit: (edit: SkillEdit) => void;
  readonly undoable: (edit: UndoableEdit, title: string) => void;
}

function fail(err: unknown): void {
  if (!(err instanceof EngineError) && !(err instanceof BuildXmlError)) {
    globalThis.reportError(err);
  }
  toast({ tone: "error", title: EDIT_FAILED, body: EDIT_FAILED_BODY });
}

export function useSkillEditor(buildId: string): SkillEditor {
  const editBuild = useBuildStore((s) => s.editBuild);
  const busy = useRef(false);

  const run = (edit: SkillEdit, undo?: { readonly title: string; readonly of: UndoableEdit }) => {
    if (busy.current) return;
    busy.current = true;
    let inverse: SkillEdit | undefined;
    void editBuild(buildId, (xml) => {
      inverse = undo === undefined ? undefined : invertSkillEdit(xml, undo.of);
      return applySkillEdit(xml, edit);
    })
      .then((build) => {
        if (build === undefined || undo === undefined || inverse === undefined) return;
        const restore = inverse;
        toast({
          tone: "info",
          title: undo.title,
          action: {
            label: "Undo",
            onAction: () => {
              run(restore);
            },
          },
        });
      }, fail)
      .finally(() => {
        busy.current = false;
      });
  };

  return {
    edit: (edit) => {
      run(edit);
    },
    undoable: (edit, title) => {
      run(edit, { title, of: edit });
    },
  };
}
