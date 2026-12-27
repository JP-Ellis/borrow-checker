import type { CommodityInfo } from '#lib/api/generated/contract.ts';
import { type Settled, settleLegs } from '#lib/wasm.ts';
import {
  blankLeg,
  cannotSave,
  carryUids,
  type DraftContent,
  type DraftLeg,
  defaultCurrency,
  nextUid,
  readDraft,
  type TransactionDraft,
} from './draft.ts';

/** A draft on screen. Every change replaces it, so a reference to one is a snapshot. */
export class DraftForm {
  #draft: TransactionDraft;
  /** What each leg reads as, in order, and what they balance to. */
  readonly settled: Settled = $derived.by(() =>
    settleLegs(
      this.#draft.legs.map(({ amount, currency, cost }) => ({ amount, currency, cost })),
      this.#currencies(),
    ),
  );
  readonly #currencies: () => readonly CommodityInfo[];
  /** Why the draft as it was could not be saved. */
  #refusal = $state.raw<{ of: TransactionDraft; problem: string }>();

  constructor(draft: TransactionDraft, currencies: () => readonly CommodityInfo[]) {
    this.#draft = $state.raw(draft);
    this.#currencies = currencies;
  }

  get draft(): TransactionDraft {
    return this.#draft;
  }

  /** Whether the legs have no transaction to stand for them. */
  get blocked(): boolean {
    return cannotSave(this.settled.balance);
  }

  /** Why the last `read` failed, until the draft changes. */
  get problem(): string | undefined {
    return this.#refusal?.of === this.#draft ? this.#refusal.problem : undefined;
  }

  /** The currency that a new leg or amount starts in. */
  get currency(): string {
    return defaultCurrency(this.#draft.legs);
  }

  change(change: Partial<TransactionDraft>): void {
    this.#draft = { ...this.#draft, ...change };
  }

  changeLeg(uid: number, change: Partial<DraftLeg>): void {
    this.change({
      legs: this.#draft.legs.map((leg) => (leg.uid === uid ? { ...leg, ...change } : leg)),
    });
  }

  addLeg(): void {
    const { legs } = this.#draft;
    this.change({ legs: [...legs, blankLeg(nextUid(legs), this.currency)] });
  }

  removeLeg(uid: number): void {
    this.change({ legs: this.#draft.legs.filter((leg) => leg.uid !== uid) });
  }

  /** Shows `draft` in the boxes already on screen. */
  replace(draft: TransactionDraft): void {
    this.#draft = carryUids(this.#draft, draft);
  }

  /** What to save, or `null` after recording why there is nothing to. */
  read(): DraftContent | null {
    const read = readDraft(this.#draft, this.settled.legs);
    if ('content' in read) return read.content;
    this.#refusal = { of: this.#draft, problem: read.problem };
    return null;
  }
}
