import { type Locator, type Page, expect } from "@playwright/test";
import { z } from "zod";

import { readGolden } from "../scripts/fixtures.ts";
import { importCode } from "./importBuild.ts";

const PointSchema = z.object({ x: z.number(), y: z.number() });

const NODE_SCALE = 0.6;

export async function openImportedTree(page: Page, fixture: string): Promise<Locator> {
  const { code } = readGolden({ id: fixture, golden: fixture });
  await importCode(page, code);
  await page.getByRole("link", { name: /Passive tree/ }).click();
  const canvas = page.getByRole("application", { name: "Passive tree" }).locator("canvas");
  await expect(canvas).toBeVisible();
  return canvas;
}

export interface Hovered {
  readonly tooltip: Locator;
  readonly click: () => Promise<void>;
  readonly rightClick: () => Promise<void>;
}

export async function hoverNode(page: Page, canvas: Locator, node: number): Promise<Hovered> {
  const point = PointSchema.parse(
    await page.evaluate(
      `(() => {
        window.__theoryCraftTree.centreOn(${String(node)}, ${String(NODE_SCALE)});
        return window.__theoryCraftTree.screenPoint(${String(node)});
      })()`,
    ),
  );
  const box = await canvas.boundingBox();
  if (box === null) throw new Error("the tree canvas has no box");
  const at = { x: box.x + point.x, y: box.y + point.y };
  await page.mouse.move(box.x + 1, box.y + 1);
  await page.mouse.move(at.x, at.y);
  const tooltip = page.getByRole("tooltip");
  await expect(tooltip).toBeVisible();
  return {
    tooltip,
    click: () => page.mouse.click(at.x, at.y),
    rightClick: () => page.mouse.click(at.x, at.y, { button: "right" }),
  };
}
