import { createContext } from 'svelte';
import type { EditTarget } from '#lib/wasm.ts';

/** What the command palette opens on. */
export interface PaletteEdit {
  /** Where a commit lands. */
  readonly target: EditTarget;
  /** The text the input starts with. */
  readonly text: string;
}

/** The command palette's opener, for the shell and any page. */
export class PaletteStore {
  #edit = $state.raw<PaletteEdit | null>(null);

  /** What the open palette edits; `null` while it is closed. */
  get edit(): PaletteEdit | null {
    return this.#edit;
  }

  /** Opens it blank. A commit joins the stored query. */
  openBlank(): void {
    this.#edit = { target: { kind: 'append' }, text: '' };
  }

  /** Opens it on the chip whose `text` is `conjunct`. */
  editChip(conjunct: string): void {
    this.#edit = { target: { kind: 'conjunct', text: conjunct }, text: conjunct };
  }

  /** Opens it on the whole stored query, `query`. */
  editQuery(query: string): void {
    this.#edit = { target: { kind: 'whole' }, text: query };
  }

  close(): void {
    this.#edit = null;
  }
}

export const [usePalette, providePalette] = createContext<PaletteStore>();
