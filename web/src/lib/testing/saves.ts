/** A server that stores what the transaction editor sends it, for tests. */
import type { EditTransaction, Transaction } from '#lib/api/generated/contract.ts';

export class SaveServer {
  /** The message of each warning that the next saves raise. */
  warnings: readonly string[] = [];
  /** Keeps the answer to an edit back until it resolves. */
  hold: Promise<void> | undefined;
  readonly #stored: Map<string, Transaction>;

  constructor(transactions: readonly Transaction[]) {
    this.#stored = new Map(transactions.map((transaction) => [transaction.id, transaction]));
  }

  /** Answers a command in place of `fetch`. A save changes the description only. */
  readonly fetch = async (url: string, init: RequestInit): Promise<Response> => {
    const args = JSON.parse(init.body as string);
    switch (url.replace('/rpc/', '')) {
      case 'edit_transaction': {
        const messages = this.warnings;
        await this.hold;
        this.#store(args.tx);
        return Response.json({ value: null, warnings: messages.map(warning) });
      }
      case 'get_transaction':
        return Response.json({ value: this.#stored.get(args.id), warnings: [] });
      default:
        return Response.json({ value: [], warnings: [] });
    }
  };

  #store({ id, description }: EditTransaction): void {
    const before = this.#stored.get(id);
    if (before !== undefined) this.#stored.set(id, { ...before, description });
  }
}

function warning(message: string) {
  return { kind: 'posting_after_account_closed', account_id: null, message, amounts: [] };
}
