export function runWithCleanup<T>(run: () => Promise<T>, cleanup: () => void): Promise<T> {
  return run().finally(cleanup);
}
