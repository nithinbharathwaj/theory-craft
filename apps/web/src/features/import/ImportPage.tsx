import { ArrowLeft, Check } from "lucide-react";
import { useEffect, useEffectEvent, useId, useLayoutEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { z } from "zod";

import { EngineError, type EngineFailure } from "../../engine/EngineError.ts";
import {
  type BuildFormat,
  type BuildText,
  MAX_PLANNER_BYTES,
  MAX_XML_BYTES,
} from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { SessionOnlyBanner } from "../library/SessionOnlyBanner.tsx";
import styles from "./ImportPage.module.css";
import { IMPORT_STEPS, ImportSteps, PLANNER_STEPS } from "./ImportSteps.tsx";
import { LimitedSupportNotice } from "./LimitedSupportNotice.tsx";
import { OpenFileButton } from "./OpenFileButton.tsx";
import { SampleList } from "./SampleList.tsx";
import {
  PLANNER_EMPTY,
  PLANNER_UNREADABLE,
  WRONG_FILE_TYPE,
  describeImportFailure,
  describePlannerFailure,
  detectFormat,
  fileKind,
  plannerTooLarge,
} from "./importErrors.ts";
import type { PlannerReviewState } from "./PlannerReviewPage.tsx";
import { useFileDrop } from "./useFileDrop.ts";

const PastedSchema = z.object({ text: z.string() });
const HandedFileSchema = z.object({ file: z.instanceof(File) });

const DETECTED = {
  code: "Path of Building code detected",
  xml: "XML detected",
  planner: "Planner file (.build) detected",
} as const;

type Failure =
  | { readonly kind: "empty" }
  | { readonly kind: "engine"; readonly failure: EngineFailure; readonly format: BuildFormat }
  | { readonly kind: "planner"; readonly failure: EngineFailure }
  | { readonly kind: "file"; readonly message: string };

const FILE_TOO_LARGE: Failure = {
  kind: "engine",
  failure: { source: "build", error: { kind: "XmlTooLarge", max: MAX_XML_BYTES } },
  format: "xml",
};

function describeFailure(failure: Failure, treeVersion: string | undefined) {
  switch (failure.kind) {
    case "empty":
      return { message: "Paste a build code or XML first.", details: "empty input" };
    case "file":
      return { message: failure.message, details: failure.message };
    case "planner":
      return {
        message: describePlannerFailure(failure.failure, treeVersion),
        details: JSON.stringify(failure.failure),
      };
    case "engine":
      return {
        message: describeImportFailure(failure.failure, failure.format, treeVersion),
        details: JSON.stringify(failure.failure),
      };
  }
}

export function ImportPage() {
  const navigate = useNavigate();
  const importBuild = useBuildStore((s) => s.importBuild);
  const readPlanner = useBuildStore((s) => s.readPlanner);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion);
  const engineLoaded = useBuildStore((s) => s.engineInfo !== undefined);
  const location = useLocation();
  const pasted = PastedSchema.safeParse(location.state);
  const handed = HandedFileSchema.safeParse(location.state);
  const handedFile = handed.success ? handed.data.file : undefined;
  const consumed = useRef<File | undefined>(undefined);
  const [text, setText] = useState(pasted.success ? pasted.data.text : "");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure | undefined>(undefined);
  const inFlight = useRef(false);
  const errorRef = useRef<HTMLDivElement>(null);
  const fieldId = useId();
  const hintId = useId();
  const format = detectFormat(text);
  const [finished, setFinished] = useState(false);
  const [planner, setPlanner] = useState(false);

  const runPlanner = async (bytes: Uint8Array, fileName: string | null) => {
    inFlight.current = true;
    setBusy(true);
    setPlanner(true);
    setFinished(false);
    setFailure(undefined);
    try {
      const result = await readPlanner(bytes);
      setFinished(true);
      const state: PlannerReviewState = { fileName, result };
      await navigate("/import/planner", { state });
    } catch (err: unknown) {
      if (!(err instanceof EngineError)) throw err;
      setFailure({ kind: "planner", failure: err.failure });
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  };

  const readFile = async (file: File) => {
    const kind = fileKind(file.name);
    if (kind === "refused") {
      setFailure({ kind: "file", message: WRONG_FILE_TYPE });
      return;
    }
    if (kind === "text" && file.size > MAX_XML_BYTES) {
      setFailure(FILE_TOO_LARGE);
      return;
    }
    if (kind === "planner" && file.size > MAX_PLANNER_BYTES) {
      setFailure({ kind: "file", message: plannerTooLarge(MAX_PLANNER_BYTES) });
      return;
    }
    if (kind === "planner" && file.size === 0) {
      setFailure({ kind: "file", message: PLANNER_EMPTY });
      return;
    }
    let bytes: Uint8Array;
    try {
      bytes = new Uint8Array(await file.arrayBuffer());
    } catch {
      setFailure({ kind: "file", message: PLANNER_UNREADABLE });
      return;
    }
    const content = kind === "text" ? new TextDecoder().decode(bytes) : "";
    if (kind === "planner" || detectFormat(content) === "planner") {
      await runPlanner(bytes, file.name);
      return;
    }
    setFailure(undefined);
    setText(content);
  };
  const openFile = (file: File) => {
    if (inFlight.current) return;
    readFile(file).catch(reportError);
  };
  const drop = useFileDrop(!busy, openFile);

  const openHanded = useEffectEvent((file: File) => {
    void navigate(location.pathname, { replace: true, state: null });
    openFile(file);
  });
  useEffect(() => {
    if (handedFile === undefined || consumed.current === handedFile) return;
    consumed.current = handedFile;
    openHanded(handedFile);
  }, [handedFile]);

  useEffect(() => {
    document.title = "Import a build · theory-craft";
  }, []);

  useLayoutEffect(() => {
    if (failure !== undefined) errorRef.current?.focus();
  }, [failure]);

  const shown = failure === undefined ? undefined : describeFailure(failure, treeVersion);

  const run = async (build: BuildText) => {
    inFlight.current = true;
    setBusy(true);
    setFinished(false);
    setFailure(undefined);
    try {
      const loaded = await importBuild(build);
      if (loaded === undefined) return;
      setFinished(true);
      await navigate(`/b/${loaded.id}`);
    } catch (err: unknown) {
      if (!(err instanceof EngineError)) throw err;
      setFailure({ kind: "engine", failure: err.failure, format: build.format });
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  };

  const submit = () => {
    if (inFlight.current) return;
    if (format === undefined) {
      setFailure({ kind: "empty" });
      return;
    }
    if (format === "planner") {
      const bytes = new TextEncoder().encode(text);
      if (bytes.length > MAX_PLANNER_BYTES) {
        setFailure({ kind: "file", message: plannerTooLarge(MAX_PLANNER_BYTES) });
        return;
      }
      void runPlanner(bytes, null);
      return;
    }
    setPlanner(false);
    void run({ format, text });
  };

  const pickSample = (code: string) => {
    if (inFlight.current) return;
    setText(code);
    setPlanner(false);
    void run({ format: "code", text: code });
  };

  return (
    <div className={styles.page}>
      <Link to="/" className={styles.start}>
        <ArrowLeft size={16} strokeWidth={1.5} aria-hidden="true" />
        Start
      </Link>
      <h1 className={styles.title}>Import a build</h1>
      <p className={styles.subtitle}>
        Paste a Path of Building code or XML, or open a planner file. Builds stay in this browser.
      </p>
      <SessionOnlyBanner />
      <div className={cx(styles.panel, glass.glass, glass.ring)} {...drop.handlers}>
        {shown !== undefined && (
          <div ref={errorRef} tabIndex={-1} className={styles.error}>
            <Banner
              tone="error"
              title={shown.message}
              alert
              actions={
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    navigator.clipboard.writeText(shown.details).catch(() => undefined);
                  }}
                >
                  Copy error details
                </Button>
              }
            />
          </div>
        )}
        <label htmlFor={fieldId} className={styles.label}>
          Build code or XML
        </label>
        <div className={cx(styles.codeWrap, drop.dragging && styles.dragging)}>
          <textarea
            id={fieldId}
            className={styles.code}
            value={text}
            readOnly={busy}
            placeholder="Paste a Path of Building code or XML"
            aria-describedby={hintId}
            aria-invalid={failure !== undefined || undefined}
            spellCheck={false}
            autoFocus
            onChange={(e) => {
              setText(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
                e.preventDefault();
                submit();
              }
            }}
          />
          {drop.dragging && (
            <span className={styles.dropHint} aria-hidden="true">
              Drop to import
            </span>
          )}
        </div>
        <div id={hintId} className={cx(styles.meta, "caption")}>
          <span className={styles.detected}>
            {format !== undefined && (
              <>
                <Check size={14} strokeWidth={1.5} aria-hidden="true" />
                {DETECTED[format]}
              </>
            )}
          </span>
          <span>{text.length.toLocaleString("en-US")} characters</span>
        </div>
        <div className={styles.actions}>
          <Button variant="primary" size="lg" busy={busy} onClick={submit}>
            Import build
          </Button>
          <OpenFileButton disabled={busy} onFile={openFile} />
          <SampleList disabled={busy} onPick={pickSample} />
        </div>
        {(busy || finished) && (
          <ImportSteps
            progress={finished ? "done" : engineLoaded ? "working" : "loading-engine"}
            steps={planner ? PLANNER_STEPS : IMPORT_STEPS}
          />
        )}
      </div>
      <LimitedSupportNotice />
      <p className="caption">Builds stay in this browser. Nothing is uploaded.</p>
    </div>
  );
}
