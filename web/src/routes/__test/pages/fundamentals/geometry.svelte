<script lang="ts">
const SPACE_STEPS = [
  ['--bc-space-1', '4px'],
  ['--bc-space-2', '6px'],
  ['--bc-space-3', '8px'],
  ['--bc-space-4', '10px'],
  ['--bc-space-5', '12px'],
  ['--bc-space-6', '14px'],
  ['--bc-space-7', '18px'],
  ['--bc-space-8', '22px'],
  ['--bc-space-9', '28px'],
] as const;

const RADIUS_STEPS = [
  ['--bc-radius-tag', '3px', 'tag token'],
  ['--bc-radius-kbd', '4px', 'kbd / chip'],
  ['--bc-radius-tab', '5px', 'tab'],
  ['--bc-radius-control', '6px', 'control / input'],
  ['--bc-radius-card', '8px', 'card'],
  ['--bc-radius-pill', '99px', 'pill / status'],
] as const;

const MOTIONS = [
  {
    label: 'fast — micro feedback (hover, focus ring)',
    transition: 'transform var(--bc-duration-fast) var(--bc-ease-out)',
    tokens: '--bc-duration-fast 120ms  +  --bc-ease-out',
  },
  {
    label: 'default — panel open, colour transition',
    transition: 'transform var(--bc-duration) var(--bc-ease-default)',
    tokens: '--bc-duration 200ms  +  --bc-ease-default',
  },
  {
    label: 'slow — full-page or content-shift transitions',
    transition: 'transform var(--bc-duration-slow) var(--bc-ease-out)',
    tokens: '--bc-duration-slow 350ms  +  --bc-ease-out',
  },
];

const CURVES = [
  'ease-default: cubic-bezier(0.2, 0.7, 0.3, 1)',
  'ease-in: cubic-bezier(0.4, 0, 1, 1)',
  'ease-out: cubic-bezier(0, 0, 0.2, 1)',
];

const Z_LAYERS = [
  ['--bc-z-below', '−1', 'inert backdrop — behind everything'],
  ['--bc-z-base', '0', 'normal document flow'],
  ['--bc-z-raised', '10', 'sticky bars, floating cards'],
  ['--bc-z-overlay', '20', 'drawers, side panels'],
  ['--bc-z-modal', '30', 'modal dialogs'],
  ['--bc-z-toast', '40', 'toast notifications'],
  ['--bc-z-top', '50', 'command palette, global shortcuts'],
] as const;
</script>

<div class="showcase">
  <section>
    <p>Space scale</p>
    <div class="panel rows">
      <div class="space space_head">
        <span class="token">token</span>
        <span class="value">value</span>
        <span class="size">size</span>
        <span class="demo_head">padding demo</span>
      </div>
      {#each SPACE_STEPS as [name, px] (name)}
        <div class="space" style:--step={`var(${name})`}>
          <span class="token">{name}</span>
          <span class="value">{px}</span>
          <div class="size swatch"><div></div></div>
          <div class="demo"><div></div></div>
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Radius scale</p>
    <div class="panel radii">
      {#each RADIUS_STEPS as [name, px, label] (name)}
        <div class="radius">
          <div class="corner" style:border-radius={`var(${name})`}></div>
          <div class="radius_value">{px}</div>
          <div class="radius_label">{label}</div>
        </div>
      {/each}
    </div>
  </section>

  <section>
    <p>Motion — hover each row to preview</p>
    <div class="panel rows">
      {#each MOTIONS as { label, transition, tokens } (label)}
        <div class="motion">
          <div class="motion_demo">
            <div class="track"><div style:transition></div></div>
            <span class="motion_label">{label}</span>
          </div>
          <div class="motion_tokens">{tokens}</div>
        </div>
      {/each}
    </div>
    <div class="curves">
      ease curves —
      {#each CURVES as curve, i (curve)}
        <span>{curve}</span>{i < CURVES.length - 1 ? ' · ' : ''}
      {/each}
    </div>
  </section>

  <section>
    <p>Z-index layers</p>
    <div class="panel layers">
      {#each Z_LAYERS as [name, value, note] (name)}
        <div class="layer">
          <span class="layer_name">{name}</span>
          <span class="layer_value">{value}</span>
          <span class="layer_note">{note}</span>
        </div>
      {/each}
    </div>
  </section>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 48px;
  padding: 24px;
  max-width: 800px;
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

.rows { padding: 0 20px; }

/* MARK: Space */
.space {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 8px 0;
  border-bottom: 1px solid var(--bc-border);
  font-family: var(--bc-font-mono);
  font-size: 10.5px;
}

.space_head {
  font-size: 9.5px;

  span { color: var(--bc-ink-dim); }
}

.token {
  width: 96px;
  flex-shrink: 0;
  color: var(--bc-ink-mute);
}

.value {
  width: 32px;
  flex-shrink: 0;
  color: var(--bc-ink-dim);
}

.size {
  width: 40px;
  flex-shrink: 0;
}

.swatch {
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: center;

  div {
    width: var(--step);
    height: var(--step);
    background: var(--bc-ink-soft);
    border-radius: 1px;
  }
}

.demo_head { flex: 1; }

.demo {
  flex: 1;
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: 3px;
  padding: var(--step);

  div {
    background: var(--bc-surface-accent);
    border-radius: 2px;
    height: 16px;
  }
}

/* MARK: Radius */
.radii {
  padding: 20px 24px;
  display: flex;
  gap: 24px;
  flex-wrap: wrap;
  align-items: flex-end;
}

.radius {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  font-family: var(--bc-font-mono);
  text-align: center;
}

.corner {
  width: 56px;
  height: 56px;
  background: var(--bc-surface-accent);
  border: 1px solid var(--bc-border-strong);
}

.radius_value {
  font-size: 10px;
  color: var(--bc-ink-soft);
}

.radius_label {
  font-size: 9.5px;
  color: var(--bc-ink-mute);
}

/* MARK: Motion */
.motion {
  cursor: default;
  padding: 12px 0;
  border-bottom: 1px solid var(--bc-border);

  &:hover .track div { transform: translateX(156px); }
}

.motion_demo {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-bottom: 6px;
}

.track {
  position: relative;
  width: 180px;
  height: 24px;
  background: var(--bc-surface-alt);
  border: 1px solid var(--bc-border);
  border-radius: 4px;
  overflow: hidden;
  flex-shrink: 0;

  div {
    position: absolute;
    top: 4px;
    left: 4px;
    width: 16px;
    height: 16px;
    border-radius: 3px;
    background: var(--bc-accent);
  }
}

.motion_label {
  font-family: var(--bc-font-sans);
  font-size: 13px;
  color: var(--bc-ink-soft);
}

.motion_tokens {
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-dim);
}

.curves {
  margin-top: 12px;
  font-family: var(--bc-font-mono);
  font-size: 10px;
  color: var(--bc-ink-dim);

  span { color: var(--bc-ink-mute); }
}

/* MARK: Layers */
.layers { overflow-x: auto; }

.layer {
  display: grid;
  grid-template-columns: 140px 40px 1fr;
  align-items: center;
  padding: 8px 14px;

  & + & { border-top: 1px solid var(--bc-border); }
}

.layer_name {
  font-family: var(--bc-font-mono);
  font-size: 11px;
  color: var(--bc-ink-soft);
}

.layer_value {
  font-family: var(--bc-font-mono);
  font-size: 11px;
  color: var(--bc-ink);
  font-weight: 500;
  text-align: right;
  padding-right: 16px;
}

.layer_note {
  font-family: var(--bc-font-sans);
  font-size: 12px;
  color: var(--bc-ink-mute);
}
</style>
