<script lang="ts">
import { tick } from 'svelte';
import { ApiError, type TokenInfo } from '#lib/api/generated/contract.ts';
import Access from '#lib/settings/access/Access.svelte';
import { token } from '#lib/testing/access.ts';
import Specimen from '../../../Specimen.svelte';

const NOW = new Date('2026-12-30T12:00:00Z');
const TOKENS = [
  token('login', 'laptop', { last_used_at: '2026-12-30T11:00:00Z' }),
  token('login', 'old-desktop', { expires_at: '2026-12-01T12:00:00Z' }),
  token('machine', 'media-backup', {
    last_used_at: '2026-12-29T12:00:00Z',
    expires_at: '2027-12-30T12:00:00Z',
  }),
  token('machine', 'quarterly-report-runner'.padEnd(64, '0123456789')),
  token('machine', 'old-nas', { expires_at: '2026-12-01T12:00:00Z' }),
];
const FAILURE = new ApiError({ kind: 'internal', detail: 'the auth file is not readable' });

const server = {
  createToken: async () => ({
    token: 'not-a-real-token-'.padEnd(43, '0'),
    info: token('machine', 'media-backup'),
  }),
  revokeToken: async () => undefined,
  signOut: async () => undefined,
  signOutEverywhere: async () => undefined,
};

/** Presses the buttons with these names in turn, to show what each leads to. */
function press(...names: string[]) {
  return (frame: HTMLElement) => {
    void (async () => {
      for (const name of names) {
        const button = [...frame.querySelectorAll('button')].find(
          (found) => (found.getAttribute('aria-label') ?? found.textContent?.trim()) === name,
        );
        button?.click();
        await tick();
      }
    })();
  };
}

/** Makes a token, to show its secret. */
function make(frame: HTMLElement) {
  void fill(frame);
}

async function fill(frame: HTMLElement) {
  press('New token')(frame);
  await tick();
  const field = frame.querySelector<HTMLInputElement>('form input');
  if (field === null) return;
  field.value = 'media-backup';
  field.dispatchEvent(new Event('input', { bubbles: true }));
  await tick();
  field.form?.requestSubmit();
}
</script>

<div class="page">
  <Specimen caption="some of each kind, and expired ones">{@render section(TOKENS)}</Specimen>
  <Specimen caption="loading">{@render section(undefined)}</Specimen>
  <Specimen caption="failed">{@render section(undefined, FAILURE)}</Specimen>
  <Specimen caption="no tokens">{@render section([])}</Specimen>
  <Specimen caption="the new-token form">
    <div {@attach press('New token')}>{@render section([])}</div>
  </Specimen>
  <Specimen caption="a new token">
    <div {@attach make}>{@render section([])}</div>
  </Specimen>
  <Specimen caption="asking to revoke and to sign out everywhere">
    <div {@attach press('Revoke laptop', 'Sign out everywhere')}>{@render section(TOKENS)}</div>
  </Specimen>
</div>

{#snippet section(tokens: TokenInfo[] | undefined, cause?: ApiError)}
  <Access
    user="Sam"
    tokens={{ value: tokens, error: cause, busy: false }}
    now={NOW}
    {server}
    changed={() => {}}
    signedOut={() => {}}
    stranded={() => {}}
  />
{/snippet}
