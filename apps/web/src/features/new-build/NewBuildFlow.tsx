import { ArrowLeft } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Link, Navigate, useLocation, useParams, useSearchParams } from "react-router";
import { z } from "zod";

import { EngineError, type EngineFailure } from "../../engine/EngineError.ts";
import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";
import { type NewBuild, useBuildStore } from "../../stores/build.tsx";
import { useArtStore, useClassArt } from "../../ui/art/artStore.tsx";
import type { ArtSubject } from "../../ui/art/manifest.ts";
import { prefetchCards } from "../../ui/art/prefetch.ts";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import { FlowFooter, type FlowSummary } from "../../ui/flow/FlowFooter.tsx";
import { Stepper } from "../../ui/flow/Stepper.tsx";
import { useTransitionNavigate } from "../../ui/fx/navigate.ts";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
import { describeImportFailure } from "../import/importErrors.ts";
import { ChoiceStep, ascendancyOptions, classOptions } from "./ChoiceStep.tsx";
import { type DetailsErrors, DetailsStep } from "./DetailsStep.tsx";
import {
  type AscendancyChoice,
  MAX_NAME,
  cleanName,
  defaultName,
  findAscendancy,
  findClass,
  parseLevel,
  slug,
} from "./flowState.ts";
import styles from "./NewBuildFlow.module.css";
import { type ClassList, useClasses } from "./useClasses.ts";

const STEPS = ["class", "ascendancy", "details"] as const;
type StepId = (typeof STEPS)[number];

const TITLES: Record<StepId, string> = {
  class: "Choose a class",
  ascendancy: "Choose an ascendancy",
  details: "Name and level",
};

const NOTICES = {
  class: "That class isn't in this version's game data. Choose a class to continue.",
  ascendancy:
    "That ascendancy isn't in this version's game data. Choose an ascendancy to continue.",
  edit: "That build isn't open in this browser, so this creates a new build.",
} as const;

const FlowStateSchema = z.object({
  from: z.enum(STEPS).optional(),
  notice: z.enum(["class", "ascendancy", "edit"]).optional(),
});

const FORM_ID = "new-build-step";

function isStep(value: string | undefined): value is StepId {
  return STEPS.some((step) => step === value);
}

function subjectOf(cls: ClassInfo, ascendancy: AscendancyInfo | null): ArtSubject {
  return ascendancy === null
    ? { kind: "class", name: cls.name }
    : { kind: "ascendancy", internalId: ascendancy.internalId, name: ascendancy.name };
}

function urlFor(
  step: StepId,
  cls?: string,
  ascendancy?: string,
  level?: number,
  edit?: string,
): string {
  const query = new URLSearchParams();
  if (cls !== undefined) query.set("class", cls);
  if (ascendancy !== undefined) query.set("ascendancy", ascendancy);
  if (level !== undefined) query.set("level", String(level));
  if (edit !== undefined) query.set("edit", edit);
  const search = query.toString();
  return `/new/${step}${search === "" ? "" : `?${search}`}`;
}

interface InvalidChoice {
  readonly to: string;
  readonly notice: keyof typeof NOTICES;
}

function invalidChoice(
  step: StepId,
  classes: readonly ClassInfo[],
  params: URLSearchParams,
): InvalidChoice | undefined {
  const classSlug = params.get("class");
  const edit = params.get("edit") ?? undefined;
  const cls = findClass(classes, classSlug);
  if (cls === undefined) {
    return step === "class" && classSlug === null
      ? undefined
      : { to: urlFor("class", undefined, undefined, undefined, edit), notice: "class" };
  }
  const ascendancySlug = params.get("ascendancy");
  if (step === "class" || (step === "ascendancy" && ascendancySlug === null)) return undefined;
  return findAscendancy(cls, ascendancySlug) === undefined
    ? { to: urlFor("ascendancy", slug(cls.name), undefined, undefined, edit), notice: "ascendancy" }
    : undefined;
}

function withoutEdit(params: URLSearchParams): string {
  const rest = new URLSearchParams(params);
  rest.delete("edit");
  const search = rest.toString();
  return search === "" ? "" : `?${search}`;
}

