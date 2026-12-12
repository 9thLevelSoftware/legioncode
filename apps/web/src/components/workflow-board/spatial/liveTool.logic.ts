export function spatialSourceRange(contents: string, line: number | undefined) {
  const lines = contents.split("\n");
  const index = Math.min(lines.length - 1, Math.max(0, Math.floor(line ?? 1) - 1));
  const start = lines.slice(0, index).reduce((offset, value) => offset + value.length + 1, 0);
  return { start, end: start + (lines[index]?.replace(/\r$/, "").length ?? 0) };
}

export function spatialTerminalIds(
  known: ReadonlyArray<string>,
  owned: ReadonlyArray<string>,
  closed: ReadonlyArray<string>,
) {
  const available = known.filter((id) => !closed.includes(id));
  const own = owned.filter((id) => !closed.includes(id));
  return [...new Set(own.length > 0 ? own : available.slice(0, 1))];
}
