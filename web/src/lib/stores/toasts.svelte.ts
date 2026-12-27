import { createContext, untrack } from 'svelte';

const DISMISS_AFTER_MS = 7_000;

export type ToastKind = 'info' | 'success' | 'warn' | 'error';

export interface ToastAction {
  label: string;
  /** Runs on a click, which then dismisses the toast. */
  onActivate: () => void;
}

export interface Toast {
  id: number;
  kind: ToastKind;
  /** `\n` starts a new line. */
  message: string;
  action: ToastAction | undefined;
}

export class ToastStore {
  #items = $state.raw<readonly Toast[]>([]);
  #nextId = 0;

  /** Newest last. */
  get items(): readonly Toast[] {
    return this.#items;
  }

  /** Shows a toast for seven seconds and returns its id. */
  push(kind: ToastKind, message: string, action?: ToastAction): number {
    const id = this.pushSticky(kind, message, action);
    setTimeout(() => this.dismiss(id), DISMISS_AFTER_MS);
    return id;
  }

  /** Shows a toast until the user dismisses it and returns its id. */
  pushSticky(kind: ToastKind, message: string, action?: ToastAction): number {
    const id = this.#nextId++;
    this.#items = [...untrack(() => this.#items), { id, kind, message, action }];
    return id;
  }

  dismiss(id: number): void {
    this.#items = this.#items.filter((toast) => toast.id !== id);
  }
}

export const [useToasts, provideToasts] = createContext<ToastStore>();
