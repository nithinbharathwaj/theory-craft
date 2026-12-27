import { BUILD_SECTIONS, buildSectionPath } from "./buildSections.ts";

export const SEQUENCE_TIMEOUT_MS = 1500;

export type ShortcutAction =
  { readonly kind: "navigate"; readonly to: string } | { readonly kind: "shortcuts" };

export interface KeyPress {
  readonly key: string;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly altKey: boolean;
  readonly timeStamp: number;
}

export interface ShortcutContext {
  readonly buildId: string | undefined;
  readonly inFlow: boolean;
}

export interface ShortcutResult {
  readonly pendingSince: number | undefined;
  readonly action: ShortcutAction | undefined;
}

const NONE: ShortcutResult = { pendingSince: undefined, action: undefined };

const navigate = (to: string): ShortcutResult => ({
  pendingSince: undefined,
  action: { kind: "navigate", to },
});

function afterG(key: string, { buildId }: ShortcutContext): ShortcutResult {
  if (key === "h") return navigate("/");
  if (key === "a") return navigate("/about");
  const section = BUILD_SECTIONS.find((s) => s.key === key);
  if (section === undefined || buildId === undefined) return NONE;
  return navigate(buildSectionPath(buildId, section));
}

export function resolveShortcut(
  press: KeyPress,
  pendingSince: number | undefined,
  context: ShortcutContext,
): ShortcutResult {
  if (press.ctrlKey || press.metaKey || press.altKey) return NONE;
  const pending =
    pendingSince !== undefined && press.timeStamp - pendingSince <= SEQUENCE_TIMEOUT_MS;
  if (pending) return afterG(press.key, context);
  switch (press.key) {
    case "g":
      return { pendingSince: press.timeStamp, action: undefined };
    case "?":
      return { pendingSince: undefined, action: { kind: "shortcuts" } };
    case "n":
      return context.inFlow ? NONE : navigate("/new/class");
    case "i":
      return context.inFlow ? NONE : navigate("/import");
    default:
      return NONE;
  }
}
