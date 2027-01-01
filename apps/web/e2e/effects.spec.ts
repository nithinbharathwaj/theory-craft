import { type Locator, type Page, expect, test } from "@playwright/test";

import { z } from "zod";

import { expectAxeClean } from "./axe.ts";

const VISUAL = process.env.TC_VISUAL === "1";

interface Pass {
  readonly name: string;
  readonly prepare: (page: Page) => Promise<void>;
  readonly confirm: (page: Page) => Promise<void>;
}

interface Screen {
  readonly name: string;
  readonly open: (page: Page) => Promise<Locator>;
}

const REDUCED_TRANSPARENCY = JSON.stringify({
  reduceMotion: "system",
  reduceTransparency: true,
  tiltCards: "system",
  gameArt: "system",
});

const AURORA_TIMING = `document.getAnimations()
  .filter((animation) => /drift-/.test(animation.animationName ?? ""))
  .map((animation) => {
    const timing = animation.effect.getComputedTiming();
    return {
      running: animation.playState === "running",
      iterations: String(timing.iterations),
      direction: timing.direction,
    };
  })`;

const AuroraTimingSchema = z.array(
  z.object({ running: z.boolean(), iterations: z.string(), direction: z.string() }),
);

const RUNNING_ENDLESS = `document.getAnimations()
  .filter((animation) =>
    animation.playState === "running" &&
    animation.effect?.getComputedTiming().iterations === Infinity)
  .map((animation) => animation.animationName ?? animation.constructor.name)`;

async function expectMotionStopped(page: Page): Promise<void> {
  expect(AuroraTimingSchema.parse(await page.evaluate(AURORA_TIMING))).toEqual([]);
  expect(z.array(z.string()).parse(await page.evaluate(RUNNING_ENDLESS))).toEqual([]);
}

const PASSES: readonly Pass[] = [
  {
    name: "reduced motion",
    prepare: () => Promise.resolve(),
    confirm: async (page) => {
      const root = page.locator("html");
      await expect(root).toHaveAttribute("data-motion", "reduce");
      await expect(root).toHaveAttribute("data-glass", "on");
      await expectMotionStopped(page);
    },
  },
  {
    name: "forced colours",
    prepare: async (page) => {
      await page.emulateMedia({ forcedColors: "active" });
    },
    confirm: async (page) => {
      expect(await page.evaluate('matchMedia("(forced-colors: active)").matches')).toBe(true);
    },
  },
  {
    name: "reduced transparency",
    prepare: async (page) => {
      await page.addInitScript(
        `localStorage.setItem("theory-craft.preferences", ${JSON.stringify(REDUCED_TRANSPARENCY)})`,
      );
    },
    confirm: async (page) => {
      await expect(page.locator("html")).toHaveAttribute("data-glass", "off");
    },
  },
];

function heading(page: Page, name: string): Locator {
  return page.getByRole("heading", { level: 1, name });
}

function choice(page: Page, name: RegExp): Locator {
  return page.locator("label").filter({ has: page.getByRole("radio", { name }) });
}

async function calculated(page: Page, diagnostics: string): Promise<Locator> {
  const tile = page.getByRole("main").getByRole("region", { name: "Diagnostics", exact: true });
  await expect(tile).toContainText(diagnostics);
  const stats = page.getByRole("complementary", { name: "Build stats" });
  await expect(stats.locator("[aria-busy]")).toHaveCount(0);
  await expect(stats.getByText("Total Life")).toBeVisible();
  return tile;
}

async function createWitch(page: Page): Promise<void> {
  await page.goto("./new/details?class=witch&ascendancy=later&level=1");
  await expect(page.getByRole("textbox", { name: "Build name" })).toHaveValue("Witch build");
  await page.getByRole("button", { name: "Create build" }).click();
  await expect(heading(page, "Witch build")).toBeFocused();
}

const CONFIG_CHANGES = [
  ["Elemental Resistance penalty:", "Act 1 (0%)"],
  ["Ailment calculation mode:", "Crits Only"],
  ["Cooldown calculation mode:", "Average"],
  ["Is the enemy a Boss?", "No"],
] as const;

async function openConfig(page: Page): Promise<Locator> {
  await createWitch(page);
  await page
    .getByRole("navigation", { name: "Build sections" })
    .getByRole("link", { name: "Config" })
    .click();
  await expect(heading(page, "Configuration")).toBeFocused();
  return page.getByRole("button", { name: "General" });
}

