/** How a report's cells and tones read as text. */
import type { CommodityInfo, ReportCell, ReportTone } from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import { formatAmount, percentText } from '#lib/wasm.ts';

/** The text of `cell`. A negative amount has its sign, and a positive one has none. */
export function cellText(cell: ReportCell, currencies: readonly CommodityInfo[]): string {
  if (cell === 'empty') return '';
  if ('text' in cell) return cell.text;
  if ('amount' in cell) {
    const meta = displayMetaFor(cell.amount.currency_code, currencies);
    return formatAmount(cell.amount, meta, 'magnitude');
  }
  if ('number' in cell) return cell.number;
  if ('percent' in cell) return percentText(cell.percent);
  if ('date' in cell) return cell.date;
  if ('account' in cell) return cell.account;
  return cell.tag;
}

/** Whether `cell` holds a figure, which lines up on its last digit. */
export function cellIsNumeric(cell: ReportCell): boolean {
  return cell !== 'empty' && ('amount' in cell || 'number' in cell || 'percent' in cell);
}

/** Whether `tone` shows a `!` beside its colour. */
export function needsAttention(tone: ReportTone): boolean {
  return tone === 'warn' || tone === 'bad';
}
