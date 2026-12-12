export interface MobileMapNode {
  readonly id: string;
  readonly label: string;
  readonly detail?: string;
  readonly state?: string;
}
export interface MobileMapEdge {
  readonly id?: string;
  readonly kind?: string;
  readonly source: string;
  readonly target: string;
}

export function layoutMobileMap(nodes: readonly MobileMapNode[], edges: readonly MobileMapEdge[]) {
  const ids = new Set(nodes.map((node) => node.id));
  const levels = new Map<string, number>();
  const incoming = new Set<string>();
  const outgoing = new Map<string, string[]>();
  for (const edge of edges) {
    const source = edge.source;
    if (!ids.has(source) || !ids.has(edge.target)) continue;
    incoming.add(edge.target);
    const targets = outgoing.get(source) ?? [];
    targets.push(edge.target);
    outgoing.set(source, targets);
  }
  const roots = nodes.filter((node) => !incoming.has(node.id));
  const queue = (roots.length ? roots : nodes.slice(0, 1)).map((node) => ({
    id: node.id,
    level: 0,
  }));
  for (let index = 0; index < queue.length; index++) {
    const current = queue[index]!;
    if (levels.has(current.id) || !ids.has(current.id)) continue;
    levels.set(current.id, current.level);
    for (const target of outgoing.get(current.id) ?? []) {
      if (!levels.has(target)) {
        queue.push({ id: target, level: current.level + 1 });
      }
    }
  }
  const rows = new Map<number, number>();
  const positioned = nodes.map((node) => {
    const level = levels.get(node.id) ?? 0;
    const row = rows.get(level) ?? 0;
    rows.set(level, row + 1);
    return { ...node, x: 20 + level * 236, y: 20 + row * 112 };
  });
  return {
    nodes: positioned,
    width: Math.max(340, ...positioned.map((node) => node.x + 228)),
    height: Math.max(280, ...positioned.map((node) => node.y + 104)),
  };
}

export function mobileStageForRoute(stage?: string) {
  if (stage === "completed") return "ship";
  if (stage === "plan" || stage === "execute" || stage === "ship") return stage;
  return "spec";
}