export function NewBuildFlow() {
  const { step } = useParams();
  const [params] = useSearchParams();
  const { list, retry } = useClasses();
  const build = useBuildStore((s) => s.build);
  if (!isStep(step)) return <Navigate to="/new/class" replace />;
  const editId = params.get("edit");
  const editing = build?.origin === "new" && build.id === editId ? build : undefined;
  if (editId !== null && editing === undefined) {
    return (
      <Navigate to={`/new/${step}${withoutEdit(params)}`} replace state={{ notice: "edit" }} />
    );
  }
  const invalid = list.status === "ready" ? invalidChoice(step, list.classes, params) : undefined;
  if (invalid !== undefined) {
    return <Navigate to={invalid.to} replace state={{ notice: invalid.notice }} />;
  }
  return <Flow step={step} list={list} retry={retry} editing={editing} />;
}

interface Selection {
  readonly key: string;
  readonly value: string | undefined;
}

interface FlowErrors extends DetailsErrors {
  readonly choice?: string | undefined;
}

interface FlowProps {
  readonly step: StepId;
  readonly list: ClassList;
  readonly retry: () => void;
  readonly editing: NewBuild | undefined;
}

function Flow({ step, list, retry, editing }: FlowProps) {
  const location = useLocation();
  const [params, setParams] = useSearchParams();
  const navigate = useTransitionNavigate();
  const createBuild = useBuildStore((s) => s.createBuild);
  const updateBuild = useBuildStore((s) => s.updateBuild);
  const editId = editing?.id;
  const engineStatus = useBuildStore((s) => s.engineStatus);
  const engineInfo = useBuildStore((s) => s.engineInfo);
  const art = useClassArt();
  const saveData = useArtStore((s) => s.saveData);
  const state = FlowStateSchema.safeParse(location.state);
  const came = state.success ? state.data : {};

  const classes = list.status === "ready" ? list.classes : [];
  const cls = findClass(classes, params.get("class"));
  const urlAscendancy =
    cls === undefined ? undefined : findAscendancy(cls, params.get("ascendancy"));
  const ascendancy: AscendancyInfo | null =
    urlAscendancy === undefined || urlAscendancy === "later" ? null : urlAscendancy;

  const [typedName, setTypedName] = useState<string | undefined>(editing?.name);
  const [levelText, setLevelText] = useState(String(parseLevel(params.get("level") ?? "") ?? 1));
  const [selection, setSelection] = useState<Selection>({ key: "", value: undefined });
  const [errors, setErrors] = useState<FlowErrors>({});
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<EngineFailure | undefined>(undefined);
  const groupRef = useRef<HTMLFieldSetElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const levelRef = useRef<HTMLInputElement>(null);
  const failureRef = useRef<HTMLDivElement>(null);

  const initial =
    step === "class"
      ? (params.get("class") ?? undefined)
      : step === "ascendancy" && cls !== undefined
        ? cls.ascendancies.length === 0
          ? "later"
          : (params.get("ascendancy") ?? undefined)
        : undefined;
  useEffect(() => {
    if (failure !== undefined) failureRef.current?.focus();
  }, [failure]);

  const selectionKey = [step, params.get("class"), params.get("ascendancy"), list.status].join("|");
  if (selection.key !== selectionKey) {
    setSelection({ key: selectionKey, value: initial });
    setErrors({});
    setFailure(undefined);
  }
  const selected = selection.key === selectionKey ? selection.value : initial;

  const fallbackName = cls === undefined ? "" : defaultName(cls, ascendancy);
  const shownName = typedName ?? fallbackName;
  const level = parseLevel(levelText);

  const select = (value: string) => {
    setSelection({ key: selectionKey, value });
    const next = new URLSearchParams(params);
    next.set(step === "class" ? "class" : "ascendancy", value);
    setParams(next, { replace: true, state: came });
    if (errors.choice !== undefined) setErrors({});
    if (step === "class" && art !== undefined && !saveData) {
      const chosen = findClass(classes, value);
      if (chosen !== undefined) {
        prefetchCards(
          art,
          chosen.ascendancies.map((a) => subjectOf(chosen, a)),
        );
      }
    }
  };

  const advance = (value: string | undefined) => {
    if (list.status !== "ready") return;
    const resolved =
      value === undefined
        ? undefined
        : step === "class"
          ? findClass(classes, value)
          : cls === undefined
            ? undefined
            : findAscendancy(cls, value);
    if (value === undefined || resolved === undefined) {
      setErrors({
        choice:
          step === "class"
            ? "Choose a class to continue."
            : "Choose an ascendancy, or Decide later.",
      });
      groupRef.current?.querySelector("input")?.focus();
      return;
    }
    setSelection({ key: selectionKey, value });
    if (step === "class") {
      navigate(urlFor("ascendancy", value, undefined, undefined, editId), {
        state: { from: "class" },
      });
    } else if (cls !== undefined) {
      navigate(urlFor("details", slug(cls.name), value, level ?? 1, editId), {
        state: { from: "ascendancy" },
      });
    }
  };

  const validate = (): DetailsErrors => ({
    ...(cleanName(shownName, fallbackName).length > MAX_NAME
      ? { name: `Use ${String(MAX_NAME)} characters or fewer.` }
      : {}),
    ...(level === undefined ? { level: "Enter a whole number from 1 to 100." } : {}),
  });

  const create = async () => {
    const found = validate();
    setErrors(found);
    if (found.name !== undefined) nameRef.current?.focus();
    else if (found.level !== undefined) levelRef.current?.focus();
    if (cls === undefined || level === undefined || found.name !== undefined || busy) return;
    const name = cleanName(shownName, fallbackName);
    setBusy(true);
    setFailure(undefined);
    try {
      const request = { classId: cls.id, ascendancy: ascendancy?.internalId ?? null, level, name };
      const build =
        editing === undefined ? await createBuild(request) : await updateBuild(editing.id, request);
      if (build !== undefined) {
        toast({
          tone: "success",
          title: `${editing === undefined ? "Created" : "Updated"} ${name}`,
        });
        navigate(`/b/${build.id}`);
      }
    } catch (err: unknown) {
      if (!(err instanceof EngineError)) throw err;
      setFailure(err.failure);
    } finally {
      setBusy(false);
    }
  };

  const runCreate = () => {
    create().catch(reportError);
  };

  const setLevel = (text: string) => {
    setLevelText(text);
    const parsed = parseLevel(text);
    if (parsed === undefined) return;
    if (errors.level !== undefined) setErrors({ ...errors, level: undefined });
    const next = new URLSearchParams(params);
    next.set("level", String(parsed));
    setParams(next, { replace: true, state: came });
  };

  const back = () => {
    const previous = step === "details" ? "ascendancy" : "class";
    if (came.from === previous) {
      navigate(-1);
      return;
    }
    navigate(
      previous === "class"
        ? urlFor("class", params.get("class") ?? undefined, undefined, undefined, editId)
        : urlFor(
            "ascendancy",
            params.get("class") ?? undefined,
            params.get("ascendancy") ?? undefined,
            undefined,
            editId,
          ),
    );
  };

  const index = STEPS.indexOf(step);
  const classSlug = params.get("class") ?? undefined;
  const ascSlug = params.get("ascendancy") ?? undefined;
  const label = [
    "New build",
    step === "class" ? undefined : cls?.name,
    step === "details" ? ascendancy?.name : undefined,
  ]
    .filter((part) => part !== undefined)
    .join(" · ");

  const summary = ((): FlowSummary => {
    if (step === "class") {
      const chosen = findClass(classes, selected ?? null);
      return chosen === undefined
        ? { caption: "Pick a class to continue" }
        : {
            subject: subjectOf(chosen, null),
            title: chosen.name,
            caption: "Next, pick an ascendancy or decide later",
          };
    }
    if (cls === undefined) return { caption: "" };
    const picked: AscendancyChoice | undefined =
      step === "ascendancy" ? findAscendancy(cls, selected ?? null) : (urlAscendancy ?? "later");
    const chosenAsc = picked === undefined || picked === "later" ? null : picked;
    return {
      subject: subjectOf(cls, chosenAsc),
      title: chosenAsc === null ? cls.name : `${cls.name} · ${chosenAsc.name}`,
      caption:
        step === "ascendancy"
          ? "Next, name your build and set a level"
          : `Level ${levelText} · Ready to ${editing === undefined ? "create" : "save"}`,
    };
  })();

  const banner =
    engineStatus === "unavailable" ? (
      <Banner
        tone="error"
        title="The calculation engine isn't running, so the build can't be created."
        alert
        actions={
          <Button
            onClick={() => {
              window.location.reload();
            }}
          >
            Reload
          </Button>
        }
      />
    ) : failure === undefined ? undefined : (
      <div ref={failureRef} tabIndex={-1} className={styles.failure}>
        <Banner
          tone="error"
          title="The build couldn't be calculated."
          alert
          actions={
            <>
              <Button onClick={runCreate}>Try again</Button>
              <Button
                variant="ghost"
                onClick={() => {
                  navigator.clipboard.writeText(JSON.stringify(failure)).catch(() => undefined);
                }}
              >
                Copy error details
              </Button>
            </>
          }
        >
          {engineInfo?.kind === "mock" &&
          failure.source === "build" &&
          failure.error.kind === "Unsupported"
            ? `The mock engine has no result for a level ${levelText} ${ascendancy?.name ?? cls?.name ?? ""} yet. Try level 1, 50 or 90 without an ascendancy, or level 1 with one.`
            : describeImportFailure(failure, "xml", engineInfo?.treeVersion ?? "0_5")}
        </Banner>
      </div>
    );

  const lead =
    step === "class"
      ? "Your class sets your starting attributes and where you begin on the passive tree."
      : step === "ascendancy"
        ? cls?.ascendancies.length === 0
          ? `The ${cls.name} has no ascendancies in this version.`
          : `An ascendancy adds its own small passive tree on top of the ${cls?.name ?? "class"}'s. You can pick one now or decide later.`
        : "Both are optional. You can change them later.";

  return (
    <div className={styles.flow}>
      <div className={styles.scroll}>
        <div className={styles.column}>
          <Link to="/" className={styles.start}>
            <ArrowLeft size={16} strokeWidth={1.5} aria-hidden="true" />
            Start
          </Link>
          <div className={styles.progress}>
            <span className={styles.context}>{label}</span>
            <Stepper
              current={index}
              steps={[
                { label: "Class", to: urlFor("class", classSlug, undefined, undefined, editId) },
                {
                  label: "Ascendancy",
                  to: urlFor("ascendancy", classSlug, ascSlug, undefined, editId),
                },
                {
                  label: "Details",
                  to: urlFor("details", classSlug, ascSlug, undefined, editId),
                  optional: true,
                },
              ]}
            />
          </div>
          {came.notice !== undefined && <Banner tone="info" title={NOTICES[came.notice]} />}
          <div className={styles.heading}>
            <PageTitle
              key={step}
              className={cx(styles.title)}
              documentTitle={`${TITLES[step]} · New build · theory-craft`}
            >
              {TITLES[step]}
            </PageTitle>
            <p className={styles.lead}>{lead}</p>
          </div>
          {step === "details" && cls !== undefined ? (
            <DetailsStep
              formId={FORM_ID}
              cls={cls}
              ascendancy={ascendancy}
              name={shownName}
              levelText={levelText}
              errors={errors}
              busy={busy}
              mock={engineInfo?.kind === "mock"}
              banner={banner}
              nameRef={nameRef}
              levelRef={levelRef}
              onName={(name) => {
                setTypedName(name);
                if (errors.name !== undefined && cleanName(name, fallbackName).length <= MAX_NAME) {
                  setErrors({ ...errors, name: undefined });
                }
              }}
              onLevel={setLevel}
              onSubmit={runCreate}
            />
          ) : (
            <ChoiceStep
              key={step}
              formId={FORM_ID}
              legend={TITLES[step]}
              error={errors.choice}
              list={list}
              options={
                step === "class"
                  ? classOptions(classes)
                  : cls === undefined
                    ? []
                    : ascendancyOptions(cls)
              }
              selected={selected}
              firstRadio={groupRef}
              onSelect={select}
              onSubmit={advance}
              onRetry={retry}
            />
          )}
        </div>
      </div>
      <FlowFooter
        formId={FORM_ID}
        primary={
          step === "class"
            ? "Next: Ascendancy"
            : step === "ascendancy"
              ? "Next: Details"
              : editing === undefined
                ? "Create build"
                : "Save changes"
        }
        summary={summary}
        busy={busy}
        {...(step === "class" ? {} : { onBack: back })}
      />
    </div>
  );
}
