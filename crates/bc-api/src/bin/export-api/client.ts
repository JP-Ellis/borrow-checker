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

  constructor(error: BcError, options?: ErrorOptions) {
    super(describe(error), options);
    this.name = 'ApiError';
    this.error = error;
  }
}

/**
 * Runs a command and resolves to its reply, warnings included.
 *
 * Every failure throws an `ApiError`. A 401 comes from a proxy that handles
 * sign-in, so it is `signed_out` whatever its body. A failed request, or a body
 * the server did not write, is `internal`.
 */
export async function call<N extends CommandName>(
  name: N,
  ...[args]: CallArgs<N>
): Promise<Reply<Commands[N]['output']>> {
  const body = JSON.stringify(args ?? {});
  let status: number;
  let text: string;
  try {
    const response = await fetch(`/rpc/${name}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body,
    });
    status = response.status;
    text = await response.text();
  } catch (cause) {
    throw internal(`network error: ${String(cause)}`, cause);
  }

  if (status === 401) throw new ApiError({ kind: 'signed_out' });
  const ok = status >= 200 && status < 300;
  let decoded: unknown;
  try {
    decoded = JSON.parse(text);
  } catch (cause) {
    throw internal(ok ? `HTTP ${status}: undecodable response` : `HTTP ${status}: ${text}`, cause);
  }
  if (ok) {
    if (isReply(decoded)) return decoded as Reply<Commands[N]['output']>;
    throw internal(`HTTP ${status}: undecodable response`);
  }
  throw isBcError(decoded) ? new ApiError(decoded) : internal(`HTTP ${status}: ${text}`);
}

function internal(detail: string, cause?: unknown): ApiError {
  return new ApiError({ kind: 'internal', detail }, { cause });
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
