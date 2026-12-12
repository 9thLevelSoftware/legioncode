import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

const require = createRequire(import.meta.url);
export async function buildWorkerPostgres(outputDirectory) {
  const { build } = await import(pathToFileURL(require.resolve('rolldown', { paths: [require.resolve('vite-plus')] })).href);
  await build({
    input: fileURLToPath(new URL('../../infra/relay/scripts/worker-postgres.mjs', import.meta.url)),
    external: /^node:/,
    platform: 'node',
    output: { file: path.join(outputDirectory, 'worker_postgres.mjs'), format: 'esm', minify: true },
  });
}
