import { type Page, chromium } from "@playwright/test";
import { parseArgs } from "node:util";
import { z } from "zod";

import { type TraceEvent, TraceEventSchema, type Verdict, summarizeTrace } from "./perfTrace.ts";

const TRACE_CATEGORIES = [
  "devtools.timeline",
  "disabled-by-default-devtools.timeline.frame",
  "benchmark",
  "cc",
];

const { values } = parseArgs({
  options: {
    url: { type: "string", default: "http://127.0.0.1:4173/theory-craft/" },
    browser: { type: "string" },
    seconds: { type: "string", default: "5" },
    cpu: { type: "string", default: "4" },
    "long-ms": { type: "string", default: "8" },
  },
});

function positive(name: string, text: string): number {
  const value = Number(text);
  if (!Number.isFinite(value) || value <= 0) throw new Error(`--${name} must be a positive number`);
  return value;
}

const seconds = positive("seconds", values.seconds);
const cpuRate = positive("cpu", values.cpu);
const longMs = positive("long-ms", values["long-ms"]);

interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

const SETTLED = `document.getAnimations().every((animation) =>
  animation.playState !== "running" ||
  animation.effect?.getComputedTiming().iterations === Infinity)`;

const RUNNING_AURORA = `document.getAnimations().filter((animation) =>
  animation.playState === "running" && /drift-/.test(animation.animationName ?? "")).length`;

async function classCards(page: Page): Promise<Box[]> {
  const cards = await page
    .locator("label")
    .filter({ has: page.getByRole("radio") })
    .all();
  const boxes = await Promise.all(cards.map((card) => card.boundingBox()));
  return boxes.filter((box) => box !== null);
}

async function hoverAcross(page: Page, cards: readonly Box[]): Promise<void> {
  const end = performance.now() + seconds * 1000;
  for (let index = 0; performance.now() < end; index += 1) {
    const card = cards[index % cards.length];
    if (card === undefined) return;
    await page.mouse.move(card.x + card.width / 2, card.y + card.height / 2, { steps: 12 });
  }
}

const EXIT_CODES = {
  "within budget": 0,
  "over budget": 1,
  "no frames recorded": 2,
} as const satisfies Record<Verdict, number>;

const browser = await chromium.launch(
  values.browser === undefined ? {} : { executablePath: values.browser },
);
try {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 1,
    reducedMotion: "no-preference",
    colorScheme: "dark",
  });
  const page = await context.newPage();
  await page.goto(new URL("new/class", values.url).href);
  await page.getByRole("heading", { level: 1, name: "Choose a class" }).waitFor();
  await page.getByRole("radio").first().waitFor({ state: "attached" });
  await page.waitForFunction(SETTLED);
  const cards = await classCards(page);
  if (cards.length === 0) throw new Error("the class step shows no cards");
  const aurora = z.number().parse(await page.evaluate(RUNNING_AURORA));
  if (aurora !== 3) throw new Error(`${String(aurora)} of the 3 aurora layers are running`);

  const cdp = await context.newCDPSession(page);
  const events: TraceEvent[] = [];
  cdp.on("Tracing.dataCollected", ({ value }) => {
    for (const raw of value) {
      const parsed = TraceEventSchema.safeParse(raw);
      if (parsed.success) events.push(parsed.data);
    }
  });
  const complete = new Promise<void>((resolve) => {
    cdp.once("Tracing.tracingComplete", () => {
      resolve();
    });
  });
  await cdp.send("Performance.enable");
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: cpuRate });
  await cdp.send("Tracing.start", {
    traceConfig: { includedCategories: TRACE_CATEGORIES },
    transferMode: "ReportEvents",
  });
  await hoverAcross(page, cards);
  await cdp.send("Tracing.end");
  await complete;
  const { metrics } = await cdp.send("Performance.getMetrics");

  const summary = summarizeTrace(events, longMs);
  const metric = (name: string) => metrics.find((m) => m.name === name)?.value;
  console.log(
    JSON.stringify(
      {
        browser: browser.version(),
        viewport: "1440x900",
        cpuThrottle: cpuRate,
        seconds,
        cards: cards.length,
        auroraLayers: aurora,
        longTaskMs: longMs,
        ...summary,
        metrics: {
          recalcStyleCount: metric("RecalcStyleCount"),
          layoutCount: metric("LayoutCount"),
          taskDurationS: metric("TaskDuration"),
        },
      },
      null,
      2,
    ),
  );
  process.exitCode = EXIT_CODES[summary.verdict];
} finally {
  await browser.close();
}
