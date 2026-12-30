/** The server's `/auth/` routes. Each function fails as `call` does. */
import {
  type ApiError,
  type AuthInfo,
  type CreatedToken,
  type DeviceAnswer,
  type DeviceRequest,
  type NewToken,
  request,
  type TokenInfo,
} from '#lib/api/generated/contract.ts';

/** Says who is signed in, and whether the server signs people in at all. */
export function me(): Promise<AuthInfo> {
  return request('/auth/me', {}, isJson<AuthInfo>);
}

/** Ends this browser's session. */
export function signOut(): Promise<undefined> {
  return request('/auth/logout', { method: 'POST' }, isEmpty);
}

export function listTokens(): Promise<TokenInfo[]> {
  return request('/auth/tokens', {}, isJson<TokenInfo[]>);
}

/** Makes a machine token. The reply alone holds its secret. */
export function createToken(body: NewToken): Promise<CreatedToken> {
  return request('/auth/tokens', post(body), isJson<CreatedToken>);
}

export function revokeToken(id: string): Promise<undefined> {
  return request(`/auth/tokens/${encodeURIComponent(id)}`, { method: 'DELETE' }, isEmpty);
}

/** Ends every session and token of the signed-in person. */
export function signOutEverywhere(): Promise<undefined> {
  return request('/auth/everywhere', { method: 'POST' }, isEmpty);
}

/** Describes the computer that waits under `code`. */
export function deviceRequest(code: string): Promise<DeviceRequest> {
  return request(devicePath(code), {}, isJson<DeviceRequest>);
}

/** Approves or denies the computer that waits under `code`. */
export function answerDevice(code: string, approve: boolean): Promise<undefined> {
  const answer: DeviceAnswer = { approve };
  return request(devicePath(code), post(answer), isEmpty);
}

/** Opens the message about a write that may have run, as `mayHaveRun` says. */
export function noAnswer({ status }: ApiError): string {
  return status === undefined ? 'No answer came' : 'The server answered with an error';
}

/** An error's detail as a sentence. */
export function sentence(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
}

function devicePath(code: string): string {
  return `/auth/device/${encodeURIComponent(code)}`;
}

function post(body: unknown): RequestInit {
  return {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  };
}

/** Takes the server's word for the shape of a JSON body. */
function isJson<T>(body: unknown): body is T {
  return typeof body === 'object' && body !== null;
}

function isEmpty(body: unknown): body is undefined {
  return body === undefined;
}
