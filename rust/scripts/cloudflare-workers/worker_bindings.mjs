export function isReadEffect(effect) {
  return effect.kind === 'rateLimitCheck'
    || effect.kind === 'd1Query' && /^\s*SELECT\b/i.test(effect.plan.sql)
    || effect.kind === 'r2Op' && effect.op.op === 'get'
    || effect.kind === 'hyperdriveQuery' && /^\s*SELECT\b/i.test(effect.plan.sql);
}

export async function preloadBindings(effects, env) {
  const loaded = { rateLimitAllowed: true };
  for (const effect of effects || []) {
    if (effect.kind === 'rateLimitCheck') {
      const binding = env?.[effect.binding];
      if (!binding?.limit) throw new Error(`Missing rate limiter binding ${effect.binding}`);
      const result = await binding.limit({ key: effect.key });
      loaded.rateLimitAllowed &&= result.success === true;
      if (!loaded.rateLimitAllowed) return loaded;
    } else if (effect.kind === 'd1Query' && isReadEffect(effect)) {
      const { database, sql, params } = effect.plan;
      try {
        const binding = env?.[database];
        if (!binding?.prepare) throw new Error(`Missing D1 binding ${database}`);
        const result = await binding.prepare(sql).bind(...(params || [])).all();
        if (result.success === false) throw new Error('D1 read failed');
        const row = result.results?.[0];
        if (database === 'INDEX') {
          loaded.d1IndexHit = { Ok: row ? { bytes: Number(row.value_size ?? 0) + Number(row.blob_size ?? 0), fallback: row.kind === 'fallback' } : null };
        } else if (row) {
          loaded.d1SavingsTotals = row;
        }
      } catch (error) {
        loaded.d1IndexError = String(error);
      }
    } else if (effect.kind === 'r2Op' && effect.op.op === 'get') {
      const binding = env?.[effect.op.bucket];
      if (!binding?.get) throw new Error(`Missing R2 binding ${effect.op.bucket}`);
      const object = await binding.get(effect.op.key);
      if (object) loaded.r2ObjectBytes = Array.from(new Uint8Array(await object.arrayBuffer()));
    } else if (effect.kind === 'hyperdriveQuery' && isReadEffect(effect)) {
      try {
        if (!env?.RELAY_DB?.query) throw new Error('Missing Hyperdrive query transport');
        const result = await env.RELAY_DB.query(effect.plan.sql, effect.plan.params || []);
        const rows = result.rows ?? result;
        if (effect.plan.table === 'upstream_api_pauses') loaded.hyperdrivePausedUntilMs = { Ok: rows[0]?.paused_until_ms ?? null };
        if (effect.plan.table === 'environment_links') {
          loaded.relayEnvironmentLinkActive = rows.length > 0;
          loaded.relayTargetBaseUrl = rows[0]?.endpoint_http_base_url;
        }
      } catch (error) {
        loaded.hyperdriveReadError = String(error);
      }
    }
  }
  return loaded;
}
