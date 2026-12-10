import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { EngineError, type EngineFailure } from "../../engine/EngineError.ts";
import type { BuildFormat, BuildText } from "../../engine/contract.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import styles from "./ImportPage.module.css";
import { LimitedSupportNotice } from "./LimitedSupportNotice.tsx";
import { OpenFileButton } from "./OpenFileButton.tsx";
import { SampleList } from "./SampleList.tsx";
import { describeImportFailure, detectFormat } from "./importErrors.ts";

const DETECTED = { code: "Path of Building code detected", xml: "XML detected" } as const;

type Failure =
  | { readonly kind: "empty" }
  | { readonly kind: "engine"; readonly failure: EngineFailure; readonly format: BuildFormat };

function describeFailure(failure: Failure, treeVersion: string) {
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
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion ?? "0_5");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure | undefined>(undefined);
  const inFlight = useRef(false);
  const errorRef = useRef<HTMLDivElement>(null);
  const fieldId = useId();
  const hintId = useId();
  const format = detectFormat(text);

  useEffect(() => {
    document.title = "theory-craft · build planner for Path of Exile 2";
  }, []);

  useEffect(() => {
    if (failure !== undefined) errorRef.current?.focus();
  }, [failure]);

  const shown = failure === undefined ? undefined : describeFailure(failure, treeVersion);

  const run = async (build: BuildText) => {
    inFlight.current = true;
    setBusy(true);
    setFailure(undefined);
    try {
      const loaded = await importBuild(build);
      if (loaded !== undefined) await navigate(`/b/${loaded.id}`);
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
      <h1 className="display-hero">Plan your build</h1>
      <p className={styles.subtitle}>A build planner for Path of Exile 2.</p>
      <div className={styles.panel}>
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
        <div id={hintId} className={cx(styles.meta, "caption")}>
          <span>{format === undefined ? "" : DETECTED[format]}</span>
          <span>{text.length.toLocaleString("en-US")} characters</span>
        </div>
        <div className={styles.actions}>
          <Button variant="primary" busy={busy} onClick={submit}>
            Import build
          </Button>
          <OpenFileButton disabled={busy} onText={setText} />
          <SampleList disabled={busy} onPick={pickSample} />
        </div>
        <p className="caption">Builds stay in this browser. Nothing is uploaded.</p>
        <LimitedSupportNotice />
      </div>
    </div>
  );
}
