import { ArrowLeft, Check, CircleAlert, TriangleAlert } from "lucide-react";
import { useEffect, useEffectEvent, useId, useLayoutEffect, useRef, useState } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import { z } from "zod";

import { EngineError, type EngineFailure } from "../../engine/EngineError.ts";
import { type ClassInfo, type PlannerImport, PlannerImportSchema } from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import type { ArtSubject } from "../../ui/art/manifest.ts";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import buttonStyles from "../../ui/Button.module.css";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { shortcutBlocked } from "../../ui/shortcutGuard.ts";
import { toast } from "../../ui/toast/toastStore.ts";
import { SessionOnlyBanner } from "../library/SessionOnlyBanner.tsx";
import { type DetailsErrors, DetailsFields } from "../new-build/DetailsStep.tsx";
import { NewCharacterError } from "../new-build/buildXml.ts";
import { MAX_NAME, cleanName, parseLevel } from "../new-build/flowState.ts";
import { useClasses } from "../new-build/useClasses.ts";
import { CALCULATION_FAILED, ENGINE_DATA_FAILED, describeImportFailure } from "./importErrors.ts";
import frame from "./ImportPage.module.css";
import { ImportSteps, OPEN_PLANNER_STEPS } from "./ImportSteps.tsx";
import { PlannerRows } from "./PlannerRows.tsx";
import { type Review, defaultBuildName, reviewPlanner, shortFileName } from "./plannerReview.ts";
import styles from "./PlannerReviewPage.module.css";

/** Router history state for `/import/planner`; `fileName` is `null` for pasted text. */
export const PlannerReviewStateSchema = z.object({
  fileName: z.string().nullable(),
  result: PlannerImportSchema,
});

export type PlannerReviewState = z.infer<typeof PlannerReviewStateSchema>;

export const NOT_IN_PLANNER_FILES =
  "Items, gem levels and quality, levelling stages, and the author and description aren't imported. Gems are set to their highest natural level with 0% quality, and only the final levelling stage is kept. Attribute passives use Strength unless a note's colour picks another attribute, as in Path of Building.";

const VERDICT_ICONS = {
  clean: { Icon: Check, tone: styles.done },
  partial: { Icon: TriangleAlert, tone: styles.warning },
  nothing: { Icon: CircleAlert, tone: styles.negative },
} as const satisfies Record<Review["verdict"], unknown>;

type OpenFailure =
  | { readonly kind: "engine"; readonly failure: EngineFailure }
  | { readonly kind: "character"; readonly message: string };

function identity(planner: PlannerImport, classes: readonly ClassInfo[]) {
  const cls = classes.find((c) => c.id === planner.class);
  const ascendancy = cls?.ascendancies.find((a) => a.internalId === planner.ascendancy);
  const className = cls?.name ?? "Unknown class";
  const subject: ArtSubject =
    ascendancy === undefined
      ? { kind: "class", name: className }
      : { kind: "ascendancy", internalId: ascendancy.internalId, name: ascendancy.name };
  return { subject, line: `${className} · ${ascendancy?.name ?? "No ascendancy"}` };
}

function Lead({ fileName }: { readonly fileName: string | null }) {
  if (fileName === null) return <p className={frame.subtitle}>From pasted text</p>;
  const short = shortFileName(fileName);
  if (short === fileName) return <p className={frame.subtitle}>From “{fileName}”</p>;
  return (
    <p className={frame.subtitle} title={fileName}>
      From “<span aria-hidden="true">{short}</span>
      <span className="visually-hidden">{fileName}</span>”
    </p>
  );
}

