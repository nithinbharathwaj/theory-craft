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

export interface ToastState {
  readonly items: readonly ToastItem[];
  readonly push: (input: ToastInput) => number;
  readonly dismiss: (id: number) => void;
}

export const MAX_TOASTS = 3;

export function createToastStore(): StoreApi<ToastState> {
  let nextId = 1;
  return createStore<ToastState>()((set) => ({
    items: [],
    push: (input) => {
      const id = nextId++;
      set((state) => ({ items: [...state.items, { ...input, id }].slice(-MAX_TOASTS) }));
      return id;
    },
    dismiss: (id) => {
      set((state) => ({ items: state.items.filter((item) => item.id !== id) }));
    },
  }));
}

const appToasts = createToastStore();

export function toastStore(): StoreApi<ToastState> {
  return appToasts;
}

export function toast(input: ToastInput): number {
  return appToasts.getState().push(input);
}
