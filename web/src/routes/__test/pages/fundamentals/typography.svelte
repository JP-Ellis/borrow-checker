<script lang="ts">
const SCALE = [
  ['--bc-text-page-title', '24–36px', 'page title'],
  ['--bc-text-section', '16–22px', 'section heading'],
  ['--bc-text-label', '12–14px', 'label / ui text'],
  ['--bc-text-body', '12–14px', 'body copy'],
  ['--bc-text-data', '10.5–12px', 'data / tabular'],
  ['--bc-text-caption', '9.5–11px', 'caption / footnote'],
  ['--bc-text-eyebrow', '9–10.5px', 'eyebrow / tag'],
] as const;

const FAMILIES = [
  {
    title: 'Fira Code — bc-font-mono',
    family: 'mono',
    weights: [
      ['400', 'regular', 'fn cashflow(acct: &Account) → Result<Delta>'],
      ['500', 'medium', '$487,320.42  +$2,253.00  −$1,284.55'],
      ['600', 'semibold', 'CLEARED  PENDING  ERROR  0123456789'],
    ],
  },
  {
    title: 'Inter Tight — bc-font-sans',
    family: 'sans',
    weights: [
      ['400', 'regular', 'Smart Access · savings buffer for irregular income'],
      ['500', 'medium', 'Reconciled · imported 2 minutes ago · 14 matches'],
      ['600', 'semibold', 'Smart Access  Everyday  Joint  Savings:Japan 2026'],
      ['700', 'bold', 'Net Worth  +$47,234  −$1,284  Allocated'],
    ],
  },
] as const;

const HEADINGS = ['Net Worth', 'Cash Flow', 'Spending by Category', 'Savings Progress'];

const TILES = [
  ['Net Worth', '+$47,234.18', 'good'],
  ['Unallocated', '$3,420.00', 'warn'],
  ['Overspent', '−$284.55', 'bad'],
  ['Cleared Today', '$1,128.00', 'ink'],
] as const;

const MATCHES = [
  ['2026-05-09', 'Coles', '−$184.30', 'soft'],
  ['2026-05-04', 'Coles Express', '−$47.20', 'soft'],
  ['2026-04-28', 'COLES 3148', '−$212.05', 'dim'],
] as const;

const ACCOUNTS = [
  ['Smart Access', '$12,847.33', '$9,200.00', '$3,647.33', 'good'],
  ['Everyday', '$2,430.18', '$2,100.00', '$330.18', 'good'],
  ['Joint', '$5,021.44', '$5,800.00', '−$778.56', 'bad'],
  ['Savings · Japan 2026', '$4,800.00', '$4,800.00', '$0.00', 'soft'],
] as const;
</script>

