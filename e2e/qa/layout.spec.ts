/**
 * Structural layout checks on every discovered QA route, at a phone and a
 * desktop width in both themes. No screenshots: each test fails with the
 * offending element and its sizes.
 */
import { expect, test } from '../web/support/app.js';
import { collectLayoutFindings, type Check } from './layout-probe.js';
import { ROUTES, THEMES, requireRoutes, setTheme } from './routes.js';

requireRoutes();

const WIDTHS = [375, 1440] as const;
const HEIGHT = 900;

/** The app starts slowly when every worker loads it at once. */
const START_MS = 20_000;

/**
 * Console errors expected per route: the colour page imports APCA from a CDN
 * for its badges, and every test aborts that request.
 */
const ALLOWED_CONSOLE: Record<string, readonly RegExp[]> = {
  '/__test/fundamentals/colour': [/esm\.sh/],
};

/**
 * Exemptions keyed by route, or by `route@width` for one width, each with its
 * reason. A real bug is fixed, or filed and named here. An entry whose check
 * no longer fires fails the test, so a fix removes its exemption.
 */
const SKIP: Record<string, Partial<Record<Check, string>>> = {};

for (const route of ROUTES) {
  for (const width of WIDTHS) {
    for (const theme of THEMES) {
      test(`${route.replace(/^\/__test\/?/, '') || 'index'} @${width} ${theme}`, async ({ page }) => {
        const errors: string[] = [];
        page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`));
        page.on('console', (m) => {
          const text = `${m.text()} ${m.location().url}`;
          const allowed = (ALLOWED_CONSOLE[route] ?? []).some((r) => r.test(text));
          if (m.type() === 'error' && !allowed) {
            errors.push(`console.error: ${m.text()}`);
          }
        });

        // A slow CDN response would hold off `networkidle` past the test timeout.
        await page.route('https://esm.sh/**', (r) => r.abort());
        await page.setViewportSize({ width, height: HEIGHT });
        await page.goto(route);
        await expect(page.locator('nav[aria-label="QA navigation"]')).toBeVisible({ timeout: START_MS });
        await expect(page.locator('.not-found')).toHaveCount(0);
        // Lets a fetch made on mount resolve, so an error it causes is captured.
        await page.waitForLoadState('networkidle');
        await setTheme(page, theme);

        const skip = { ...SKIP[route], ...SKIP[`${route}@${width}`] };
        const all = await page.evaluate(collectLayoutFindings);
        const findings = all.filter((f) => !(f.check in skip));
        const stale = Object.keys(skip).filter((check) => !all.some((f) => f.check === check));

        expect.soft(errors, 'render errors').toEqual([]);
        expect.soft(findings.map((f) => `${f.check} at ${f.where}: ${f.detail}`), 'layout findings').toEqual([]);
        expect(stale, 'SKIP entries whose check no longer fires; remove them').toEqual([]);
      });
    }
  }
}
