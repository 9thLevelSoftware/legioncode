import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdtemp, cp, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { test } from 'node:test';
import { buildWorkerPostgres } from '../build-worker-postgres.mjs';

const int = number => { const bytes = Buffer.alloc(4); bytes.writeInt32BE(number); return bytes; };
const frame = (type, body = Buffer.alloc(0)) => Buffer.concat([Buffer.from(type), int(body.length + 4), body]);
const text = value => Buffer.from(`${value}\0`);
const ffi = createRequire(import.meta.url)('../../dist/wasm-nodejs/legion_wasm_ffi.js');

test('staged Worker queries a PostgreSQL wire service using the Hyperdrive connection string', async t => {
  const stage = await mkdtemp(path.join(tmpdir(), 'legion-worker-postgres-'));
  t.after(() => rm(stage, { recursive: true, force: true }));
  await buildWorkerPostgres(stage);
  for (const file of ['worker_runtime.mjs', 'worker_bindings.mjs']) {
    await cp(new URL(file, import.meta.url), path.join(stage, file));
  }
  let executed = 0;
  let bound = false;
  let resolveDisconnected;
  const disconnected = new Promise(resolve => { resolveDisconnected = resolve; });
  const sockets = new Set();
  const server = createServer(socket => {
    sockets.add(socket);
    socket.on('close', () => { resolveDisconnected(); sockets.delete(socket); });
    let pending = Buffer.alloc(0);
    let started = false;
    socket.on('data', chunk => {
      pending = Buffer.concat([pending, chunk]);
      while (pending.length >= (started ? 5 : 4)) {
        const length = pending.readInt32BE(started ? 1 : 0);
        const total = length + (started ? 1 : 0);
        if (pending.length < total) return;
        const packet = pending.subarray(0, total);
        pending = pending.subarray(total);
        if (!started) {
          started = true;
          socket.write(Buffer.concat([frame('R', int(0)), frame('S', Buffer.concat([text('server_version'), text('16.0')])), frame('K', Buffer.alloc(8)), frame('Z', Buffer.from('I'))]));
          continue;
        }
        const type = String.fromCharCode(packet[0]);
        if (type === 'P') {
          assert.equal(packet[5], 0, 'Hyperdrive uses unnamed statements');
          socket.write(frame('1'));
        } else if (type === 'B') {
          bound ||= packet.includes(Buffer.from('environment'));
          socket.write(frame('2'));
        } else if (type === 'D') {
          const column = Buffer.concat([text('endpoint_http_base_url'), int(0), Buffer.from([0, 0]), int(25), Buffer.from([255, 255]), int(-1), Buffer.from([0, 1])]);
          socket.write(frame('T', Buffer.concat([Buffer.from([0, 1]), column])));
        } else if (type === 'E') {
          executed++;
          const value = Buffer.from('https://wire-receiver.invalid/');
          socket.write(Buffer.concat([frame('D', Buffer.concat([Buffer.from([0, 1]), int(value.length), value])), frame('C', text('SELECT 1'))]));
        } else if (type === 'S') socket.write(frame('Z', Buffer.from('I')));
        else if (type === 'C') socket.write(frame('3'));
        else if (type === 'X') socket.end();
      }
    });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => { for (const socket of sockets) socket.destroy(); server.close(); });
  const { createPostgresQuery } = await import(pathToFileURL(path.join(stage, 'worker_postgres.mjs')).href);
  const { createWorkerRuntime } = await import(pathToFileURL(path.join(stage, 'worker_runtime.mjs')).href);
  let queryError;
  const worker = createWorkerRuntime({ initWasm: () => {}, ...ffi, createPostgresQuery: binding => async (...args) => {
    try { return await createPostgresQuery(binding)(...args); } catch (error) { queryError = error; throw error; }
  } }).default;
  let held;
  const response = await worker.fetch(new Request('https://relay.invalid/v1/hooks/environment/hook/token', { method: 'POST', body: 'payload' }), {
    RELAY_DB: { connectionString: `postgresql://fixture:fixture@127.0.0.1:${server.address().port}/fixture?sslmode=disable` },
    HOOK_RATE_LIMIT: { limit: async () => ({ success: true }) },
    HOOK_INBOX: { idFromName: name => name, get: () => ({ fetch: async request => { held = await request.json(); return new Response('', { status: 202 }); } }) },
  });
  assert.equal(response.status, 202, String(queryError));
  assert.equal(held.baseUrl, 'https://wire-receiver.invalid/');
  assert.equal(executed, 1);
  assert.equal(bound, true);
  await disconnected;
});
