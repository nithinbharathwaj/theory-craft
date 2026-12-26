import { useEffect, useRef, useState } from "react";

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

interface RecentBuildsProps {
  readonly classes: readonly ClassInfo[];
  readonly onEmptied: () => void;
}

export function RecentBuilds({ classes, onEmptied }: RecentBuildsProps) {
  const navigate = useTransitionNavigate();
  const builds = useLibraryStore((s) => s.builds);
  const duplicate = useLibraryStore((s) => s.duplicate);
  const remove = useLibraryStore((s) => s.remove);
  const [deleting, setDeleting] = useState<SavedBuild | undefined>(undefined);
  const [now] = useState(Date.now);
  const links = useRef(new Map<string, HTMLAnchorElement>());
  const heading = useRef<HTMLHeadingElement>(null);
  const focusAt = useRef<number | undefined>(undefined);

  useEffect(() => {
    const index = focusAt.current;
    if (index === undefined || builds === undefined) return;
    focusAt.current = undefined;
    if (builds.length === 0) {
      onEmptied();
      return;
    }
    const shown = builds.slice(0, RECENT);
    const target = shown[index] ?? shown[index - 1];
    const link = target === undefined ? undefined : links.current.get(target.id);
    (link ?? heading.current)?.focus();
  }, [builds, onEmptied]);

  const confirmDelete = (build: SavedBuild) => {
    focusAt.current = builds?.findIndex((saved) => saved.id === build.id);
    remove(build.id).catch(() => {
      focusAt.current = undefined;
      failed("Couldn't delete the build")();
    });
  };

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
      <h2 id="recent-label" ref={heading} tabIndex={-1} className={styles.label}>
        Recent builds
      </h2>
      <ul className={styles.grid}>
        {builds === undefined
          ? SKELETONS.map((key) => (
              <li key={key}>
                <Skeleton shape="block" width="100%" height="72px" />
              </li>
            ))
          : builds.slice(0, RECENT).map((build) => (
              <BuildCard
                key={build.id}
                build={build}
                classes={classes}
                now={now}
                onAction={act}
                linkRef={(link) => {
                  if (link === null) links.current.delete(build.id);
                  else links.current.set(build.id, link);
                }}
              />
            ))}
      </ul>
      <ConfirmDialog
        open={deleting !== undefined}
        title={`Delete ${deleting === undefined ? "this build" : savedBuildName(deleting)}?`}
        body="This can't be undone."
        confirmLabel="Delete"
        onConfirm={() => {
          if (deleting !== undefined) confirmDelete(deleting);
          setDeleting(undefined);
        }}
        onClose={() => {
          setDeleting(undefined);
        }}
      />
    </section>
  );
}
