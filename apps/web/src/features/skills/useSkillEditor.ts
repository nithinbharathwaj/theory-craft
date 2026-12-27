import { useRef } from "react";

import { EngineError } from "../../engine/EngineError.ts";
import { BuildXmlError, type SkillEdit, applySkillEdit } from "../../lib/build/skills.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { toast } from "../../ui/toast/toastStore.ts";

const EDIT_FAILED = "That change couldn't be calculated.";
const EDIT_FAILED_BODY = "The build is unchanged.";

export type EditSkills = (edit: SkillEdit, undoTitle?: string) => void;

export function useSkillEditor(buildId: string, xml: string): EditSkills {
  const editBuild = useBuildStore((s) => s.editBuild);
  const pending = useRef<{ readonly base: string; readonly next: string } | undefined>(undefined);

  const fail = (err: unknown) => {
    pending.current = undefined;
    if (!(err instanceof EngineError) && !(err instanceof BuildXmlError)) {
      globalThis.reportError(err);
    }
    toast({ tone: "error", title: EDIT_FAILED, body: EDIT_FAILED_BODY });
  };

  const commit = (text: string): Promise<unknown> =>
    editBuild(buildId, { format: "xml", text }).catch(fail);

  return (edit, undoTitle) => {
    const base = pending.current?.base === xml ? pending.current.next : xml;
    let next: string;
    try {
      next = applySkillEdit(base, edit);
    } catch (err: unknown) {
      fail(err);
      return;
    }
    pending.current = { base: xml, next };
    void editBuild(buildId, { format: "xml", text: next }).then(() => {
      if (undoTitle === undefined) return;
      toast({
        tone: "info",
        title: undoTitle,
        action: { label: "Undo", onAction: () => void commit(base) },
      });
    }, fail);
  };
}
