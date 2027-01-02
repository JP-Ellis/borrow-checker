/** Report documents for tests and QA pages. */
import type {
  IsoDate,
  ReportCell,
  ReportDefinitionInfo,
  ReportDocument,
  ReportGroup,
  ReportInfo,
  ReportItem,
  ReportRow,
  ReportTone,
  ReportTransactionGroups,
  Transaction,
} from '#lib/api/generated/contract.ts';
import { amount } from './accounts.ts';
import { leg, registerRow } from './register.ts';

// MARK: Cells

export function amountCell(value: string, code?: string): ReportCell {
  return { amount: amount(value, code) };
}

export function textCell(text: string): ReportCell {
  return { text };
}

// MARK: The statement

const CARD = 'Liabilities :: Card';
const ENVELOPES = 'Assets :: Bank :: Offset';
const UNDATED = 'no usable processed date, placed by transaction date';

/** A transaction whose legs are numbered after it, such as `wax_0`. */
function transaction(
  id: string,
  fields: Partial<Transaction>,
  legs: readonly (readonly [account: string, value: string])[],
): Transaction {
  const postings = legs.map(([account, value], i) => ({
    ...leg(account, value),
    id: `${id}_${i}`,
  }));
  return registerRow({ id, ...fields, postings }).transaction;
}

function processed(date: IsoDate): Transaction['metadata'] {
  return [{ key: 'processed', value: { date }, mismatched: false }];
}

function tagged(path: string): Transaction['tags'] {
  return [{ id: `tag-${path}`, path }];
}

/** A card purchase, counted by its card leg. */
function purchase(
  id: string,
  value: string,
  category: string,
  fields: Partial<Transaction>,
): ReportItem {
  return {
    transaction: transaction(id, fields, [
      [CARD, `-${value}`],
      [`Expenses :: ${category}`, value],
    ]),
    postings: [`${id}_0`],
    amount: amount(value),
    note: null,
  };
}

function owner(label: string, total: string, items: ReportItem[]): ReportGroup {
  return { key: label, label, total: amount(total), items };
}

function splitRow(
  label: string,
  purchases: string,
  [expected, recorded, difference]: readonly [string, string, string],
  tone: ReportTone,
  target: string | null,
): ReportRow {
  return {
    cells: [
      textCell(label),
      { number: amount(purchases).value },
      amountCell(expected),
      amountCell(recorded),
      amountCell(difference),
    ],
    tone,
    target,
  };
}

/**
 * What the `statement-split` plugin returns for a statement whose payment drew
 * 10.00 too little from Sam and 10.00 too much from Joint.
 */
