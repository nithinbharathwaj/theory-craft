import { describe, expect, it } from "vitest";

import {
  type KeyPress,
  SEQUENCE_TIMEOUT_MS,
  type ShortcutContext,
  type ShortcutResult,
  resolveShortcut,
} from "./shortcuts.ts";

const ON_BUILD: ShortcutContext = { buildId: "b1", inFlow: false };
const HOME: ShortcutContext = { buildId: undefined, inFlow: false };
const IN_FLOW: ShortcutContext = { buildId: undefined, inFlow: true };

function press(key: string, timeStamp = 0, modifiers: Partial<KeyPress> = {}): KeyPress {
  return { key, ctrlKey: false, metaKey: false, altKey: false, timeStamp, ...modifiers };
}

function sequence(keys: readonly KeyPress[], context: ShortcutContext): ShortcutResult {
  let result: ShortcutResult = { pendingSince: undefined, action: undefined };
  for (const key of keys) result = resolveShortcut(key, result.pendingSince, context);
  return result;
}

const go = (to: string) => ({ kind: "navigate", to });

describe("resolveShortcut", () => {
  it.each([
    ["g then t opens the tree", ["g", "t"], ON_BUILD, go("/b/b1/tree")],
    ["g then s opens skills", ["g", "s"], ON_BUILD, go("/b/b1/skills")],
    ["g then i opens items, not import", ["g", "i"], ON_BUILD, go("/b/b1/items")],
    ["g then c opens calcs", ["g", "c"], ON_BUILD, go("/b/b1/calcs")],
    ["g then o opens config", ["g", "o"], ON_BUILD, go("/b/b1/config")],
    ["g then t without a build does nothing", ["g", "t"], HOME, undefined],
    ["g then h goes home", ["g", "h"], ON_BUILD, go("/")],
    ["g then a opens about", ["g", "a"], HOME, go("/about")],
    ["g then an unknown key does nothing", ["g", "x"], ON_BUILD, undefined],
    ["an unknown key after g ends the sequence", ["g", "x", "t"], ON_BUILD, undefined],
    ["g alone waits for the next key", ["g"], ON_BUILD, undefined],
    ["n starts a new build", ["n"], HOME, go("/new/class")],
    ["n does nothing inside the new build flow", ["n"], IN_FLOW, undefined],
    ["i opens import", ["i"], ON_BUILD, go("/import")],
    ["i does nothing inside the new build flow", ["i"], IN_FLOW, undefined],
    ["? opens the shortcuts dialog", ["?"], HOME, { kind: "shortcuts" }],
    ["g then g does nothing", ["g", "g"], ON_BUILD, undefined],
  ] as const)("%s", (_name, keys, context, action) => {
    const presses = keys.map((key) => press(key));

    expect(sequence(presses, context).action).toEqual(action);
  });

  it.each([
    ["exactly at the timeout navigates", SEQUENCE_TIMEOUT_MS, go("/b/b1/tree")],
    ["one millisecond past the timeout does nothing", SEQUENCE_TIMEOUT_MS + 1, undefined],
  ] as const)("the second key %s", (_name, delay, action) => {
    const keys = [press("g", 1000), press("t", 1000 + delay)];

    expect(sequence(keys, ON_BUILD).action).toEqual(action);
  });

  it.each([
    ["Ctrl", { ctrlKey: true }],
    ["Meta", { metaKey: true }],
    ["Alt", { altKey: true }],
  ] as const)("ignores keys pressed with %s", (_name, modifiers) => {
    expect(resolveShortcut(press("n", 0, modifiers), undefined, HOME).action).toBeUndefined();
    expect(sequence([press("g"), press("t", 0, modifiers)], ON_BUILD).action).toBeUndefined();
  });
});
