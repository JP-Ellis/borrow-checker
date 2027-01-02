/**
 * APCA contrast floors for the colour tokens in `web/src/styles/tokens/_colors.scss`.
 *
 * Each pair is rendered as a probe element on the QA index, read back as
 * computed colour, converted to sRGB through a 1×1 canvas (Chromium reports
 * `oklch(...)`), and scored in Node. Floors follow each token's role. A chart
 * series also has a WCAG ratio floor, because its APCA floor is the looser one in
 * the light theme.
 */
import type { Page } from '@playwright/test';
import { calcAPCA } from 'apca-w3';
import { expect, test } from '../web/support/app.js';
import { THEMES, requireRoutes, setTheme } from './routes.js';

requireRoutes();

// MARK: Floors

const SURFACES = ['--bc-bg', '--bc-surface', '--bc-surface-alt', '--bc-surface-accent'];
const TONES    = ['accent', 'good', 'bad', 'warn'];
const SYNTAX   = ['--bc-keyword', '--bc-string', '--bc-number', '--bc-type', '--bc-fn'];
const SERIES   = [1, 2, 3, 4, 5, 6].map((n) => `--bc-series-${n}`);

/** `min` is an APCA floor. `ratio` is a WCAG 2 floor that the pair must meet too. */
type Pair = { fg: string; bg: string; min: number; ratio?: number };

const PAIRS: Pair[] = [
  ...SURFACES.map((bg) => ({ fg: '--bc-ink', bg, min: 75 })),
  ...SURFACES.map((bg) => ({ fg: '--bc-ink-soft', bg, min: 60 })),
  ...SURFACES.map((bg) => ({ fg: '--bc-ink-mute', bg, min: 45 })),
  ...SURFACES.map((bg) => ({ fg: '--bc-ink-dim', bg, min: 30 })),
  ...TONES.flatMap((t) => [
    { fg: `--bc-${t}`, bg: '--bc-bg', min: 45 },
    { fg: `--bc-${t}`, bg: `--bc-${t}-soft`, min: 45 },
  ]),
  ...SYNTAX.map((fg) => ({ fg, bg: '--bc-surface-alt', min: 60 })),
  { fg: '--bc-comment', bg: '--bc-surface-alt', min: 30 },
  ...SERIES.map((fg) => ({ fg, bg: '--bc-surface', min: 30, ratio: 3 })),
];

/**
 * Pairs below their floor today, keyed `theme:fg:bg`. Each runs as
 * `test.fail`, so raising the token above the floor turns the test red until
 * its entry is removed. See #294.
 */
const KNOWN_LOW = new Set<string>([
  'dark:--bc-accent:--bc-bg',
  'dark:--bc-accent:--bc-accent-soft',
  'dark:--bc-bad:--bc-bg',
  'dark:--bc-bad:--bc-bad-soft',
  'dark:--bc-ink-mute:--bc-bg',
  'dark:--bc-ink-mute:--bc-surface',
  'dark:--bc-ink-mute:--bc-surface-alt',
  'dark:--bc-ink-mute:--bc-surface-accent',
  'dark:--bc-ink-dim:--bc-bg',
  'dark:--bc-ink-dim:--bc-surface',
  'dark:--bc-ink-dim:--bc-surface-alt',
  'dark:--bc-ink-dim:--bc-surface-accent',
  'dark:--bc-keyword:--bc-surface-alt',
  'dark:--bc-string:--bc-surface-alt',
  'dark:--bc-type:--bc-surface-alt',
  'dark:--bc-fn:--bc-surface-alt',
  'dark:--bc-comment:--bc-surface-alt',
]);

// MARK: Measurement

/** Sentinels a probe falls back to when its token is undefined. */
const FG_SENTINEL = 'rgb(1, 2, 3)';
const BG_SENTINEL = 'rgb(4, 5, 6)';

type Measured = { fg: string; bg: string } | { undefinedToken: string };

async function measure(page: Page, pairs: Pair[]): Promise<Measured[]> {
  return page.evaluate(
    ({ pairs, fgSentinel, bgSentinel }) => {
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 1;
      const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
      const toHex = (css: string): string => {
        ctx.clearRect(0, 0, 1, 1);
        ctx.fillStyle = css;
        ctx.fillRect(0, 0, 1, 1);
        const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
        return `#${[r, g, b].map((n) => n.toString(16).padStart(2, '0')).join('')}`;
      };

      return pairs.map(({ fg, bg }) => {
        const probe = document.createElement('div');
        probe.style.color = `var(${fg}, ${fgSentinel})`;
        probe.style.backgroundColor = `var(${bg}, ${bgSentinel})`;
        document.body.appendChild(probe);
        const cs = getComputedStyle(probe);
        const color = cs.color;
        const background = cs.backgroundColor;
        probe.remove();
        if (color === fgSentinel) return { undefinedToken: fg };
        if (background === bgSentinel) return { undefinedToken: bg };
        return { fg: toHex(color), bg: toHex(background) };
      });
    },
    { pairs, fgSentinel: FG_SENTINEL, bgSentinel: BG_SENTINEL },
  );
}

/** The WCAG 2 contrast ratio of two `#rrggbb` colours. */
function contrastRatio(a: string, b: string): number {
  const luminance = (hex: string): number => {
    const [r, g, b] = [1, 3, 5]
      .map((at) => Number.parseInt(hex.slice(at, at + 2), 16) / 255)
      .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const [darker, lighter] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (lighter + 0.05) / (darker + 0.05);
}

// MARK: Tests

for (const theme of THEMES) {
  test.describe(`${theme} theme`, () => {
    let results: Measured[] = [];

    test.beforeAll(async ({ browser }) => {
      const page = await browser.newPage();
      await page.goto('/__test');
      await setTheme(page, theme);
      results = await measure(page, PAIRS);
      await page.close();
    });

    PAIRS.forEach((pair, i) => {
      const key = `${theme}:${pair.fg}:${pair.bg}`;
      const floors = `Lc ${pair.min}${pair.ratio === undefined ? '' : ` and ${pair.ratio}:1`}`;
      test(`${theme}: ${pair.fg} on ${pair.bg} ≥ ${floors}`, () => {
        const r = results[i];
        // Checked before `test.fail`, so an undefined known-low token still fails.
        if ('undefinedToken' in r) {
          throw new Error(`token undefined: ${r.undefinedToken}`);
        }
        test.fail(KNOWN_LOW.has(key), 'below floor today; see KNOWN_LOW');
        const lc = Math.abs(calcAPCA(r.fg, r.bg));
        expect(lc, `${key} measured Lc ${lc.toFixed(1)} (${r.fg} on ${r.bg})`).toBeGreaterThanOrEqual(pair.min);
        if (pair.ratio !== undefined) {
          const ratio = contrastRatio(r.fg, r.bg);
          expect(ratio, `${key} measured ${ratio.toFixed(2)}:1`).toBeGreaterThanOrEqual(pair.ratio);
        }
      });
    });
  });
}