export function statementDocument(): ReportDocument {
  const cinema: ReportItem = {
    ...purchase('cinema', '60.00', 'Leisure', { date: '2026-12-08', description: 'Cinema' }),
    note: 'no usable processed date',
  };
  const payment = transaction(
    'payment',
    {
      date: '2026-12-29',
      description: 'Card payment',
      metadata: processed('2026-12-29'),
    },
    [
      [CARD, '475.00'],
      [`${ENVELOPES} :: Alex`, '-55.00'],
      [`${ENVELOPES} :: Sam`, '-50.00'],
      [`${ENVELOPES} :: Joint`, '-370.00'],
    ],
  );

  return {
    title: 'Card split: statement 16 Nov to 15 Dec',
    subtitle: 'Paid 29 Dec',
    sections: [
      {
        title: null,
        collapsed: false,
        blocks: [
          {
            stats: [
              { label: 'Expected', value: amountCell('475.00'), tone: 'neutral' },
              { label: 'Recorded', value: amountCell('475.00'), tone: 'neutral' },
              { label: 'Difference', value: amountCell('0.00'), tone: 'neutral' },
            ],
          },
          {
            chart: {
              title: null,
              kind: 'split_bar',
              series: [
                {
                  label: 'Expected',
                  points: [
                    { x: textCell('Alex'), y: amount('55.00').value },
                    { x: textCell('Sam'), y: amount('60.00').value },
                    { x: textCell('Joint'), y: amount('360.00').value },
                  ],
                },
              ],
              unit: 'AUD',
            },
          },
          {
            table: {
              title: null,
              columns: [
                { label: 'Owner', align: 'start' },
                { label: 'Purchases', align: 'end' },
                { label: 'Expected', align: 'end' },
                { label: 'Recorded', align: 'end' },
                { label: 'Difference', align: 'end' },
              ],
              rows: [
                splitRow('Alex', '2', ['55.00', '55.00', '0.00'], 'neutral', 'Alex'),
                splitRow('Sam', '1', ['60.00', '50.00', '-10.00'], 'bad', 'Sam'),
                splitRow('Joint', '3', ['360.00', '370.00', '10.00'], 'bad', 'Joint'),
              ],
              footer: splitRow('Total', '6', ['475.00', '475.00', '0.00'], 'neutral', null),
            },
          },
        ],
      },
      {
        title: 'Purchases',
        collapsed: false,
        blocks: [
          {
            transactions: {
              title: null,
              groups: [
                owner('Alex', '55.00', [
                  purchase('haircut', '30.00', 'Leisure', {
                    date: '2026-12-02',
                    description: 'Haircut',
                    metadata: processed('2026-12-03'),
                    tags: tagged('alex'),
                  }),
                  purchase('cinema_alex', '25.00', 'Leisure', {
                    date: '2026-12-08',
                    description: 'Cinema for Alex',
                    metadata: processed('2026-12-09'),
                    tags: tagged('alex'),
                  }),
                ]),
                owner('Sam', '60.00', [
                  purchase('wax', '60.00', 'Leisure', {
                    date: '2026-12-04',
                    description: 'Wax',
                    metadata: processed('2026-12-05'),
                    tags: tagged('sam'),
                  }),
                ]),
                owner('Joint', '360.00', [
                  purchase('groceries', '200.00', 'Food', {
                    date: '2026-12-04',
                    description: 'Groceries',
                    metadata: processed('2026-12-06'),
                  }),
                  purchase('restaurant', '100.00', 'Food', {
                    date: '2026-12-05',
                    description: 'Restaurant',
                    metadata: processed('2026-12-07'),
                  }),
                  cinema,
                ]),
              ],
            },
          },
        ],
      },
      {
        title: 'Payment',
        collapsed: true,
        blocks: [
          {
            transactions: {
              title: null,
              groups: [
                {
                  key: 'report:Payment',
                  label: 'Payment',
                  total: amount('475.00'),
                  items: [{ transaction: payment, postings: [], amount: null, note: null }],
                },
              ],
            },
          },
        ],
      },
      {
        title: 'Needs attention',
        collapsed: false,
        blocks: [
          { note: { text: `${UNDATED}: 1`, tone: 'warn' } },
          {
            transactions: {
              title: null,
              groups: [
                {
                  key: `report:${UNDATED}`,
                  label: UNDATED,
                  total: null,
                  items: [{ ...cinema, postings: [], note: null }],
                },
              ],
            },
          },
        ],
      },
    ],
    warnings: [`${UNDATED}: 1`],
  };
}

/** The transaction blocks of that statement: its purchases, its payment and what needs attention. */
export function transactionBlocks(): ReportTransactionGroups[] {
  return statementDocument()
    .sections.flatMap(({ blocks }) => blocks)
    .flatMap((block) => ('transactions' in block ? [block.transactions] : []));
}

// MARK: Definitions

/** A saved report of the `statement-split` plugin. */
export function definition(
  name: string,
  fields: Partial<ReportDefinitionInfo> = {},
): ReportDefinitionInfo {
  return {
    id: `report_${name}`,
    name,
    reporter: 'statement-split',
    installed: true,
    created_at: '2026-12-16T09:00:00Z',
    ...fields,
  };
}

/** What that plugin says of itself on a card with two statements. */
export function statementInfo(): ReportInfo {
  return {
    title: 'Card split',
    description: "Each owner's share of a card statement, against the payment",
    params: [
      {
        key: 'statement',
        label: 'Statement',
        required: false,
        kind: {
          choice: [
            { value: 'overview', label: 'Every statement' },
            { value: '2026-12', label: '16 Nov to 15 Dec' },
            { value: '2026-11', label: '16 Oct to 15 Nov' },
          ],
        },
        default: { choice: '2026-12' },
      },
    ],
  };
}
