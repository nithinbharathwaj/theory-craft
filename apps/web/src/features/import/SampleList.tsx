import { useState } from "react";

import { Menu, type MenuContent } from "../../ui/Menu.tsx";
import { type Sample, fetchSamples } from "./samples.ts";

interface SampleListProps {
  readonly disabled: boolean;
  readonly onPick: (code: string) => void;
}

function menuContent(samples: readonly Sample[] | "failed" | undefined): MenuContent {
  if (samples === undefined) return { kind: "message", text: "Loading examples…" };
  if (samples === "failed") return { kind: "message", text: "Examples couldn't be loaded." };
  return { kind: "items", items: samples.map(({ id, label }) => ({ id, label })) };
}

export function SampleList({ disabled, onPick }: SampleListProps) {
  const [samples, setSamples] = useState<readonly Sample[] | "failed" | undefined>(undefined);

  const load = () => {
    if (samples !== undefined && samples !== "failed") return;
    setSamples(undefined);
    fetchSamples().then(setSamples, () => {
      setSamples("failed");
    });
  };

  return (
    <Menu
      label="Try an example"
      disabled={disabled}
      content={menuContent(samples)}
      onOpen={load}
      onSelect={(id) => {
        if (samples === undefined || samples === "failed") return;
        const sample = samples.find((candidate) => candidate.id === id);
        if (sample !== undefined) onPick(sample.code);
      }}
    />
  );
}
