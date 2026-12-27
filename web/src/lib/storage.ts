/**
 * Per-browser preferences and per-tab marks.
 *
 * Every call swallows failure: a private window or a blocked origin leaves the
 * app on its defaults.
 */

export interface Store {
  /** The value under `key`, or `null` when absent or unavailable. */
  get(key: string): string | null;
  set(key: string, value: string): void;
}

// Reading `localStorage` itself throws when the origin is blocked.
function store(name: string, open: () => Storage): Store {
  return {
    get(key) {
      try {
        return open().getItem(key);
      } catch {
        return null;
      }
    },
    set(key, value) {
      try {
        open().setItem(key, value);
      } catch (cause) {
        console.warn(`${name} refused ${key}`, cause);
      }
    },
  };
}

/** `localStorage`: kept by the browser across tabs and restarts. */
export const local: Store = store('localStorage', () => localStorage);

/** `sessionStorage`: kept by one tab, through a reload. */
export const session: Store = store('sessionStorage', () => sessionStorage);