function ReviewForm({
  state,
  classes,
}: {
  readonly state: PlannerReviewState;
  readonly classes: readonly ClassInfo[];
}) {
  const { fileName, result } = state;
  const navigate = useNavigate();
  const createPlannerBuild = useBuildStore((s) => s.createPlannerBuild);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion);
  const fallbackName = defaultBuildName(result.name, fileName);
  const [name, setName] = useState(fallbackName);
  const [levelText, setLevelText] = useState("1");
  const [errors, setErrors] = useState<DetailsErrors>({});
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<OpenFailure | undefined>(undefined);
  const nameRef = useRef<HTMLInputElement>(null);
  const levelRef = useRef<HTMLInputElement>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  const nameId = useId();
  const detailsId = useId();
  const review = reviewPlanner(result, classes);
  const { subject, line } = identity(result, classes);
  const nothing = review.verdict === "nothing";
  const { Icon, tone } = VERDICT_ICONS[review.verdict];

  useLayoutEffect(() => {
    if (failure !== undefined) failureRef.current?.focus();
  }, [failure]);

  const open = async () => {
    const level = parseLevel(levelText);
    const chosen = cleanName(name, fallbackName);
    const found: DetailsErrors = {
      ...(chosen.length > MAX_NAME ? { name: `Use ${String(MAX_NAME)} characters or fewer.` } : {}),
      ...(level === undefined ? { level: "Enter a whole number from 1 to 100." } : {}),
    };
    setErrors(found);
    if (found.name !== undefined) nameRef.current?.focus();
    else if (found.level !== undefined) levelRef.current?.focus();
    if (level === undefined || found.name !== undefined || busy) return;
    setBusy(true);
    setFailure(undefined);
    try {
      const build = await createPlannerBuild(result, { name: chosen, level });
      if (build === undefined) return;
      toast({ tone: "success", title: `Imported ${chosen}` });
      await navigate(`/b/${build.id}`);
    } catch (err: unknown) {
      if (err instanceof EngineError) setFailure({ kind: "engine", failure: err.failure });
      else if (err instanceof NewCharacterError) {
        setFailure({ kind: "character", message: err.message });
      } else throw err;
    } finally {
      setBusy(false);
    }
  };
  const runOpen = () => {
    open().catch(reportError);
  };
  const onShortcut = useEffectEvent((event: KeyboardEvent) => {
    if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || shortcutBlocked(event)) {
      return;
    }
    event.preventDefault();
    runOpen();
  });
  useEffect(() => {
    window.addEventListener("keydown", onShortcut);
    return () => {
      window.removeEventListener("keydown", onShortcut);
    };
  }, []);

  const another = (variant: "primary" | "ghost") => (
    <Link to="/import" className={cx(buttonStyles.button, buttonStyles[variant], buttonStyles.lg)}>
      Choose another file
    </Link>
  );

  return (
    <div className={cx(frame.panel, glass.glass, glass.ring)}>
      {failure !== undefined && (
        <div ref={failureRef} tabIndex={-1} className={frame.error}>
          <Banner
            tone="error"
            title={
              failure.kind === "engine"
                ? describeImportFailure(failure.failure, "xml", treeVersion)
                : CALCULATION_FAILED
            }
            alert
            actions={
              <>
                <Button onClick={runOpen}>Try again</Button>
                <Button
                  variant="ghost"
                  onClick={() => {
                    const details =
                      failure.kind === "engine" ? JSON.stringify(failure.failure) : failure.message;
                    navigator.clipboard.writeText(details).catch(() => undefined);
                  }}
                >
                  Copy error details
                </Button>
              </>
            }
          />
        </div>
      )}
      <section className={styles.identity} aria-labelledby={nameId}>
        <ClassMedallion subject={subject} size="md" className={cx(styles.medallion)} />
        <div>
          <p id={nameId} className={styles.name}>
            {cleanName(name, fallbackName)}
          </p>
          <p className={frame.subtitle}>{line}</p>
        </div>
        <div className={styles.verdict}>
          <p>
            <Icon className={tone} size={16} strokeWidth={1.5} aria-hidden="true" />
            {review.verdictText}
          </p>
          {review.verdictCaption !== undefined && (
            <p className="caption">{review.verdictCaption}</p>
          )}
          {nothing && another("primary")}
        </div>
      </section>
      <PlannerRows label="Needs a look" rows={review.needsLook} />
      <PlannerRows label="What came in" rows={review.cameIn} />
      <form
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          runOpen();
        }}
      >
        <section aria-labelledby={detailsId} className={styles.fields}>
          <h2 id={detailsId} className={styles.section}>
            Details
          </h2>
          <DetailsFields
            name={name}
            levelText={levelText}
            errors={errors}
            busy={busy}
            levelHint="Planner files don't include a level. Path of Building uses 1."
            nameRef={nameRef}
            levelRef={levelRef}
            onName={setName}
            onLevel={(text) => {
              setLevelText(text);
              if (errors.level !== undefined && parseLevel(text) !== undefined) {
                setErrors({ ...errors, level: undefined });
              }
            }}
          />
        </section>
        <div className={cx(frame.actions, styles.actions)}>
          <Button type="submit" variant={nothing ? "secondary" : "primary"} size="lg" busy={busy}>
            Open build
          </Button>
          {!nothing && another("ghost")}
        </div>
      </form>
      {busy && <ImportSteps progress="working" steps={OPEN_PLANNER_STEPS} />}
    </div>
  );
}

export function PlannerReviewPage() {
  const parsed = PlannerReviewStateSchema.safeParse(useLocation().state);
  const { list } = useClasses();
  if (!parsed.success) return <Navigate to="/import" replace />;
  return (
    <div className={frame.page}>
      <Link to="/import" className={frame.start}>
        <ArrowLeft size={16} strokeWidth={1.5} aria-hidden="true" />
        Choose another file
      </Link>
      <PageTitle
        documentTitle="Check the import · theory-craft"
        className={cx(frame.title, styles.title)}
      >
        Check the import
      </PageTitle>
      <Lead fileName={parsed.data.fileName} />
      <SessionOnlyBanner />
      {list.status === "ready" && <ReviewForm state={parsed.data} classes={list.classes} />}
      {list.status === "failed" && <Banner tone="error" title={ENGINE_DATA_FAILED} alert />}
      <Banner tone="info" title="Not in planner files">
        {NOT_IN_PLANNER_FILES}
      </Banner>
    </div>
  );
}