<div class="showcase">
  <section>
    <p class="caption">Type scale — fluid ramp (sans body · mono data)</p>
    <div class="panel scale">
      <div class="scale_row scale_head">
        <span>token</span>
        <span>range</span>
        <span>sans</span>
        <span>mono</span>
      </div>
      {#each SCALE as [token, range, role] (token)}
        <div class="scale_row">
          <span class="scale_token">{token}</span>
          <span class="scale_range">{range}</span>
          <span class="scale_sans" style:font-size={`var(${token})`}>Smart Access</span>
          <span class="scale_mono" style:font-size={`var(${token})`}>$487,320.42</span>
        </div>
        <div class="scale_role"><span>{role}</span></div>
      {/each}
    </div>
  </section>

  <section>
    <p class="caption">Font families — weight specimens</p>
    <div class="families">
      {#each FAMILIES as { title, family, weights } (family)}
        <div class="panel scroll">
          <div class="family_head"><span>{title}</span></div>
          {#each weights as [weight, name, specimen] (weight)}
            <div class="weight">
              <div class="weight_name">{weight} {name}</div>
              <div class={family} style:font-weight={weight}>{specimen}</div>
            </div>
          {/each}
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p class="caption">Document flow — heading and body rhythm</p>
    <div class="stack">
      <div class="panel card">
        <div class="eyebrow">Full hierarchy</div>
        <h1>Accounts Overview</h1>
        <h2>Transaction History</h2>
        <p class="lead">Smart Access · BSB 000-000 · ****0000</p>
        <p class="body spaced">
          Your spending buffer sits $1,284 below the recommended six-week runway. The shortfall is
          driven by three irregular grocery runs and an unallocated transfer from Joint that has not
          been matched to a category.
        </p>
        <p class="footnote">
          Last imported 2 minutes ago · 847 transactions · reconciled through 11 May 2026
        </p>
      </div>

      <div class="panel card">
        <div class="eyebrow">Section → body → caption</div>
        <h2>Unallocated This Month</h2>
        <p class="body">
          You have $3,420 in income that has not been assigned to a category. Borrow Checker holds
          it in a holding buffer until you decide how to allocate it.
        </p>
        <p class="footnote section_end">3 transactions contributing · oldest 4 May 2026</p>
        <h2>Savings Goals</h2>
        <p class="body">
          Japan 2026 is on track: you've saved $4,800 of the $6,000 target with eight weeks
          remaining. Emergency fund is overfunded by $340.
        </p>
        <p class="footnote">2 active goals · updated automatically on import</p>
      </div>

      <div class="panel card">
        <div class="eyebrow">Consecutive section headings</div>
        {#each HEADINGS as heading (heading)}
          <div class="heading">
            <h2>{heading}</h2>
            <span>→</span>
          </div>
        {/each}
      </div>

      <div class="panel card">
        <div class="eyebrow tiles_eyebrow">Eyebrow + value — KPI tiles</div>
        <div class="tiles">
          {#each TILES as [label, value, tone] (label)}
            <div>
              <div class="tile_label">{label}</div>
              <div class={['tile_value', tone]}>{value}</div>
            </div>
          {/each}
        </div>
      </div>
    </div>
  </section>

  <section>
    <p class="caption">Mono specimens — CLI, data table, config</p>
    <div class="stack">
      <div class="panel scroll">
        <div class="specimen_head"><span>CLI — command and output</span></div>
        <div class="code">
          <div>
            <span class="accent">›</span> <span class="keyword">find</span>
            <span class="string">"coles"</span> <span class="dim">--last</span>
            <span class="number">30d</span> <span class="dim">--in</span>
            <span class="type">Groceries</span> <span class="dim">--show-uncleared</span>
          </div>
          <div class="comment">// 14 matches · sum −$1,284.55 · 2 uncleared</div>
          {#each MATCHES as [date, payee, amount, ink] (date)}
            <div class="match">
              <span class={['tabular', ink]}>{date}</span>
              <span class={ink}>{payee}</span>
              <span class="tabular right bad">{amount}</span>
              <span class="type">Groceries:Coles</span>
            </div>
          {/each}
          <div class="after_matches">
            <span class="fn">autocat</span><span class="dim">(tx_4421) →</span>
            <span class="type">Groceries:Coles</span>
            <span class="comment">// confidence 0.94</span>
          </div>
          <div>
            <span class="keyword">budget</span> <span class="fn">allocate</span>
            <span class="string">"Savings:Japan 2026"</span> <span class="dim">--amount</span>
            <span class="number">500</span>
          </div>
        </div>
      </div>

      <div class="panel scroll">
        <div class="specimen_head"><span>Data table — tabular-nums alignment</span></div>
        <div class="table">
          <div class="table_row table_head">
            <span>Account</span>
            <span>Balance</span>
            <span>Allocated</span>
            <span>Available</span>
          </div>
          {#each ACCOUNTS as [name, balance, allocated, available, tone] (name)}
            <div class="table_row">
              <span class="ink">{name}</span>
              <span>{balance}</span>
              <span>{allocated}</span>
              <span class={tone}>{available}</span>
            </div>
          {/each}
          <div class="table_row table_total">
            <span>Total</span>
            <span>$25,098.95</span>
            <span>$21,900.00</span>
            <span class="good">$3,198.95</span>
          </div>
        </div>
      </div>

      <div class="panel scroll">
        <div class="specimen_head"><span>TOML config — syntax specimen</span></div>
        <div class="code">
          <div class="comment"># borrow-checker config · v0.4</div>
          <div class="table_name"><span class="keyword">[accounts.smart_access]</span></div>
          <div class="entry">
            <span class="fn">name</span> <span class="dim">=</span>
            <span class="string">"Smart Access"</span>
          </div>
          <div class="entry">
            <span class="fn">institution</span> <span class="dim">=</span>
            <span class="string">"Example Bank"</span>
          </div>
          <div class="entry">
            <span class="fn">currency</span> <span class="dim">=</span>
            <span class="string">"AUD"</span>
          </div>
          <div class="entry">
            <span class="fn">opening_balance</span> <span class="dim">=</span>
            <span class="number">10_000.00</span>
          </div>
          <div class="table_name"><span class="keyword">[budget.categories]</span></div>
          <div class="entry">
            <span class="fn">"Savings:Japan 2026"</span> <span class="dim">=</span>
            <span class="type">{'{'} target =</span>
            <span class="number">6_000.00</span>, due =
            <span class="string">"2026-10-01"</span><span class="type">{'}'}</span>
          </div>
          <div class="entry">
            <span class="fn">"Groceries"</span> <span class="dim">=</span>
            <span class="type">{'{'} monthly =</span>
            <span class="number">1_400.00</span><span class="type">{'}'}</span>
          </div>
          <div class="table_name comment">
            # autocat rules are in ~/.config/borrow-checker/autocat.toml
          </div>
        </div>
      </div>
    </div>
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

.caption {
  font-size: 11px;
  color: var(--bc-ink-mute);
  margin-bottom: 16px;
}

.panel {
  border: 1px solid var(--bc-border);
  border-radius: 4px;
}

.scroll { overflow-x: auto; }

.stack {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

/* MARK: Scale */
.scale {
  overflow-x: auto;
  background: var(--bc-bg);
}

.scale_row {
  display: grid;
  grid-template-columns: 160px 80px 1fr 1fr;
  align-items: baseline;
  gap: 16px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--bc-border);
}

.scale_head {
  align-items: normal;
  padding: 8px 16px;
  background: var(--bc-surface);
  font-family: var(--bc-font-mono);
  font-size: 9.5px;
  color: var(--bc-ink-dim);
  letter-spacing: 0.06em;
  text-transform: uppercase;
}

.scale_token {
  font-family: var(--bc-font-mono);
  font-size: 10.5px;
  color: var(--bc-ink-mute);
}

.scale_range {
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-dim);
}

.scale_sans {
  font-family: var(--bc-font-sans);
  color: var(--bc-ink);
  line-height: 1.15;
}

.scale_mono {
  font-family: var(--bc-font-mono);
  color: var(--bc-ink);
  line-height: 1.15;
  font-variant-numeric: tabular-nums;
}

.scale_role {
  padding: 2px 16px 8px;
  border-bottom: 1px solid var(--bc-border);

  span {
    font-family: var(--bc-font-mono);
    font-size: 9.5px;
    color: var(--bc-ink-dim);
  }
}

/* MARK: Families */
.families {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}

.family_head {
  padding: 10px 14px;
  background: var(--bc-surface);
  border-bottom: 1px solid var(--bc-border);

  span {
    font-family: var(--bc-font-mono);
    font-size: 10.5px;
    color: var(--bc-ink-mute);
  }
}

.weight {
  padding: 12px 14px;
  border-bottom: 1px solid var(--bc-border);
}

.weight_name {
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-dim);
  margin-bottom: 4px;
}

.mono {
  font-family: var(--bc-font-mono);
  font-size: 13.5px;
  color: var(--bc-ink);
  font-variant-numeric: tabular-nums;
}

.sans {
  font-family: var(--bc-font-sans);
  font-size: 14px;
  color: var(--bc-ink);
}

/* MARK: Document flow */
.card {
  padding: 20px 24px;
  background: var(--bc-bg);
}

.eyebrow {
  font-family: var(--bc-font-mono);
  font-size: 9px;
  color: var(--bc-ink-dim);
  margin-bottom: 12px;
  text-transform: uppercase;
  letter-spacing: 0.08em;
}

h1 {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-page-title);
  font-weight: 700;
  color: var(--bc-ink);
  margin: 0 0 6px;
}

h2 {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-section);
  font-weight: 600;
  color: var(--bc-ink);
  margin: 0 0 8px;
}

.lead {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-label);
  font-weight: 500;
  color: var(--bc-ink-soft);
  margin: 0 0 10px;
}

.body {
  font-family: var(--bc-font-sans);
  font-size: var(--bc-text-body);
  color: var(--bc-ink-soft);
  line-height: 1.6;
  margin: 0 0 6px;

  &.spaced { margin-bottom: 8px; }
}

.footnote {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-dim);
  margin: 0;

  &.section_end { margin-bottom: 20px; }
}

.heading {
  display: flex;
  align-items: baseline;
  gap: 12px;
  padding: 10px 0;

  & + & { border-top: 1px solid var(--bc-border); }

  h2 {
    margin: 0;
    flex: 1;
  }

  span {
    font-family: var(--bc-font-mono);
    font-size: var(--bc-text-data);
    color: var(--bc-ink-dim);
    font-variant-numeric: tabular-nums;
  }
}

.tiles_eyebrow { margin-bottom: 16px; }

.tiles {
  display: flex;
  gap: 32px;
  flex-wrap: wrap;
}

.tile_label {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-dim);
  text-transform: uppercase;
  letter-spacing: 0.08em;
  margin-bottom: 4px;
}

