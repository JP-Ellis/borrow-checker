import { createContext, onDestroy } from 'svelte';
import { onAnswered, onSignedOut } from '#lib/api/generated/contract.ts';
import { me } from '#lib/auth/client.ts';
import { asApiError } from '#lib/resource.svelte.ts';

export interface SignInStore {
  /**
   * Whether the server's own sign-in has expired. It stays `false` on a server
   * without sign-in, where a 401 means something else.
   */
  readonly lapsed: boolean;
  /** Where to sign in, which leads back to the page shown. */
  readonly href: string;
}

export const [useSignIn, provideSignIn] = createContext<SignInStore>();

/**
 * Follows the sign-in: a 401 lapses it, and a request that succeeds restores
 * it. `returnTo` gives the path and query of the page shown. Call it while a
 * component initialises.
 */
export function signInStore(returnTo: () => string): SignInStore {
  let expired = $state(false);
  /** Whether the server signs people in; `undefined` until it has said. */
  let signsIn = $state<boolean>();
  let asking = false;

  async function ask(): Promise<void> {
    asking = true;
    try {
      signsIn = (await me()).enabled;
    } catch (cause) {
      // This server refuses the request only when it has sign-in.
      if (asApiError(cause).error.kind === 'signed_out') signsIn = true;
    } finally {
      asking = false;
    }
  }

  const stopSignedOut = onSignedOut(() => {
    expired = true;
    if (signsIn === undefined && !asking) void ask();
  });
  const stopAnswered = onAnswered(() => {
    expired = false;
  });
  onDestroy(() => {
    stopSignedOut();
    stopAnswered();
  });

  // Asked while signed in, because a proxy's 401 would look the same later.
  void ask();

  return {
    get lapsed() {
      return expired && signsIn === true;
    },
    get href() {
      return `/auth/login?return=${encodeURIComponent(returnTo())}`;
    },
  };
}
