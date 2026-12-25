import { ClipboardPaste } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { EngineError } from "../../engine/EngineError.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { useLibraryStore } from "../../stores/library.tsx";
import { ArtCredit } from "../../ui/art/ArtCredit.tsx";
import { useArtStore, useClassArt } from "../../ui/art/artStore.tsx";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import { prefetchCards } from "../../ui/art/prefetch.ts";
import { Banner } from "../../ui/Banner.tsx";
import { cx } from "../../ui/cx.ts";
import { ChoiceCard } from "../../ui/flow/ChoiceCard.tsx";
import fx from "../../ui/fx/fx.module.css";
import { useTransitionNavigate } from "../../ui/fx/navigate.ts";
import glass from "../../ui/glass.module.css";
import { toast } from "../../ui/toast/toastStore.ts";
import { describeImportFailure } from "../import/importErrors.ts";
import { type Sample, fetchSamples } from "../import/samples.ts";
import { SessionOnlyBanner } from "../library/SessionOnlyBanner.tsx";
import { useClasses } from "../new-build/useClasses.ts";
import { MedallionStack } from "./MedallionStack.tsx";
import { RecentBuilds } from "./RecentBuilds.tsx";
import { isTextField, pastedBuildFormat } from "./pastedBuild.ts";
import styles from "./StartPage.module.css";

const NOTICE =
  "theory-craft calculates attributes, life, mana, spirit, energy shield, armour, evasion and resistances so far. Anything it can't read is listed under Diagnostics.";

const isMac = () => /Mac|iPhone|iPad/.test(navigator.platform);

export type LoadSamples = () => Promise<readonly Sample[]>;

interface ExamplesProps {
  readonly loadSamples: LoadSamples;
  readonly compact: boolean;
}

function Examples({ loadSamples, compact }: ExamplesProps) {
  const navigate = useTransitionNavigate();
  const importBuild = useBuildStore((s) => s.importBuild);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion);
  const [samples, setSamples] = useState<readonly Sample[] | "failed" | undefined>(undefined);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    loadSamples().then(
      (loaded) => {
        if (current) setSamples(loaded);
      },
      () => {
        if (current) setSamples("failed");
      },
    );
    return () => {
      current = false;
    };
  }, [loadSamples]);

  const open = async (sample: Sample) => {
    setBusy(true);
    try {
      const loaded = await importBuild({ format: "code", text: sample.code });
      if (loaded !== undefined) navigate(`/b/${loaded.id}`);
    } catch (err: unknown) {
      if (!(err instanceof EngineError)) throw err;
      const body = describeImportFailure(err.failure, "code", treeVersion);
      toast({ tone: "error", title: "The example couldn't be opened.", body });
    } finally {
      setBusy(false);
    }
  };

  const select = (sample: Sample) => {
    if (!busy) open(sample).catch(reportError);
  };

  if (samples === undefined) return null;
  if (compact && samples !== "failed") {
    return (
      <section className={styles.examplesLine} aria-labelledby="examples-label">
        <h2 id="examples-label" className={styles.examplesLabel}>
          Or open an example
        </h2>
        <ul className={styles.exampleInline}>
          {samples.map((sample) => (
            <li key={sample.id}>
              <button
                type="button"
                className={styles.inlineExample}
                aria-disabled={busy || undefined}
                onClick={() => {
                  select(sample);
                }}
              >
                {sample.className}
              </button>
            </li>
          ))}
        </ul>
      </section>
    );
  }
  return (
    <section className={styles.examples} aria-labelledby="examples-label">
      <h2 id="examples-label" className={styles.examplesLabel}>
        Or open an example
      </h2>
      {samples === "failed" ? (
        <p className="caption">Examples couldn&apos;t be loaded.</p>
      ) : (
        <ul className={styles.exampleList}>
          {samples.map((sample) => (
            <li key={sample.id}>
              <button
                type="button"
                className={cx(styles.example, glass.glass, glass.ring, fx.spot)}
                data-fx="spot"
                aria-disabled={busy || undefined}
                onClick={() => {
                  select(sample);
                }}
              >
                <ClassMedallion subject={{ kind: "class", name: sample.className }} size="xs" />
                <span className={styles.exampleText}>
                  <span className={styles.exampleName}>{sample.className}</span>{" "}
                  <span className={styles.exampleMeta}>Level {sample.level} · example</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

interface StartPageProps {
  readonly loadSamples?: LoadSamples;
}

export function StartPage({ loadSamples = fetchSamples }: StartPageProps) {
  const navigate = useTransitionNavigate();
  const { list } = useClasses();
  const art = useClassArt();
  const saveData = useArtStore((s) => s.saveData);
  const classes = list.status === "ready" ? list.classes : undefined;
  const refreshLibrary = useLibraryStore((s) => s.refresh);
  const choices = useRef<HTMLDivElement>(null);
  const returning = useLibraryStore((s) => (s.builds?.length ?? 0) > 0);

  useEffect(() => {
    document.title = "theory-craft · build planner for Path of Exile 2";
  }, []);

  useEffect(() => {
    void refreshLibrary();
  }, [refreshLibrary]);

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      if (isTextField(event.target)) return;
      const text = event.clipboardData?.getData("text") ?? "";
      if (pastedBuildFormat(text) === undefined) return;
      event.preventDefault();
      navigate("/import", { state: { text } });
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey || isTextField(event.target)) return;
      if (event.key === "n") navigate("/new/class");
      if (event.key === "i") navigate("/import");
    };
    document.addEventListener("paste", onPaste);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("paste", onPaste);
      document.removeEventListener("keydown", onKey);
    };
  }, [navigate]);

  const prefetch = () => {
    if (art === undefined || classes === undefined || saveData) return;
    prefetchCards(
      art,
      classes.map((c) => ({ kind: "class", name: c.name })),
    );
  };

  return (
    <div className={styles.page}>
      <div className={styles.hero}>
        <p className={cx(styles.eyebrow, glass.glass, glass.ring)}>
          <span className={styles.badge}>Free</span>
          Source-available build planner for Path of Exile 2
        </p>
        <h1 className={styles.title}>
          Plan <span className={styles.gradient}>your build</span>
        </h1>
        <p className={styles.lead}>
          Start a new character from a class, or bring in a build from Path of Building.
        </p>
      </div>
      <div ref={choices} className={styles.choices}>
        <ChoiceCard
          to="/new/class"
          primary
          title="New build"
          body="Choose a class and an ascendancy, then set a level. Three short steps, and you can change any of it later."
          top={<MedallionStack classes={classes} />}
          meta="Class · Ascendancy · Details"
          action="Start a new build"
          onIntent={prefetch}
        />
        <ChoiceCard
          to="/import"
          title="Import a build"
          body="Paste a Path of Building code or XML, or open a saved file. Builds stay in this browser."
          top={
            <span className={styles.tile}>
              <ClipboardPaste size={24} strokeWidth={1.75} aria-hidden="true" />
            </span>
          }
          meta={
            <span className={styles.tip}>
              Or press <kbd>{isMac() ? "⌘ V" : "Ctrl V"}</kbd> on this page
            </span>
          }
          action="Import a build"
        />
      </div>
      <SessionOnlyBanner />
      <RecentBuilds
        classes={classes ?? []}
        onEmptied={() => {
          choices.current?.querySelector("a")?.focus();
        }}
      />
      <Examples loadSamples={loadSamples} compact={returning} />
      <div className={styles.notice}>
        <Banner tone="info" title="Early version">
          {NOTICE}
        </Banner>
        <ArtCredit where="start" />
      </div>
    </div>
  );
}
