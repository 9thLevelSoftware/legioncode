import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { createWorkerRuntime } from './worker_runtime.mjs';

const ffi = createRequire(import.meta.url)('../../dist/wasm-nodejs/legion_wasm_ffi.js');
const runtime = () => createWorkerRuntime({ initWasm: () => {}, ...ffi });
const storage = () => {
  const values = new Map();
  return {
    values,
    state: { storage: { get: async key => values.get(key), put: async (key, value) => values.set(key, value), setAlarm: async value => values.set('alarm', value) } },
  };
};
const request = (path, body) => new Request(`https://fixture.invalid/${path}`, body ? { method: 'POST', body: JSON.stringify(body) } : undefined);

test('held hook survives an upstream outage and is delivered after actor restart', async t => {
  const { HookInboxObject } = runtime();
  const fixture = storage();
  const actor = new HookInboxObject(fixture.state, {});
  const hold = await actor.fetch(request('hold', { id: 'delivery', hookKey: 'sample', body: 'fixture', baseUrl: 'https://receiver.invalid' }));
  assert.equal(hold.status, 202);
  let now = Number(fixture.values.get('alarm')) + 1;
  t.mock.method(Date, 'now', () => now);
  let calls = 0;
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    calls++;
    assert.equal(new URL(url).hostname, 'receiver.invalid');
    assert.equal(init.headers['x-legioncode-relay-delivery-id'], 'delivery');
    assert.equal(init.redirect, 'manual');
    return new Response('', { status: calls === 1 ? 503 : 202 });
  });
  await actor.alarm();
  assert.equal(calls, 1);
  const restored = new HookInboxObject(fixture.state, {});
  assert.equal((await (await restored.fetch(request('summary'))).json()).pendingCount, 1);
  now = Number(fixture.values.get('alarm')) + 1;
  await restored.alarm();
  assert.equal(calls, 2);
  assert.equal((await (await new HookInboxObject(fixture.state, {}).fetch(request('summary'))).json()).pendingCount, 0);
});

test('cache lookup uses a persisted D1 hit in a fresh worker and calls the named limiter', async () => {
  const { default: worker } = runtime();
  let limited = 0;
  let queries = 0;
  const env = {
    READ_LIMITER: { limit: async () => { limited++; return { success: true }; } },
    INDEX: { prepare: () => ({ bind: () => ({ all: async () => { queries++; return { success: true, results: [{ value_size: 9, blob_size: 3, kind: 'exact' }] }; } }) }) },
  };
  const response = await worker.fetch(request('projects/legioncode/fetch', { key: 'cached', rowsRead: 1, fallback: false }), env);
  assert.equal(response.status, 200);
  assert.equal((await response.json()).hit, true);
  assert.equal(limited, 1);
  assert.equal(queries, 1);
});

test('cache storage error fails closed and a named limiter rejection returns 429', async () => {
  const input = () => request('projects/legioncode/fetch', { key: 'cached', rowsRead: 1, fallback: false });
  const env = { READ_LIMITER: { limit: async () => ({ success: true }) }, INDEX: { prepare: () => { throw new Error('offline'); } } };
  assert.equal((await runtime().default.fetch(input(), env)).status, 503);
  env.READ_LIMITER.limit = async () => ({ success: false });
  assert.equal((await runtime().default.fetch(input(), env)).status, 429);
});

test('a response from an old target cannot acknowledge a held hook after target rotation', async t => {
  const { HookInboxObject } = runtime();
  const fixture = storage();
  const actor = new HookInboxObject(fixture.state, {});
  await actor.fetch(request('hold', { id: 'rotated', hookKey: 'sample', body: 'fixture', baseUrl: 'https://old.invalid' }));
  t.mock.method(Date, 'now', () => Number(fixture.values.get('alarm')) + 1);
  t.mock.method(globalThis, 'fetch', async () => {
    await actor.fetch(request('wake', { baseUrl: 'https://new.invalid' }));
    return new Response('', { status: 202 });
  });
  await actor.alarm();
  assert.equal((await (await new HookInboxObject(fixture.state, {}).fetch(request('summary'))).json()).pendingCount, 1);
});

test('opaque bridge response bytes survive the JavaScript host unchanged', async () => {
  class BinaryWorker {
    dispatch_with_bindings_json() {
      return JSON.stringify({ response: { status: 200, headers: {}, bodyText: 'corrupt', bodyBytes: [255, 0, 128] }, effects: [] });
    }
  }
  const worker = createWorkerRuntime({ initWasm: () => {}, WasmEdgeWorker: BinaryWorker }).default;
  const response = await worker.fetch(request('download'), {});
  assert.deepEqual([...new Uint8Array(await response.arrayBuffer())], [255, 0, 128]);
});

test('public ingress durably stores the actual hook and forwards only to the linked target', async t => {
  const { default: worker, HookInboxObject } = runtime();
  const fixture = storage();
  const actor = new HookInboxObject(fixture.state, {});
  const env = {
    HOOK_RATE_LIMIT: { limit: async () => ({ success: true }) },
    RELAY_DB: { query: async () => ({ rows: [{ endpoint_http_base_url: 'https://linked.invalid/' }] }) },
    HOOK_INBOX: { idFromName: name => name, get: name => {
      assert.equal(name, 'environment');
      return actor;
    } },
  };
  const response = await worker.fetch(new Request('https://relay.invalid/v1/hooks/environment/hook/token?source=fixture', {
    method: 'POST', body: new Uint8Array([255, 0, 128]),
    headers: { 'content-type': 'application/octet-stream', 'x-signature': 'signed', 'x-legioncode-target-url': 'https://forged.invalid/' },
  }), env);
  assert.equal(response.status, 202);
  assert.equal((await (await actor.fetch(request('summary'))).json()).pendingCount, 1);
  t.mock.method(Date, 'now', () => Number(fixture.values.get('alarm')) + 1);
  let delivered = 0;
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    delivered++;
    assert.equal(url, 'https://linked.invalid/api/hooks/hook/token?source=fixture');
    assert.equal(init.headers['x-signature'], 'signed');
    assert.deepEqual([...init.body], [255, 0, 128]);
    return new Response('', { status: 202 });
  });
  await new HookInboxObject(fixture.state, {}).alarm();
  assert.equal(delivered, 1);
  env.HOOK_INBOX.get = () => ({ fetch: async () => new Response('full', { status: 507 }) });
  assert.equal((await worker.fetch(new Request('https://relay.invalid/v1/hooks/environment/hook/token', { method: 'POST', body: 'second' }), env)).status, 507);
  env.RELAY_DB.query = async () => { throw new Error('offline'); };
  assert.equal((await worker.fetch(new Request('https://relay.invalid/v1/hooks/environment/hook/token', { method: 'POST', body: 'third' }), env)).status, 503);
});
