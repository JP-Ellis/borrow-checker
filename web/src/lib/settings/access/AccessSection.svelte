<script lang="ts">
import * as routes from '#lib/auth/client.ts';
import { resource } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import Access from './Access.svelte';

interface Props {
  /** Who is signed in. */
  user: string | null;
  /** Leaves the app for a page of the server. */
  leave?: (path: string) => void;
}

/** Loads the signed-in person's tokens. */
const { user, leave = (path) => location.assign(path) }: Props = $props();

const toasts = useToasts();

const tokens = resource(
  () => 'tokens' as const,
  () => routes.listTokens(),
);
/** The time each list arrived, which tells the expired tokens apart. */
const now = $derived.by(() => {
  void tokens.value;
  return new Date();
});
</script>

<!-- Another tab or computer can make and revoke tokens. -->
<svelte:window onfocus={() => tokens.refetch()} />

<Access
  {user}
  {tokens}
  {now}
  server={routes}
  changed={() => tokens.refetch()}
  signedOut={() => leave('/auth/signed-out')}
  stranded={(message) => toasts.pushSticky('error', message)}
/>
