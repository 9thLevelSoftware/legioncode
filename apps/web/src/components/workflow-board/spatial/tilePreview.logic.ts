import type { StageEdge } from "@legioncode/client-runtime/stage-graph";
import type {
  TileOperation,
  TileProposal,
  TileRef,
  WorkflowBoardStage,
} from "@legioncode/contracts";
import type { Item } from "./stageCanvas.logic";

export function tileReference(item: Item, cardId: string | null): TileRef {
  if (item.kind === "code") return { kind: "code", id: item.id, ...(cardId ? { cardId } : {}) };
  if (item.id.startsWith("release-check:")) return { kind: "release-check", id: item.id.slice(14) };
  return {
    kind: item.kind,
    id: item.id.slice(item.kind.length + 1),
    ...(cardId && ["task", "criterion", "decision", "check", "finding"].includes(item.kind)
      ? { cardId }
      : {}),
  };
}

export function tileDestination(change: TileOperation) {
  const ref =
    change.relation === "scope" || change.relation === "source"
      ? (change.source ?? change.target)
      : change.target;
  const stage: WorkflowBoardStage =
    change.relation === "verifies" || ["task", "artifact"].includes(ref.kind) ? "plan" : "spec";
  return { stage, cardId: ref.cardId ?? null, id: ref.kind + ":" + ref.id };
}

export function tilePreview(
  proposal: TileProposal | undefined,
  stage: WorkflowBoardStage,
  cardId: string | null,
  existing: readonly StageEdge[],
) {
  const nodes = new Map<string, { added: boolean; label: string | undefined; kind: string }>();
  const edges: (StageEdge & { removing: boolean })[] = [];
  const prior = new Map<string, StageEdge>();
  const key = (edge: StageEdge) => JSON.stringify([edge.source, edge.target, edge.kind]);
  if (proposal) for (const e of existing) prior.set(key(e), e);
  const here = (r: TileRef) => !r.cardId || r.cardId === cardId;
  function link(a: TileRef, b: TileRef, kind: string, removing = false) {
    if (!here(a) || !here(b)) return;
    const edge = { source: a.kind + ":" + a.id, target: b.kind + ":" + b.id, kind };
    if (removing || !prior.has(key(edge))) edges.push({ ...edge, removing });
    if (b.kind === "file" && !removing && !prior.has(key(edge)))
      nodes.set(edge.target, { added: true, label: b.id, kind: b.kind });
  }
  function replace(
    owner: TileRef,
    kind: string,
    otherKind: string,
    values: unknown,
    incoming = false,
  ) {
    if (!Array.isArray(values)) return;
    const id = owner.kind + ":" + owner.id;
    const ids = new Set(values.filter((v): v is string => typeof v === "string"));
    for (const e of existing) {
      if (e.kind !== kind || (incoming ? e.target : e.source) !== id) continue;
      const other = incoming ? e.source : e.target;
      if (!ids.has(other.slice(otherKind.length + 1))) edges.push({ ...e, removing: true });
    }
    for (const value of ids) {
      const other = { kind: otherKind, id: value };
      if (incoming) link(other, owner, kind);
      else link(owner, other, kind);
    }
  }
  for (const op of proposal?.operations ?? []) {
    const { source, target, relation, fields } = op;
    if (!here(target) || (target.kind === "feature" && cardId && target.id !== cardId)) continue;
    if (source && relation) {
      if (relation === "requires" && op.op === "connect")
        replace(target, relation, "capability", [source.id], true);
      else link(source, target, relation, op.op === "disconnect");
      continue;
    }
    if (
      tileDestination(op).stage !== stage &&
      !(
        stage === "plan" &&
        (target.kind === "criterion" ||
          target.kind === "requirement" ||
          target.kind === "capability" ||
          target.kind === "feature")
      )
    )
      continue;
    const id = target.kind + ":" + target.id;
    const label = fields?.title ?? fields?.statement ?? fields?.text;
    nodes.set(id, {
      added: op.op === "create" || nodes.get(id)?.added === true,
      label: typeof label === "string" ? label : nodes.get(id)?.label,
      kind: target.kind,
    });
    if (target.cardId && op.op === "create")
      link(
        { kind: "feature", id: target.cardId },
        target,
        target.kind === "task" ? "contains" : "acceptance",
      );
    if (typeof fields?.capabilityId === "string")
      replace(target, "requires", "capability", [fields.capabilityId], true);
    replace(target, "design", "requirement", fields?.requirementIds, true);
    replace(target, "uses", "capability", fields?.capabilityIds);
    replace(target, "scope", "file", fields?.filesAllowed);
    replace(target, "source", "file", fields?.sourceRefs);
  }
  return { nodes, edges };
}
