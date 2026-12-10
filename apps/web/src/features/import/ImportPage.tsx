import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "react-router";

import { EngineError } from "../../engine/EngineError.ts";
import type { BuildText } from "../../engine/contract.ts";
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

interface Failure {
  readonly message: string;
  readonly details: string;
}

export function ImportPage() {
  const navigate = useNavigate();
  const importBuild = useBuildStore((s) => s.importBuild);
  const treeVersion = useBuildStore((s) => s.engineInfo?.treeVersion ?? "0_5");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure | undefined>(undefined);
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

  const run = async (build: BuildText) => {
    setBusy(true);
    setFailure(undefined);
    try {
      const loaded = await importBuild(build);
      await navigate(`/b/${loaded.id}`);
    } catch (err: unknown) {
      if (!(err instanceof EngineError)) throw err;
      setFailure({
        message: describeImportFailure(err.failure, build.format, treeVersion),
        details: JSON.stringify(err.failure),
      });
    } finally {
      setBusy(false);
    }
  };

  const submit = () => {
    if (format === undefined) {
      setFailure({ message: "Paste a build code or XML first.", details: "empty input" });
      return;
    }
    void run({ format, text });
  };

  const pickSample = (code: string) => {
    setText(code);
    void run({ format: "code", text: code });
  };

  return (
    <div className={styles.page}>
      <h1 className="display-hero">Plan your build</h1>
      <p className={styles.subtitle}>A build planner for Path of Exile 2.</p>
      <div className={styles.panel}>
        {failure !== undefined && (
          <div ref={errorRef} tabIndex={-1} className={styles.error}>
            <Banner
              tone="error"
              title={failure.message}
              alert
              actions={
                <Button
                  variant="ghost"
                  onClick={() => {
                    navigator.clipboard.writeText(failure.details).catch(() => undefined);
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