.tile_value {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-section);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

/* MARK: Mono specimens */
.specimen_head {
  padding: 8px 14px;
  background: var(--bc-surface);
  border-bottom: 1px solid var(--bc-border);

  span {
    font-family: var(--bc-font-mono);
    font-size: 10px;
    color: var(--bc-ink-mute);
  }
}

.code {
  padding: 16px;
  background: var(--bc-surface-alt);
  font-family: var(--bc-font-mono);
  font-size: 12.5px;
  line-height: 1.9;
}

.match {
  display: grid;
  grid-template-columns: 100px 1fr 90px 1fr;
  gap: 12px;
}

.after_matches { margin-top: 6px; }
.table_name { margin-top: 4px; }
.entry { padding-left: 16px; }

.table {
  font-family: var(--bc-font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.table_row {
  display: grid;
  grid-template-columns: 1fr 110px 110px 110px;
  padding: 9px 16px;
  color: var(--bc-ink-soft);
  border-top: 1px solid var(--bc-border);

  span + span { text-align: right; }
}

.table_head {
  padding: 8px 16px;
  background: var(--bc-surface);
  border-top: none;
  font-size: 9.5px;
  color: var(--bc-ink-dim);
  text-transform: uppercase;
  letter-spacing: 0.06em;
}

.table_total {
  border-top: 2px solid var(--bc-border-strong);
  font-weight: 600;
  color: var(--bc-ink);
}

/* MARK: Inks */
.tabular { font-variant-numeric: tabular-nums; }
.right { text-align: right; }

.ink { color: var(--bc-ink); }
.soft { color: var(--bc-ink-soft); }
.dim { color: var(--bc-ink-dim); }
.good { color: var(--bc-good); }
.warn { color: var(--bc-warn); }
.bad { color: var(--bc-bad); }
.accent { color: var(--bc-accent); }
.keyword { color: var(--bc-keyword); }
.string { color: var(--bc-string); }
.number { color: var(--bc-number); }
.type { color: var(--bc-type); }
.fn { color: var(--bc-fn); }
.comment { color: var(--bc-comment); }
</style>
