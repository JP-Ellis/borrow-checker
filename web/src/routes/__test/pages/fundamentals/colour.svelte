<script module lang="ts">
type Token = readonly [name: string, property: string];

const INKS: readonly Token[] = [
  ['ink', '--bc-ink'],
  ['ink-soft', '--bc-ink-soft'],
  ['ink-mute', '--bc-ink-mute'],
  ['ink-dim', '--bc-ink-dim'],
];

const BG: Token = ['bg', '--bc-bg'];
const SURFACE: Token = ['surface', '--bc-surface'];
const SURFACE_ALT: Token = ['surface-alt', '--bc-surface-alt'];
const SURFACE_ACCENT: Token = ['surface-accent', '--bc-surface-accent'];
const SURFACES = [BG, SURFACE, SURFACE_ALT, SURFACE_ACCENT];
const NESTS = [SURFACES, [BG, SURFACE_ALT, SURFACE, SURFACE_ACCENT]];

const BORDERS = [
  ['border', '1px solid var(--bc-border)'],
  ['border-strong', '1px solid var(--bc-border-strong)'],
  ['border-strong (2px)', '2px solid var(--bc-border-strong)'],
] as const;

const TONES = [
  ['accent', 'allocate · import · primary CTA'],
  ['good', 'reconciled · cleared · +delta'],
  ['bad', 'overspent · error · −delta'],
  ['warn', 'pending · unallocated · attention'],
] as const;

const SYNTAX = ['keyword', 'string', 'number', 'type', 'fn', 'comment'];

// MARK: Contrast scores

const CDN = 'https://esm.sh/';

/** Loads what turns a computed colour pair into an APCA lightness contrast. */
async function loadScorer(): Promise<(ink: string, surface: string) => number> {
  const [{ calcAPCA }, { colorParsley }, { parse, formatHex }] = await Promise.all(
    ['apca-w3', 'colorparsley', 'culori'].map((name) => import(/* @vite-ignore */ CDN + name)),
  );
  const rgb = (css: string) => colorParsley(formatHex(parse(css)));
  return (ink, surface) => Math.round(Math.abs(calcAPCA(rgb(ink), rgb(surface))));
}

function scoreTone(score: number): 'good' | 'warn' | 'bad' {
  if (score >= 60) return 'good';
  return score >= 30 ? 'warn' : 'bad';
}
</script>

<script lang="ts">
import type { Attachment } from 'svelte/attachments';

/** One per contrast cell in document order; empty until the scorer loads. */
let scores = $state.raw<readonly number[]>([]);

/** Scores each cell from its computed colours, now and on a change of theme. */
const scored: Attachment<HTMLElement> = (matrix) => {
  let score: ((ink: string, surface: string) => number) | undefined;
  const update = async () => {
    if (score === undefined) return;
    // Under reduced motion every colour change is a brief transition.
    const fading = matrix.getAnimations({ subtree: true });
    await Promise.allSettled(fading.map((animation) => animation.finished));
    const cells = [...matrix.querySelectorAll('.cell')].map((cell) => getComputedStyle(cell));
    scores = cells.map(({ color, backgroundColor }) => score?.(color, backgroundColor) ?? 0);
  };
  const themes = new MutationObserver(() => void update());
  themes.observe(document.documentElement, { attributeFilter: ['data-theme'] });
  loadScorer().then(
    (loaded) => {
      score = loaded;
      void update();
    },
    // Offline, the badges keep their dashes.
    () => {},
  );
  return () => themes.disconnect();
};
</script>

