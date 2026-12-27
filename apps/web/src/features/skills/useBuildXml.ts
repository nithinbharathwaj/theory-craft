import { useEffect, useState } from "react";

import type { BuildText } from "../../engine/contract.ts";
import { buildXml } from "../../lib/library/exportCode.ts";

export type XmlState =
  | { readonly kind: "loading" }
  | { readonly kind: "ready"; readonly xml: string }
  | { readonly kind: "failed" };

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
      () => {
        if (current) setDecoded({ code: input.text, state: { kind: "failed" } });
      },
    );
    return () => {
      current = false;
    };
  }, [input]);
  if (input.format === "xml") return { kind: "ready", xml: input.text };
  return decoded?.code === input.text ? decoded.state : LOADING;
}
