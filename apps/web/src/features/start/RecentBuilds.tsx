import { useState } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import type { SavedBuild } from "../../lib/library/savedBuild.ts";
import { useLibraryStore } from "../../stores/library.tsx";
import { ConfirmDialog } from "../../ui/ConfirmDialog.tsx";
import { useTransitionNavigate } from "../../ui/fx/navigate.ts";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
import { copyBuildCode } from "../library/copyBuildCode.ts";
import { BuildCard, type CardAction, savedBuildName } from "./BuildCard.tsx";
import styles from "./RecentBuilds.module.css";

const RECENT = 6;
const SKELETONS = ["a", "b", "c"] as const;

function failed(title: string) {
  return () => {
    toast({ tone: "error", title, body: "This browser couldn't update its saved builds." });
  };
}

export function RecentBuilds({ classes }: { readonly classes: readonly ClassInfo[] }) {
  const navigate = useTransitionNavigate();
  const builds = useLibraryStore((s) => s.builds);
  const duplicate = useLibraryStore((s) => s.duplicate);
  const remove = useLibraryStore((s) => s.remove);
  const [deleting, setDeleting] = useState<SavedBuild | undefined>(undefined);
  const [now] = useState(Date.now);

  const act = (action: CardAction, build: SavedBuild) => {
    switch (action) {
      case "open":
        navigate(`/b/${build.id}`);
        return;
      case "duplicate":
        duplicate(build).catch(failed("Couldn't duplicate the build"));
        return;
      case "export":
        void copyBuildCode(build.input);
        return;
      case "delete":
        setDeleting(build);
        return;
      default: {
        const unreachable: never = action;
        throw new Error(`unknown card action ${String(unreachable)}`);
      }
    }
  };

  if (builds?.length === 0) return null;
  return (
    <section
      className={styles.recent}
      aria-labelledby="recent-label"
      aria-busy={builds === undefined}
    >
      <h2 id="recent-label" className={styles.label}>
        Recent builds
      </h2>
      <ul className={styles.grid}>
        {builds === undefined
          ? SKELETONS.map((key) => (
              <li key={key}>
                <Skeleton shape="block" width="100%" height="72px" />
              </li>
            ))
          : builds
              .slice(0, RECENT)
              .map((build) => (
                <BuildCard
                  key={build.id}
                  build={build}
                  classes={classes}
                  now={now}
                  onAction={act}
                />
              ))}
      </ul>
      <ConfirmDialog
        open={deleting !== undefined}
        title={`Delete ${deleting === undefined ? "this build" : savedBuildName(deleting)}?`}
        body="This can't be undone."
        confirmLabel="Delete"
        onConfirm={() => {
          if (deleting !== undefined)
            remove(deleting.id).catch(failed("Couldn't delete the build"));
          setDeleting(undefined);
        }}
        onClose={() => {
          setDeleting(undefined);
        }}
      />
    </section>
  );
}
