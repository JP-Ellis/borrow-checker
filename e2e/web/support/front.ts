/** A web server for the built Svelte app, in front of `borrow-checker-server`. */
import { readdirSync, readFileSync } from 'node:fs';
import { createServer, type IncomingMessage, request, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join, relative, sep } from 'node:path';
import { pipeline } from 'node:stream';

const TYPES: Readonly<Record<string, string>> = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.woff2': 'font/woff2',
};

/** The files under `dir`, keyed by URL path without the leading slash. */
function filesIn(dir: string): Set<string> {
  const entries = readdirSync(dir, { recursive: true, withFileTypes: true });
  return new Set(
    entries
      .filter((entry) => entry.isFile())
      .map((entry) => relative(dir, join(entry.parentPath, entry.name)).split(sep).join('/')),
  );
}

/**
 * Forwards `req` with its own `Host` and `Origin`, which the backend compares.
 * Either side going away ends the other, so a stopped backend looks stopped.
 */
function forward(backend: URL, req: IncomingMessage, res: ServerResponse): void {
  const upstream = request({
    host: backend.hostname,
    port: backend.port,
    method: req.method,
    path: req.url,
    headers: { ...req.headers, connection: 'close' },
    agent: false,
  });
  upstream.once('response', (reply) => {
    res.writeHead(reply.statusCode!, reply.headers);
    pipeline(reply, res, () => {});
  });
  upstream.once('error', () => res.destroy());
  res.once('close', () => upstream.destroy());
  req.pipe(upstream);
}

/**
 * Serves `dir` as the web app and forwards `/rpc/` and `/uploads/` to
 * `backend`. Everything else follows `borrow-checker-server`'s `assets::serve`: a file by its type,
 * 404 for a missing path with an extension, `index.html` for any other path.
 */
export async function serveFront(dir: string, backend: string): Promise<{ url: string; close(): Promise<void> }> {
  const files = filesIn(dir);
  const target = new URL(backend);

  const server = createServer((req, res) => {
    const path = req.url!.split('?', 1)[0]!.replace(/^\/+/, '');
    if (/^(rpc|uploads)\//.test(path)) {
      forward(target, req, res);
    } else if (files.has(path)) {
      res.setHeader('content-type', TYPES[extname(path)] ?? 'application/octet-stream');
      res.end(readFileSync(join(dir, path)));
    } else if (path.split('/').at(-1)!.includes('.')) {
      res.writeHead(404).end();
    } else {
      res.setHeader('content-type', 'text/html; charset=utf-8');
      res.end(readFileSync(join(dir, 'index.html')));
    }
  });
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });

  return {
    url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    close: () =>
      new Promise((resolve) => {
        server.close(() => resolve());
        server.closeAllConnections();
      }),
  };
}
