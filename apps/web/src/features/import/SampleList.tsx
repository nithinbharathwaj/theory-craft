import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";
import { z } from "zod";

import { dataUrl } from "../../engine/dataUrl.ts";
import { Button } from "../../ui/Button.tsx";
import styles from "./SampleList.module.css";

const SamplesSchema = z.array(z.object({ id: z.string(), label: z.string(), code: z.string() }));
type Sample = z.infer<typeof SamplesSchema>[number];

async function fetchSamples(): Promise<Sample[]> {
  const response = await fetch(dataUrl("samples/index.json"), {
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new Error(`samples answered ${String(response.status)}`);
  const body: unknown = await response.json();
  return SamplesSchema.parse(body);
}

interface SampleListProps {
  readonly disabled: boolean;
  readonly onPick: (code: string) => void;
}

export function SampleList({ disabled, onPick }: SampleListProps) {
  const [samples, setSamples] = useState<readonly Sample[] | "failed" | undefined>(undefined);
  const [open, setOpen] = useState(false);
  const listId = useId();

  const toggle = () => {
    setOpen(!open);
    if (samples === undefined || samples === "failed") {
      fetchSamples().then(setSamples, () => {
        setSamples("failed");
      });
    }
  };

  return (
    <div className={styles.samples}>
      <Button
        variant="ghost"
        disabled={disabled}
        aria-expanded={open}
        aria-controls={listId}
        icon={<ChevronDown size={16} strokeWidth={1.5} aria-hidden="true" />}
        onClick={toggle}
      >
        Try an example
      </Button>
      <ul id={listId} hidden={!open} className={styles.list} aria-label="Example builds">
        {samples === "failed" && <li className="caption">Examples couldn't be loaded.</li>}
        {samples !== undefined &&
          samples !== "failed" &&
          samples.map((sample) => (
            <li key={sample.id}>
              <Button
                variant="secondary"
                disabled={disabled}
                onClick={() => {
                  setOpen(false);
                  onPick(sample.code);
                }}
              >
                {sample.label}
              </Button>
            </li>
          ))}
      </ul>
    </div>
  );
}
