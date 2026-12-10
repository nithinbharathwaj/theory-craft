import AxeBuilder from "@axe-core/playwright";
import { type Page, expect } from "@playwright/test";

const SETTLED = `document.getAnimations().every((animation) =>
  animation.playState !== "running" ||
  animation.effect?.getComputedTiming().iterations === Infinity)`;

export async function expectAxeClean(page: Page): Promise<void> {
  await page.waitForFunction(SETTLED);
  const { violations } = await new AxeBuilder({ page }).analyze();
  const serious = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(
    serious.flatMap((v) =>
      v.nodes.map((n) => `${v.id}: ${n.target.join(" ")} ${n.failureSummary ?? ""}`),
    ),
  ).toEqual([]);
}