{#snippet nest([layer, ...inner]: readonly Token[])}
  {#if layer}
    <div class="nest" style:background={`var(${layer[1]})`}>
      <div class="nest_name">{layer[0]}</div>
      {#if inner.length > 0}
        {@render nest(inner)}
      {:else}
        <div class="nest_text">Smart Access · $487,320.42</div>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet badge(score: number | undefined)}
  <span class={['badge', score !== undefined && scoreTone(score)]}>Lc {score ?? '--'}</span>
{/snippet}

<div class="showcase">
  <section>
    <p>Ink scale — text on bc-bg</p>
    <div class="panel inks">
      {#each INKS as [name, property] (name)}
        <div class="ink">
          <span class="ink_name">{name}</span>
          <span class="ink_sans" style:color={`var(${property})`}
            >Smart Access · $487,320.42 · imported 2m ago</span
          >
          <span class="ink_mono" style:color={`var(${property})`}>fn cashflow() → +$2,253</span>
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Surface scale — ink on each surface</p>
    <div class="surfaces">
      {#each SURFACES as [name, property] (name)}
        <div class="surface" style:background={`var(${property})`}>
          <div class="surface_body">
            <div class="surface_title">Smart Access</div>
            <div class="surface_amount">$487,320.42</div>
          </div>
          <div class="surface_name">{name}</div>
        </div>
      {/each}
    </div>
    <div class="borders">
      {#each BORDERS as [name, border] (name)}
        <div class="border">
          <div class="line" style:border-bottom={border}></div>
          <span>{name}</span>
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Surface nesting — concentric elevation</p>
    <div class="nests">
      {#each NESTS as layers, i (i)}
        <div>
          <div class="nests_label">{layers.map(([name]) => name).join(' → ')}</div>
          {@render nest(layers)}
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Semantic tones — with soft background tint</p>
    <div class="tones">
      {#each TONES as [name, note] (name)}
        <div
          class="panel scroll"
          style:--tone={`var(--bc-${name})`}
          style:--soft={`var(--bc-${name}-soft)`}
        >
          <div class="tone_bar"></div>
          <div class="tone_body">
            <div class="tone_head">
              <span class="tone_name">{name}</span>
              <span class="tone_soft">soft</span>
            </div>
            <div class="tone_note">{note}</div>
          </div>
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Syntax palette — metadata, code, and console chrome</p>
    <div class="panel scroll">
      <div class="syntax">
        {#each SYNTAX as name (name)}
          <div class="syntax_token">
            <div class="syntax_sample" style:color={`var(--bc-${name})`}>Aa</div>
            <div class="syntax_name">{name}</div>
          </div>
        {/each}
      </div>

      <div class="code">
        <div>
          <span class="accent">&gt;</span> <span class="keyword">find</span>
          <span class="string">"coles"</span> <span class="dim">--last</span>
          <span class="number">30d</span> <span class="dim">--in</span>
          <span class="type">Groceries</span>
        </div>
        <div class="comment">// 14 matches · sum −$1,284.55</div>
        <div>
          <span class="fn">autocat</span><span class="dim">(tx_4421) →</span>
          <span class="type">Groceries:Coles</span>
        </div>
        <div class="gap">
          <span class="keyword">budget</span> <span class="fn">allocate</span>
          <span class="string">"Savings:Japan 2026"</span> <span class="dim">--amount</span>
          <span class="number">500</span>
        </div>
      </div>
    </div>
  </section>

  <section>
    <p>Contrast matrix — ink tier × surface tier</p>
    <div class="panel matrix" {@attach scored}>
      <div class="matrix_row matrix_head">
        <div></div>
        {#each SURFACES as [name] (name)}
          <div class="matrix_surface">{name}</div>
        {/each}
      </div>
      {#each INKS as [ink, inkProperty], row (ink)}
        <div class="matrix_row">
          <div class="matrix_ink">{ink}</div>
          {#each SURFACES as [surface, surfaceProperty], column (surface)}
            <div
              class="cell"
              style:color={`var(${inkProperty})`}
              style:background={`var(${surfaceProperty})`}
            >
              <div class="cell_sans">
                {@render badge(scores[row * SURFACES.length + column])}
                Smart Access
              </div>
              <div class="cell_mono">$487,320 · 0123</div>
              <div class="cell_caption">caption · eyebrow</div>
            </div>
          {/each}
        </div>
      {/each}
    </div>
    <p class="matrix_note">
      Each cell renders at three sizes (sans 13px body, mono 10.5px data, mono 9.5px caption).
      Toggle dark/light via the shell toggle to verify both themes.
    </p>
  </section>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 48px;
  padding: 24px;
  max-width: 960px;
}

p {
  font-size: 11px;
  color: var(--bc-ink-mute);
  margin-bottom: 16px;
}

.panel {
  border: 1px solid var(--bc-border);
  border-radius: 4px;
}

.scroll { overflow-x: auto; }

/* MARK: Inks */
.inks {
  overflow-x: auto;
  background: var(--bc-bg);
}

.ink {
  display: flex;
  align-items: baseline;
  gap: 16px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--bc-border);
}

.ink_name {
  font-family: var(--bc-font-mono);
  font-size: 10.5px;
  color: var(--bc-ink-mute);
  width: 72px;
  flex-shrink: 0;
}

.ink_sans {
  font-family: var(--bc-font-sans);
  font-size: 15px;
  flex: 1;
}

.ink_mono {
  font-family: var(--bc-font-mono);
  font-size: 11px;
}

/* MARK: Surfaces */
.surfaces {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
}

.surface {
  flex: 1;
  min-width: 120px;
  border: 1px solid var(--bc-border);
  border-radius: 4px;
  overflow: hidden;
}

.surface_body { padding: 14px 12px; }

.surface_title {
  font-family: var(--bc-font-sans);
  font-size: 13px;
  color: var(--bc-ink);
  margin-bottom: 2px;
}

.surface_amount {
  font-family: var(--bc-font-mono);
  font-size: 11px;
  color: var(--bc-ink-soft);
}

.surface_name {
  padding: 6px 12px;
  border-top: 1px solid var(--bc-border);
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-mute);
}

.borders {
  margin-top: 10px;
  display: flex;
  flex-wrap: wrap;
  gap: 20px;
}

.border {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-mute);
}

.line {
  width: 80px;
  height: 0;
}

/* MARK: Nesting */
.nests {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}

.nests_label {
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-mute);
  margin-bottom: 8px;
}

.nest {
  border: 1px solid var(--bc-border);
  border-radius: 4px;
  padding: 10px;
}

.nest_name {
  font-family: var(--bc-font-mono);
  font-size: 9.5px;
  color: var(--bc-ink-dim);
  margin-bottom: 8px;
}

.nest_text {
  font-family: var(--bc-font-sans);
  font-size: 12px;
  color: var(--bc-ink-soft);
}

/* MARK: Tones */
.tones {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
  gap: 10px;
}

.tone_bar {
  height: 6px;
  background: var(--tone);
}

.tone_body { padding: 12px 14px; }

.tone_head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.tone_name {
  font-family: var(--bc-font-mono);
  font-size: 12px;
  font-weight: 600;
  color: var(--tone);
}

.tone_soft {
  font-family: var(--bc-font-mono);
  font-size: 9.5px;
  padding: 1px 6px;
  border-radius: 99px;
  background: var(--soft);
  color: var(--tone);
}

.tone_note {
  font-family: var(--bc-font-sans);
  font-size: 11.5px;
  color: var(--bc-ink-mute);
}

/* MARK: Syntax */
.syntax {
  display: flex;
  border-bottom: 1px solid var(--bc-border);
}

.syntax_token {
  flex: 1;
  padding: 10px 12px;
  border-right: 1px solid var(--bc-border);
  font-family: var(--bc-font-mono);
}

.syntax_sample {
  font-size: 18px;
  font-weight: 600;
  margin-bottom: 4px;
}

.syntax_name {
  font-size: 9.5px;
  color: var(--bc-ink-mute);
}

.code {
  padding: 16px;
  background: var(--bc-surface-alt);
  font-family: var(--bc-font-mono);
  font-size: 12.5px;
  line-height: 1.9;
}

.gap { margin-top: 6px; }

.accent { color: var(--bc-accent); }
.dim { color: var(--bc-ink-dim); }
.keyword { color: var(--bc-keyword); }
.string { color: var(--bc-string); }
.number { color: var(--bc-number); }
.type { color: var(--bc-type); }
.fn { color: var(--bc-fn); }
.comment { color: var(--bc-comment); }

/* MARK: Contrast matrix */
.matrix { overflow-x: auto; }

.matrix_row {
  display: grid;
  grid-template-columns: 80px repeat(4, 1fr);
  border-bottom: 1px solid var(--bc-border);
}

.matrix_head { background: var(--bc-surface); }

.matrix_surface,
.matrix_ink {
  font-family: var(--bc-font-mono);
  font-size: 9.5px;
  color: var(--bc-ink-mute);
  letter-spacing: 0.06em;
  text-transform: uppercase;
}

.matrix_surface {
  padding: 8px 10px;
  border-left: 1px solid var(--bc-border);
}

.matrix_ink {
  padding: 10px;
  display: flex;
  align-items: center;
  background: var(--bc-surface);
  border-right: 1px solid var(--bc-border);
}

.cell {
  padding: 10px 12px;
  border-left: 1px solid var(--bc-border);
}

.cell_sans {
  font-family: var(--bc-font-sans);
  font-size: 13px;
  margin-bottom: 2px;
}

.cell_mono {
  font-family: var(--bc-font-mono);
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  clear: both;
}

.cell_caption {
  font-family: var(--bc-font-mono);
  font-size: 9.5px;
  margin-top: 2px;
}

.badge {
  float: right;
  font-family: var(--bc-font-mono);
  font-size: 9px;
  color: var(--bc-ink-mute);
  background: var(--bc-surface-alt);
  padding: 0 4px;
  border-radius: 99px;

  &.good {
    color: var(--bc-good);
    background: var(--bc-good-soft);
  }

  &.warn {
    color: var(--bc-warn);
    background: var(--bc-warn-soft);
  }

  &.bad {
    color: var(--bc-bad);
    background: var(--bc-bad-soft);
  }
}

.matrix_note {
  margin: 10px 0 0;
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-dim);
}
</style>
