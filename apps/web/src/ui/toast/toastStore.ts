import { type StoreApi, createStore } from "zustand";

export type ToastTone = "success" | "info" | "warning" | "error";

export interface ToastAction {
  readonly label: string;
  readonly onAction: () => void;
}

export interface ToastInput {
  readonly tone: ToastTone;
  readonly title: string;
  readonly body?: string;
  readonly action?: ToastAction;
}

export interface ToastItem extends ToastInput {
  readonly id: number;
}

export interface Announcement {
  readonly id: number;
  readonly tone: ToastTone;
  readonly text: string;
}

export interface ToastState {
  readonly items: readonly ToastItem[];
  readonly announcement: Announcement | undefined;
  readonly focused: number | undefined;
  readonly push: (input: ToastInput) => number;
  readonly dismiss: (id: number) => void;
  readonly setFocused: (id: number | undefined) => void;
}

export const MAX_TOASTS = 3;

/** Report whether a tone stays until dismissed (warning and error). */
export function isPersistent(tone: ToastTone): boolean {
  return tone === "warning" || tone === "error";
}

function evict(items: readonly ToastItem[], keep: ReadonlySet<number>): readonly ToastItem[] {
  let kept = items;
  while (kept.length > MAX_TOASTS) {
    const oldest = kept.find((item) => !isPersistent(item.tone) && !keep.has(item.id));
    if (oldest === undefined) break;
    kept = kept.filter((item) => item !== oldest);
  }
  return kept;
}

/** Create a toast store that drops the oldest success or info toast past `MAX_TOASTS`. */
export function createToastStore(): StoreApi<ToastState> {
  let nextId = 1;
  return createStore<ToastState>()((set) => ({
    items: [],
    announcement: undefined,
    focused: undefined,
    push: (input) => {
      const id = nextId++;
      set((state) => {
        const keep = new Set([id]);
        if (state.focused !== undefined) keep.add(state.focused);
        const text = input.body === undefined ? input.title : `${input.title}. ${input.body}`;
        return {
          items: evict([...state.items, { ...input, id }], keep),
          announcement: { id, tone: input.tone, text },
        };
      });
      return id;
    },
    dismiss: (id) => {
      set((state) => ({
        items: state.items.filter((item) => item.id !== id),
        focused: state.focused === id ? undefined : state.focused,
      }));
    },
    setFocused: (focused) => {
      set({ focused });
    },
  }));
}

const appToasts = createToastStore();

/** Return the app-wide toast store. */
export function toastStore(): StoreApi<ToastState> {
  return appToasts;
}

/** Show a toast on the app-wide store and return its id. */
export function toast(input: ToastInput): number {
  return appToasts.getState().push(input);
}
