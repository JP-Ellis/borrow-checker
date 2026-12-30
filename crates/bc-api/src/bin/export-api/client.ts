// MARK: Client

/**
 * Brands text as a decimal, or returns `null` when it is not a plain one such
 * as `-1234.50`. Surrounding space is dropped and the digits stay as typed.
 */
export function decimalString(text: string): DecimalString | null {
  const trimmed = text.trim();
  return /^-?\d+(\.\d+)?$/.test(trimmed) ? (trimmed as DecimalString) : null;
}

/** The name of a command. */
export type CommandName = keyof Commands;

/** What `call` takes after the name: nothing is needed when `{}` would do. */
export type CallArgs<N extends CommandName> = {} extends Commands[N]['args']
  ? [args?: Commands[N]['args']]
  : [args: Commands[N]['args']];

/** A failed call. Branch on `error.kind`; `message` is the text to show. */
export class ApiError extends Error {
  readonly error: BcError;
  /**
   * Whether the command may have run to its end, because no answer from it
   * arrived. A write that must not happen twice is not safe to repeat then.
   */
  readonly mayHaveRun: boolean;
  /** The HTTP status of the answer, or `undefined` when none arrived. */
  readonly status: number | undefined;

  constructor(
    error: BcError,
    options: ErrorOptions & { mayHaveRun?: boolean; status?: number } = {},
  ) {
    super(describe(error), options);
    this.name = 'ApiError';
    this.error = error;
    this.mayHaveRun = options.mayHaveRun ?? false;
    this.status = options.status;
  }
}

const signedOutListeners = new Set<() => void>();
const answeredListeners = new Set<() => void>();

/**
 * Runs `listener` on every 401, before the call that met it throws. Returns a
 * function that stops it.
 */
export function onSignedOut(listener: () => void): () => void {
  signedOutListeners.add(listener);
  return () => {
    signedOutListeners.delete(listener);
  };
}

/**
 * Runs `listener` on every request that succeeds. Returns a function that stops
 * it.
 */
export function onAnswered(listener: () => void): () => void {
  answeredListeners.add(listener);
  return () => {
    answeredListeners.delete(listener);
  };
}

/**
 * Runs a command and resolves to its reply, warnings included.
 *
 * Every failure throws an `ApiError`. A 401 comes from the server's sign-in or
 * from a proxy's, so it is `signed_out` whatever its body. A failed request, or
 * a body the server did not write, is `internal`.
 */
export async function call<N extends CommandName>(
  name: N,
  ...[args]: CallArgs<N>
): Promise<Reply<Commands[N]['output']>> {
  return send(`/rpc/${name}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(args ?? {}),
  });
}

/**
 * Stores a statement under its own name where an import profile reads, and
 * fails as `call` does. A repeat is safe: the same file again succeeds with
 * `already_present`, and a different one is a `conflict`.
 */
export async function upload(profile: string, file: File): Promise<Reply<StoredUpload>> {
  const path = [profile, file.name].map(encodeURIComponent).join('/');
  return send(`/uploads/${path}`, { method: 'PUT', body: file });
}

/** Sends a request that the server answers with a reply envelope. */
function send<T>(path: string, init: RequestInit): Promise<Reply<T>> {
  return request(path, init, (body): body is Reply<T> => isReply(body));
}

/**
 * Sends a request and resolves to the decoded body of a success, which is
 * `undefined` for a 204. `isExpected` says whether the body is one the route
 * answers with. Fails as `call` does.
 */
export async function request<T>(
  path: string,
  init: RequestInit,
  isExpected: (body: unknown) => body is T,
): Promise<T> {
  let status: number;
  let text: string;
  try {
    const response = await fetch(path, init);
    status = response.status;
    text = await response.text();
  } catch (cause) {
    throw internal(`network error: ${String(cause)}`, { cause, mayHaveRun: true });
  }

  if (status === 401) {
    for (const listener of signedOutListeners) listener();
    throw new ApiError({ kind: 'signed_out' }, { status });
  }
  const ok = status >= 200 && status < 300;
  // A proxy that gave up waiting answers 502 or 504. A 4xx turned the request away.
  const mayHaveRun = status < 400 || status >= 500;
  let decoded: unknown;
  if (status !== 204) {
    try {
      decoded = JSON.parse(text);
    } catch (cause) {
      const detail = ok ? `HTTP ${status}: undecodable response` : `HTTP ${status}: ${text}`;
      throw internal(detail, { cause, mayHaveRun, status });
    }
  }
  if (ok) {
    if (isExpected(decoded)) {
      for (const listener of answeredListeners) listener();
      return decoded;
    }
    throw internal(`HTTP ${status}: undecodable response`, { mayHaveRun, status });
  }
  if (isBcError(decoded)) throw new ApiError(decoded, { status });
  throw internal(`HTTP ${status}: ${text}`, { mayHaveRun, status });
}

function internal(
  detail: string,
  options: ErrorOptions & { mayHaveRun: boolean; status?: number },
): ApiError {
  return new ApiError({ kind: 'internal', detail }, options);
}

/** The text the Rust error displays. */
function describe(error: BcError): string {
  const { message } = ERRORS[error.kind];
  switch (error.kind) {
    case 'signed_out':
      return message;
    case 'query':
      return fill(message, error.detail.map((problem) => problem.message).join(PROBLEM_SEPARATOR));
    default:
      return fill(message, error.detail);
  }
}

function fill(message: string, text: string): string {
  // A function, because `replace` reads `$&` and the like in a string.
  return message.replace('{}', () => text);
}

function isReply(body: unknown): body is Reply<unknown> {
  return (
    typeof body === 'object' &&
    body !== null &&
    'value' in body &&
    'warnings' in body &&
    Array.isArray(body.warnings)
  );
}

function isBcError(body: unknown): body is BcError {
  if (typeof body !== 'object' || body === null || !('kind' in body)) return false;
  const { kind } = body;
  if (typeof kind !== 'string' || !Object.hasOwn(ERRORS, kind)) return false;
  const detail = 'detail' in body ? body.detail : undefined;
  switch (ERRORS[kind as BcError['kind']].detail) {
    case 'text':
      return typeof detail === 'string';
    case 'problems':
      return Array.isArray(detail) && detail.every((p) => typeof p?.message === 'string');
    case 'none':
      return true;
  }
}
