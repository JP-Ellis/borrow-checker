/** What the General section writes. */

const MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

/** The first day of the financial year, such as `1st July`. */
export function financialYearStart(month: number, day: number): string {
  return `${day}${ordinalSuffix(day)} ${MONTHS[month - 1] ?? 'Unknown'}`;
}

/** The suffix of a day from 1 to 28, the days a financial year can start on. */
function ordinalSuffix(day: number): string {
  switch (day) {
    case 1:
    case 21:
      return 'st';
    case 2:
    case 22:
      return 'nd';
    case 3:
    case 23:
      return 'rd';
    default:
      return 'th';
  }
}

/** The last segment of `path`. */
export function fileName(path: string): string {
  return path.split(/[/\\]/).at(-1) ?? path;
}
