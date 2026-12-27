import { useEffect, useState } from "react";

import type { BuildText } from "../../engine/contract.ts";
import { BuildCodeError, type BuildCodeProblem, buildXml } from "../../lib/library/exportCode.ts";

export type XmlState =
  | { readonly kind: "loading" }
  | { readonly kind: "ready"; readonly xml: string }
  | { readonly kind: "failed"; readonly problem: BuildCodeProblem | undefined };

const LOADING: XmlState = { kind: "loading" };

export function useBuildXml(input: BuildText): XmlState {
  const [decoded, setDecoded] = useState<{ readonly code: string; readonly state: XmlState }>();
  useEffect(() => {
    if (input.format === "xml") return undefined;
    let current = true;
    buildXml(input).then(
      (xml) => {
        if (current) setDecoded({ code: input.text, state: { kind: "ready", xml } });
      },
      (err: unknown) => {
        if (!(err instanceof BuildCodeError)) globalThis.reportError(err);
        const problem = err instanceof BuildCodeError ? err.problem : undefined;
        if (current) setDecoded({ code: input.text, state: { kind: "failed", problem } });
      },
    );
    return () => {
      current = false;
    };
  }, [input]);
  if (input.format === "xml") return { kind: "ready", xml: input.text };
  return decoded?.code === input.text ? decoded.state : LOADING;
}
