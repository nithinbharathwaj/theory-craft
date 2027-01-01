import { useEffect, useMemo, useState } from "react";

import type { BuildText, ConfigSection } from "../../engine/contract.ts";
import { buildXml } from "../../lib/library/exportCode.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { ConfigXmlError, type SavedConfig, readConfig } from "./configXml.ts";

export type ConfigData =
  | { readonly status: "loading" }
  | { readonly status: "failed" }
  | {
      readonly status: "ready";
      readonly sections: readonly ConfigSection[];
      readonly saved: SavedConfig;
    };

type Loaded<T> = T | "loading" | "failed";

function useSections(attempt: number): Loaded<readonly ConfigSection[]> {
  const configOptions = useBuildStore((s) => s.configOptions);
  const [sections, setSections] = useState<Loaded<readonly ConfigSection[]>>("loading");
  useEffect(() => {
    let current = true;
    configOptions().then(
      (loaded) => {
        if (current) setSections(loaded);
      },
      () => {
        if (current) setSections("failed");
      },
    );
    return () => {
      current = false;
    };
  }, [configOptions, attempt]);
  return sections;
}

function useXml(input: BuildText): Loaded<string> {
  const [decoded, setDecoded] = useState<{ readonly code: string; readonly xml: Loaded<string> }>();
  const code = input.format === "code" ? input.text : undefined;
  useEffect(() => {
    if (code === undefined) return undefined;
    let current = true;
    buildXml({ format: "code", text: code }).then(
      (xml) => {
        if (current) setDecoded({ code, xml });
      },
      () => {
        if (current) setDecoded({ code, xml: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [code]);
  if (code === undefined) return input.text;
  return decoded?.code === code ? decoded.xml : "loading";
}

function read(xml: Loaded<string>): Loaded<SavedConfig> {
  if (xml === "loading" || xml === "failed") return xml;
  try {
    return readConfig(xml);
  } catch (err: unknown) {
    if (err instanceof ConfigXmlError) return "failed";
    throw err;
  }
}

export function useConfigData(input: BuildText): {
  readonly data: ConfigData;
  readonly retry: () => void;
} {
  const [attempt, setAttempt] = useState(0);
  const sections = useSections(attempt);
  const xml = useXml(input);
  const saved = useMemo(() => read(xml), [xml]);
  const retry = () => {
    setAttempt((n) => n + 1);
  };
  if (sections === "failed" || saved === "failed") return { data: { status: "failed" }, retry };
  if (sections === "loading" || saved === "loading") return { data: { status: "loading" }, retry };
  return { data: { status: "ready", sections, saved }, retry };
}
