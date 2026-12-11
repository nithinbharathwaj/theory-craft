import { z } from "zod";

import { dataUrl } from "../../engine/dataUrl.ts";

const SamplesSchema = z.array(
  z.object({
    id: z.string(),
    label: z.string(),
    code: z.string(),
    className: z.string(),
    level: z.number().int(),
  }),
);

export type Sample = z.infer<typeof SamplesSchema>[number];

/** Load the bundled example list. Rejects on a non-2xx answer, a bad shape, or after 10s. */
export async function fetchSamples(): Promise<Sample[]> {
  const response = await fetch(dataUrl("samples/index.json"), {
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new Error(`samples answered ${String(response.status)}`);
  const body: unknown = await response.json();
  return SamplesSchema.parse(body);
}
