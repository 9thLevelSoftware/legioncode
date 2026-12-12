import { preloadBindings, isReadEffect } from './worker_bindings.mjs';

export function createWorkerRuntime({ initWasm, wasmInput, WasmEdgeWorker, WasmHookInboxObject, createPostgresQuery }) {
  let readyPromise;
  async function ensureInit() {
    if (!readyPromise) {
      readyPromise = Promise.resolve(initWasm(wasmInput)).then(() => new WasmEdgeWorker());
    }
    return readyPromise;
  }

  async function executeEffects(effects, env, input) {
    let actorResponse;
    for (const eff of effects || []) {
      if (isReadEffect(eff)) continue;
      if (eff.kind === 'd1Query' && eff.plan) {
        const db = eff.plan.database === 'SAVINGS' ? env?.SAVINGS : env?.INDEX;
        if (!db?.prepare) throw new Error(`Missing D1 binding ${eff.plan.database}`);
        if (db?.prepare) {
          await db.prepare(eff.plan.sql).bind(...(eff.plan.params || [])).run();
        }
      } else if (eff.kind === 'r2Op' && eff.op) {
        const b = env?.[eff.op.bucket];
        if (!b) throw new Error(`Missing R2 binding ${eff.op.bucket}`);
        if (b && eff.op.op === 'put') await b.put(eff.op.key, new Uint8Array(eff.op.body || []));
        if (b && eff.op.op === 'delete') await b.delete(eff.op.keys || []);
      } else if (eff.kind === 'hyperdriveQuery' && eff.plan && env?.RELAY_DB?.query) {
        await env.RELAY_DB.query(eff.plan.sql, eff.plan.params || []);
      } else if (eff.kind === 'durableObjectCall') {
        if (!env?.HOOK_INBOX) throw new Error('Missing hook inbox binding');
        const endpoint = eff.objectId ?? eff.object_id;
        const stub = env.HOOK_INBOX.get(env.HOOK_INBOX.idFromName(endpoint));
        const parts = input.path.split('/');
        const body = eff.method === 'hold' ? {
          id: input.headers['x-legioncode-delivery-id'],
          hookKey: parts[4], rawHookId: parts[4], rawToken: parts.slice(5).join('/'),
          baseUrl: input.preloaded.relayTargetBaseUrl,
          nowMs: input.nowMs, method: input.method, query: input.query,
          headers: input.headers, body: input.body,
        } : JSON.parse(new TextDecoder().decode(new Uint8Array(input.body || [])) || '{}');
        actorResponse = await stub.fetch(new Request(`https://do.internal/${eff.method}?endpoint=${encodeURIComponent(endpoint)}`, { method: 'POST', body: JSON.stringify(body) }));
      }
    }
    return actorResponse;
  }

  class HookInboxObject {
    constructor(state, env) {
      this.state = state;
      this.env = env;
      this.actor = null;
    }
    async getActor(endpointKey = 'default') {
      await ensureInit();
      if (!this.actor) {
        const saved = await this.state?.storage?.get('actorState');
        this.actor = saved ? WasmHookInboxObject.from_state_json(saved) : new WasmHookInboxObject(endpointKey);
      }
      return this.actor;
    }
    async persist() {
      if (!this.actor || !this.state?.storage) return;
      await this.state.storage.put('actorState', this.actor.export_state_json());
      const alarmAt = this.actor.alarm_at_ms();
      if (alarmAt !== undefined && alarmAt !== null && this.state.storage.setAlarm) {
        await this.state.storage.setAlarm(Number(alarmAt));
      } else if (this.state.storage.deleteAlarm) {
        await this.state.storage.deleteAlarm();
      }
    }
    async fetch(request) {
      const url = new URL(request.url);
      const nowMs = Date.now();
      const actor = await this.getActor(url.searchParams.get('endpoint') || 'default');
      const rawBody = request.method === 'GET' || request.method === 'HEAD' ? null : await request.text();
      let bodyVal = null;
      if (rawBody) { try { bodyVal = JSON.parse(rawBody); } catch { bodyVal = rawBody; } }
      const res = JSON.parse(actor.fetch_json(JSON.stringify({
        method: request.method,
        path: url.pathname,
        headers: Object.fromEntries(request.headers.entries()),
        body: bodyVal,
        nowMs,
      })));
      await this.persist();
      return new Response(res.bodyText ?? JSON.stringify(res.body ?? {}), {
        status: res.status,
        headers: res.headers ?? { 'content-type': 'application/json' },
      });
    }
    async alarm() {
      const nowMs = Date.now();
      const actor = await this.getActor();
      const batch = JSON.parse(actor.begin_alarm_batch(nowMs));
      let delivered = 0;
      let busy = 0;
      if (!batch.empty && batch.baseUrl) {
        for (const hook of batch.hooks || []) {
          const gen = Number(batch.targetGeneration);
          let outcome = 'unreachable';
          try {
            const base = batch.baseUrl.endsWith('/') ? batch.baseUrl : `${batch.baseUrl}/`;
            const response = await fetch(`${base}api/hooks/${hook.rawHookId}/${hook.rawToken}${hook.query ? `?${hook.query}` : ''}`, {
              method: hook.method,
              headers: { ...hook.headers, 'x-legioncode-relay-delivery-id': hook.id, 'x-legioncode-relay-received-at': new Date(hook.receivedAtMs).toISOString() },
              body: hook.method === 'GET' || hook.method === 'HEAD' ? undefined : new Uint8Array(hook.body),
              redirect: 'manual',
              signal: AbortSignal.timeout(8_000),
            });
            outcome = [502, 503, 504, 530].includes(response.status) ? 'unreachable' : [429, 500].includes(response.status) ? 'busy' : 'delivered';
            await response.body?.cancel().catch(() => {});
          } catch {
            outcome = 'unreachable';
          }
          const result = JSON.parse(actor.record_outcome_json(JSON.stringify({ snapshotGeneration: gen, hookId: hook.id, outcome, nowMs: Date.now() })));
          if (outcome === 'delivered') delivered++;
          if (outcome === 'busy') busy++;
          if (!result.ignoredStale && outcome !== 'unreachable') actor.finish_alarm_batch(delivered, busy, Date.now());
          await this.persist();
          if (result.ignoredStale || outcome === 'unreachable') return;
        }
      }
      actor.finish_alarm_batch(delivered, busy, Date.now());
      await this.persist();
    }
  }

  return {
    HookInboxObject,
    default: {
      async fetch(request, env, _ctx) {
        await ensureInit();
        if (env?.RELAY_DB?.connectionString && createPostgresQuery) {
          env = { ...env, RELAY_DB: { query: createPostgresQuery(env.RELAY_DB) } };
        }
        const url = new URL(request.url);
        const rawBody = request.method === 'GET' || request.method === 'HEAD' ? null : Array.from(new Uint8Array(await request.arrayBuffer()));
        const input = {
          method: request.method,
          path: url.pathname,
          query: url.search ? url.search.slice(1) : null,
          headers: Object.fromEntries(request.headers.entries()),
          body: rawBody,
          nowMs: Date.now(),
        };
        const preview = new WasmEdgeWorker();
        let planned;
        try {
          planned = JSON.parse(preview.dispatch_with_bindings_json(JSON.stringify(input)));
        } finally {
          preview.free?.();
        }
        input.preloaded = await preloadBindings(planned.effects, env);
        if (input.preloaded.hyperdriveReadError) return new Response('Relay storage unavailable', { status: 503 });
        if (input.path.startsWith('/v1/hooks/') && input.preloaded.relayEnvironmentLinkActive) {
          if (!input.preloaded.relayTargetBaseUrl) return new Response('Relay target unavailable', { status: 503 });
          delete input.headers['x-legioncode-target-url'];
          input.headers['x-legioncode-target-url'] = input.preloaded.relayTargetBaseUrl;
          input.headers['x-legioncode-delivery-id'] = crypto.randomUUID();
        }
        const worker = new WasmEdgeWorker();
        let out;
        try {
          out = JSON.parse(worker.dispatch_with_bindings_json(JSON.stringify(input)));
        } finally {
          worker.free?.();
        }
        try {
          const actorResponse = await executeEffects(out.effects, env, input);
          if (actorResponse) return actorResponse;
        } catch {
          return new Response('Binding write unavailable', { status: 503 });
        }
        return new Response(out.response.bodyBytes ? new Uint8Array(out.response.bodyBytes) : out.response.bodyText ?? '', {
          status: out.response.status,
          headers: out.response.headers ?? {},
        });
      },
      async scheduled(controller, env, _ctx) {
        const worker = await ensureInit();
        const report = JSON.parse(worker.handle_scheduled_json(controller.cron || '* * * * *', Date.now()));
        for (const plan of report.d1Plans || []) {
          const db = plan.database === 'SAVINGS' ? env?.SAVINGS : env?.INDEX;
          if (db?.prepare) {
            await db.prepare(plan.sql).bind(...(plan.params || [])).run();
          }
        }
        return report;
      },
    },
  };
}
