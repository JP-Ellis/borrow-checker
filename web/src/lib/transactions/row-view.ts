/** What a collapsed transaction row shows, apart from its amounts. */
import type { IsoDate, Posting, Transaction } from '#lib/api/generated/contract.ts';
import { firstText } from '#lib/components/meta-rows.ts';
import { categoryLabel } from './category.ts';

export interface RowView {
  /** The payee, else the description, else a dash. */
  name: string;
  /** Whether the description stands in for a missing payee. */
  unnamed: boolean;
  /** The avatar's letter. */
  initial: string;
  category: string;
  /** Tag paths. */
  tags: string[];
  /** The number of postings, when there are more than two. */
  split: number | null;
}

/** `isFocal` picks the view's own postings, which the category leaves out. */
export function rowView(
  { description, metadata, postings, tags }: Transaction,
  isFocal: (posting: Posting) => boolean,
): RowView {
  // An entry that needs repair still reads as typed.
  const payee = firstText(metadata, 'payee') || null;
  return {
    name: payee ?? (description || '—'),
    unnamed: payee === null && description !== '',
    initial: /[a-z]/i.exec(payee ?? description)?.[0].toUpperCase() ?? '?',
    category: categoryLabel(
      postings.filter((posting) => !isFocal(posting)).map(({ account }) => account.name),
    ),
    tags: tags.map(({ path }) => path),
    split: postings.length > 2 ? postings.length : null,
  };
}

/** `date`, without the year when the view around it shows only `year`. */
export function dateText(date: IsoDate, year: string | null): string {
  return year !== null && date.startsWith(`${year}-`) ? date.slice(year.length + 1) : date;
}