const SCREENS: readonly Screen[] = [
  {
    name: "start",
    open: async (page) => {
      await page.goto("./");
      return heading(page, "Plan your build");
    },
  },
  {
    name: "import",
    open: async (page) => {
      await page.goto("./import");
      return heading(page, "Import a build");
    },
  },
  {
    name: "new build class",
    open: async (page) => {
      await page.goto("./new/class");
      await expect(heading(page, "Choose a class")).toBeVisible();
      return choice(page, /^Witch\./);
    },
  },
  {
    name: "new build ascendancy",
    open: async (page) => {
      await page.goto("./new/ascendancy?class=witch");
      await expect(heading(page, "Choose an ascendancy")).toBeVisible();
      return choice(page, /^Infernalist\./);
    },
  },
  {
    name: "new build details",
    open: async (page) => {
      await page.goto("./new/details?class=witch&ascendancy=later&level=1");
      return page.getByRole("textbox", { name: "Build name" });
    },
  },
  {
    name: "build overview new",
    open: async (page) => {
      await createWitch(page);
      return calculated(page, "No problems found");
    },
  },
  {
    name: "build overview imported",
    open: async (page) => {
      await page.goto("./import");
      await page.getByRole("button", { name: "Try an example" }).click();
      await page.getByRole("menuitem", { name: "Monk, level 50, custom modifiers" }).click();
      await expect(heading(page, "Imported build")).toBeVisible();
      return calculated(page, "1 warning");
    },
  },
  {
    name: "config default",
    open: openConfig,
  },
  {
    name: "config changed only",
    open: async (page) => {
      const panel = await openConfig(page);
      for (const [label, choice] of CONFIG_CHANGES) {
        await page.getByRole("combobox", { name: label }).selectOption({ label: choice });
      }
      await page.getByRole("checkbox", { name: "Changed only" }).check();
      await expect(page.getByText("4 options changed from the defaults")).toBeVisible();
      return panel;
    },
  },
  {
    name: "config show all",
    open: async (page) => {
      const panel = await openConfig(page);
      await page.getByRole("checkbox", { name: "Show all options" }).check();
      return panel;
    },
  },
  {
    name: "config errors",
    open: async (page) => {
      await openConfig(page);
      await page.getByRole("textbox", { name: "Enemy Level:" }).fill("-5");
      return page.getByText("Enter a whole number from 0 to 9999999.");
    },
  },
  {
    name: "config narrow",
    open: async (page) => {
      await page.setViewportSize({ width: 390, height: 844 });
      return openConfig(page);
    },
  },
  {
    name: "about",
    open: async (page) => {
      await page.goto("./about");
      return heading(page, "About theory-craft");
    },
  },
  {
    name: "command palette",
    open: async (page) => {
      await page.goto("./");
      await expect(heading(page, "Plan your build")).toBeVisible();
      await page.getByRole("banner").getByRole("button", { name: "Search" }).click();
      return page.getByRole("dialog", { name: "Command palette" });
    },
  },
  {
    name: "toast",
    open: async (page) => {
      await createWitch(page);
      const card = page.getByRole("region", { name: "Notifications" }).getByRole("listitem");
      await card.hover();
      await expect(card).toHaveText("Created Witch build");
      return card;
    },
  },
];

function slug(text: string): string {
  return text.replaceAll(" ", "-");
}

test.describe("effects acceptance", () => {
  test.skip(
    ({ forcedColors }) => forcedColors === "active",
    "each pass sets its own media, so the forced-colors project would repeat them",
  );

  for (const pass of PASSES) {
    test.describe(pass.name, () => {
      for (const screen of SCREENS) {
        test(`${screen.name} passes axe`, async ({ page }) => {
          await pass.prepare(page);

          await expect(await screen.open(page)).toBeVisible();
          await pass.confirm(page);
          await expectAxeClean(page);
          if (VISUAL) {
            await expect(page).toHaveScreenshot(`${slug(screen.name)}--${slug(pass.name)}.png`);
          }
        });
      }
    });
  }

  test.describe("full motion", () => {
    test.use({ reducedMotion: "no-preference" });

    test("the three aurora layers drift back and forth without end", async ({ page }) => {
      await page.goto("./");
      await expect(heading(page, "Plan your build")).toBeVisible();

      const timings = AuroraTimingSchema.parse(await page.evaluate(AURORA_TIMING));
      expect(timings).toEqual(
        Array.from({ length: 3 }, () => ({
          running: true,
          iterations: "Infinity",
          direction: "alternate",
        })),
      );
    });
  });

  test.describe("reduced motion without the motion attribute", () => {
    test("the media query alone stops the aurora and every endless animation", async ({ page }) => {
      await page.goto("./new/class");
      await expect(choice(page, /^Witch\./)).toBeVisible();
      await page.evaluate('document.documentElement.removeAttribute("data-motion")');

      await expect(page.locator("html")).not.toHaveAttribute("data-motion");
      expect(await page.evaluate('matchMedia("(prefers-reduced-motion: reduce)").matches')).toBe(
        true,
      );
      await expectMotionStopped(page);
    });
  });
});
