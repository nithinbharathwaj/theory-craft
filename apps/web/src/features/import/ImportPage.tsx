import { ArrowLeft, Check } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { z } from "zod";

import { EngineError, type EngineFailure } from "../../engine/EngineError.ts";
import { type BuildFormat, type BuildText, MAX_XML_BYTES } from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { SessionOnlyBanner } from "../library/SessionOnlyBanner.tsx";
import styles from "./ImportPage.module.css";
import { ImportSteps } from "./ImportSteps.tsx";
import { LimitedSupportNotice } from "./LimitedSupportNotice.tsx";
import { OpenFileButton } from "./OpenFileButton.tsx";
import { SampleList } from "./SampleList.tsx";
import { describeImportFailure, detectFormat } from "./importErrors.ts";
import { useFileDrop } from "./useFileDrop.ts";

const PastedSchema = z.object({ text: z.string() });

const DETECTED = { code: "Path of Building code detected", xml: "XML detected" } as const;

type Failure =
  | { readonly kind: "empty" }
  | { readonly kind: "engine"; readonly failure: EngineFailure; readonly format: BuildFormat };

const FILE_TOO_LARGE: Failure = {
  kind: "engine",
  failure: { source: "build", error: { kind: "XmlTooLarge", max: MAX_XML_BYTES } },
  format: "xml",
};

function describeFailure(failure: Failure, treeVersion: string | undefined) {
  return failure.kind === "empty"
    ? { message: "Paste a build code or XML first.", details: "empty input" }
    : {
        message: describeImportFailure(failure.failure, failure.format, treeVersion),
        details: JSON.stringify(failure.failure),
      };
}

export function ImportPage() {
  const navigate = useNavigate();
  const importBuild = useBuildStore((s) => s.importBuild);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion);
  const engineLoaded = useBuildStore((s) => s.engineInfo !== undefined);
  const pasted = PastedSchema.safeParse(useLocation().state);
  const [text, setText] = useState(pasted.success ? pasted.data.text : "");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure | undefined>(undefined);
  const inFlight = useRef(false);
  const errorRef = useRef<HTMLDivElement>(null);
  const fieldId = useId();
  const hintId = useId();
  const format = detectFormat(text);
  const [finished, setFinished] = useState(false);

  const openFile = (file: File) => {
    if (file.size > MAX_XML_BYTES) {
      setFailure(FILE_TOO_LARGE);
      return;
    }
    file.text().then(setText, () => undefined);
  };
  const drop = useFileDrop(!busy, openFile);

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
    void run({ format, text });
  };

  const pickSample = (code: string) => {
    if (inFlight.current) return;
    setText(code);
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
        Paste a Path of Building code or XML. Builds stay in this browser.
      </p>
      <SessionOnlyBanner />
      <div className={cx(styles.panel, glass.glass, glass.ring)}>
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
        <div className={cx(styles.codeWrap, drop.dragging && styles.dragging)} {...drop.handlers}>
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
          <ImportSteps progress={finished ? "done" : engineLoaded ? "working" : "loading-engine"} />
        )}
      </div>
      <LimitedSupportNotice />
      <p className="caption">Builds stay in this browser. Nothing is uploaded.</p>
    </div>
  );
}
