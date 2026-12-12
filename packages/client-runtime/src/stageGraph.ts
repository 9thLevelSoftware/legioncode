import { isValidWorkbenchRelativePath } from "@legioncode/contracts";
import { isAcObservationStale, isCheckReceiptStale } from "./workflowBoard.ts";
import type {
  ArchitectureNode,
  ArchitectureImpact,
  ProductDesignSnapshot,
  ProductReleaseSnapshot,
  ProductTargetSnapshot,
  ThreadId,
  WorkflowBoardCardSummary,
  WorkflowBoardStage,
  WorkflowCardDetail,
  WorkflowCardId,
} from "@legioncode/contracts";

export interface StageNode {
  readonly id: string;
  readonly kind:
    | "release"
    | "feature"
    | "capability"
    | "requirement"
    | "journey"
    | "artifact"
    | "task"
    | "decision"
    | "criterion"
    | "agent"
    | "check"
    | "finding"
    | "file";
  readonly label: string;
  readonly detail?: string | undefined;
  readonly cardId?: WorkflowCardId | undefined;
  readonly threadId?: ThreadId | undefined;
  readonly ref?: string | undefined;
  readonly state?: string | undefined;
}

export interface StageEdge {
  readonly source: string;
  readonly target: string;
  readonly kind: string;
}

export function projectStageGraph(input: {
  readonly stage: WorkflowBoardStage;
  readonly targetDraft?: import("@legioncode/contracts").ProductTargetContent | undefined;
  readonly designDraft?: import("@legioncode/contracts").ProductDesignContent | undefined;
  readonly cards: readonly WorkflowBoardCardSummary[];
  readonly card?: WorkflowCardDetail | null;
  readonly product?: ProductTargetSnapshot | null;
  readonly release?: ProductReleaseSnapshot | null;
  readonly design?: ProductDesignSnapshot | null;
}) {
  const { stage, card, product, design } = input;
  const nodes = new Map<string, StageNode>();
  const edges = new Map<string, StageEdge>();
  function add(node: StageNode) {
    nodes.set(node.id, node);
  }
  function link(source: string, target: string, kind: string) {
    if (source !== target)
      edges.set(JSON.stringify([source, target, kind]), { source, target, kind });
  }
  const target =
    input.targetDraft ??
    (stage === "spec" ? product?.draft?.target : undefined) ??
    product?.accepted?.target ??
    product?.draft?.target;
  const covered = new Set(
    product?.coverage
      .filter((c) => !card || c.cardIds.includes(card.cardId))
      .map((c) => c.capabilityId),
  );
  const feature = (id: string) => "feature:" + id;
  for (const item of card ? [card] : input.cards) {
    add({
      id: feature(item.cardId),
      kind: "feature",
      cardId: item.cardId,
      label: item.title,
      detail: item.blockerSummary ?? item.currentTask ?? item.nextAction ?? undefined,
      state: item.status,
      ref: item.stage,
      threadId: item.activeThreadId ?? undefined,
    });
    if (!card && stage === "execute" && item.activeThreadId) {
      const id = "agent:" + item.activeThreadId;
      add({
        id,
        kind: "agent",
        threadId: item.activeThreadId,
        cardId: item.cardId,
        label: item.title,
        detail: item.currentTask ?? undefined,
        state: item.status,
      });
      link(feature(item.cardId), id, "runs");
    }
  }
  if (!card || stage === "spec" || stage === "plan") {
    for (const cap of target?.capabilities ?? []) {
      if (!card || covered.has(cap.id))
        add({
          id: "capability:" + cap.id,
          kind: "capability",
          label: cap.title,
          detail: cap.outcome,
          ref: cap.id,
        });
    }
    for (const coverage of product?.coverage ?? [])
      for (const id of coverage.cardIds)
        link("capability:" + coverage.capabilityId, feature(id), "covers");
  }
  if (stage === "spec" || stage === "plan") {
    if (stage === "spec")
      for (const journey of target?.journeys ?? []) {
        if (card && !journey.capabilityIds.some((id) => covered.has(id))) continue;
        add({
          id: "journey:" + journey.id,
          kind: "journey",
          label: journey.title,
          detail: journey.successfulOutcome,
          ref: journey.id,
        });
        for (const id of journey.capabilityIds)
          link("journey:" + journey.id, "capability:" + id, "uses");
      }
    for (const req of target?.requirements ?? []) {
      if (card && !covered.has(req.capabilityId)) continue;
      add({
        id: "requirement:" + req.id,
        kind: "requirement",
        label: req.statement,
        detail: req.expectedObservation,
        ref: req.id,
      });
      link("capability:" + req.capabilityId, "requirement:" + req.id, "requires");
      for (const d of req.decisionLinks ?? [])
        if (card?.cardId === d.cardId)
          link("requirement:" + req.id, "decision:" + d.decisionId, "governs");
    }
  }
  const candidate = input.release?.currentCandidate;
  if (stage === "ship" && candidate && !card) {
    const id = "release:" + candidate.candidateId;
    add({
      id,
      kind: "release",
      label: candidate.content.title,
      detail: candidate.blockers[0] ?? candidate.content.destination,
      state: !candidate.baselineCurrent
        ? "stale"
        : candidate.blockers.length
          ? "blocked"
          : candidate.scopeVerified
            ? "verified"
            : "pending",
    });
    for (const cap of candidate.content.capabilityIds) link("capability:" + cap, id, "includes");
    const accepted = new Set(candidate.content.acceptedChangeReceiptIds);
    for (const receipt of input.release?.eligibleAcceptedChanges ?? []) {
      if (accepted.has(receipt.id)) link(feature(receipt.cardId), id, "includes");
    }
    for (const criterion of candidate.content.criteria) {
      const latest = candidate.observations.findLast(
        (o) => o.input.criterionId === criterion.id && o.input.kind === "verification",
      );
      const check = "release-check:" + criterion.id;
      add({
        id: check,
        kind: "check",
        label: criterion.expectedObservation,
        detail: latest?.input.observationSummary || criterion.procedure,
        state: !candidate.baselineCurrent
          ? "stale"
          : latest?.input.boundary === "simulated"
            ? "simulated"
            : (latest?.input.result ?? "pending"),
      });
      link(id, check, "checks");
    }
  }
  if (stage === "plan") {
    const revision = design?.draft ?? design?.accepted;
    for (const a of input.designDraft?.artifacts ?? revision?.content.artifacts ?? []) {
      add({
        id: "artifact:" + a.id,
        kind: "artifact",
        label: a.title,
        detail: a.kind,
        ref: a.id,
        state: input.designDraft ? "draft" : revision?.status,
      });
      for (const id of a.requirementIds) link("requirement:" + id, "artifact:" + a.id, "design");
      for (const id of a.dependsOnArtifactIds ?? [])
        link("artifact:" + id, "artifact:" + a.id, "depends");
      for (const path of new Set([
        ...(a.sourceInputs ?? []).map((input) => input.path),
        ...a.sourceRefs.filter(isValidWorkbenchRelativePath),
      ])) {
        add({
          id: "file:" + path,
          kind: "file",
          label: path.split("/").at(-1) ?? path,
          detail: path,
          ref: path,
        });
        link("artifact:" + a.id, "file:" + path, "source");
      }
    }
  }
  if (card) {
    const root = feature(card.cardId);
    if (stage === "spec")
      for (const d of card.exploration?.decisions ?? []) {
        add({
          id: "decision:" + d.id,
          kind: "decision",
          label: d.prompt,
          detail: d.answer ?? d.recommendation ?? undefined,
          state: d.status,
          ref: d.id,
        });
        link(root, "decision:" + d.id, "asks");
        for (const id of d.dependsOn ?? []) link("decision:" + id, "decision:" + d.id, "depends");
      }
    if (stage !== "execute")
      for (const c of card.spec.acceptanceCriteria) {
        const observation = card.acObservations?.find((o) => o.criterionId === c.id);
        add({
          id: "criterion:" + c.id,
          kind: "criterion",
          label: c.text,
          ref: c.id,
          state:
            stage === "ship"
              ? observation &&
                (observation.staleReason ||
                  isAcObservationStale(
                    observation,
                    card.shipReadiness?.productSnapshotDigest ?? null,
                  ))
                ? "stale"
                : observation?.status
              : c.priority,
          detail:
            stage === "ship" ? (observation?.observationNote ?? undefined) : c.notApplicableWhen,
        });
        link(root, "criterion:" + c.id, "acceptance");
      }
    if (stage !== "spec") {
      for (const task of card.tasks ?? card.plan?.tasks ?? []) {
        const execution = card.taskExecutions?.find((e) => e.taskId === task.taskId);
        const id = "task:" + task.taskId;
        add({
          id,
          kind: "task",
          ref: task.taskId,
          label: task.title,
          detail: task.testingIntent?.behavior ?? undefined,
          state: execution?.status ?? task.status,
        });
        const deps = [...(task.dependsOn ?? []), ...(task.blockedBy ?? [])];
        if (!deps.length || task.parentId)
          link(task.parentId ? "task:" + task.parentId : root, id, "contains");
        for (const dep of deps) link("task:" + dep, id, "depends");
        for (const dep of task.blocks ?? []) link(id, "task:" + dep, "depends");
        for (const path of task.filesAllowed) {
          add({
            id: "file:" + path,
            kind: "file",
            label: path.split("/").at(-1) ?? path,
            detail: path,
            ref: path,
          });
          link(id, "file:" + path, "scope");
        }
      }
      for (const check of card.checks ?? card.plan?.checks ?? []) {
        const receipt = card.checkReceipts?.find((r) => r.checkId === check.id);
        add({
          id: "check:" + check.id,
          kind: "check",
          label: check.description || check.argv.join(" "),
          ref: check.id,
          state:
            receipt &&
            (receipt.staleReason ||
              isCheckReceiptStale(receipt, card.shipReadiness?.productSnapshotDigest ?? null))
              ? "stale"
              : receipt?.status,
          detail: receipt?.staleReason ?? check.argv.join(" "),
        });
        link(check.ownerTaskId ? "task:" + check.ownerTaskId : root, "check:" + check.id, "checks");
        if (check.criterionId)
          link("check:" + check.id, "criterion:" + check.criterionId, "verifies");
      }
      for (const mapping of card.acMappings ?? card.plan?.acMappings ?? [])
        for (const id of mapping.checkIds ?? [])
          link("check:" + id, "criterion:" + mapping.criterionId, "verifies");
      if (stage === "ship")
        for (const finding of card.reviewReport?.findings ?? []) {
          add({
            id: "finding:" + finding.id,
            kind: "finding",
            ref: finding.id,
            label: finding.message,
            detail: finding.file ?? undefined,
            state: finding.disposition,
          });
          link(
            finding.criterionId ? "criterion:" + finding.criterionId : root,
            "finding:" + finding.id,
            "review",
          );
        }
    }
    if (stage === "execute")
      for (const exec of card.taskExecutions ?? []) {
        if (!exec.threadId) continue;
        const id = "agent:" + exec.threadId;
        add({
          id,
          kind: "agent",
          threadId: exec.threadId,
          label: exec.branch ?? exec.taskId,
          detail: exec.lastError ?? exec.worktreePath ?? undefined,
          state: exec.status,
        });
        link("task:" + exec.taskId, id, "runs");
      }
    for (const run of card.stageRuns) {
      if (!run.threadId || run.stage !== (stage === "ship" ? "review" : stage)) continue;
      const id = "agent:" + run.threadId;
      add({
        id,
        kind: "agent",
        threadId: run.threadId,
        ref: run.id,
        label: run.branch || run.taskId || card.title,
        detail: run.lastError ?? run.worktreePath ?? undefined,
        state: run.status,
      });
      link(run.taskId ? "task:" + run.taskId : root, id, "runs");
    }
  }
  return {
    nodes: [...nodes.values()],
    edges: [...edges.values()].filter((e) => nodes.has(e.source) && nodes.has(e.target)),
  };
}

export function sourceImpactState(paths: readonly string[], impact: ArchitectureImpact | null) {
  const changed = new Set(impact?.changedNodeIds);
  const affected = new Set(impact?.affectedNodeIds);
  function withParents(ids: Set<string>, path: string) {
    ids.add("file:" + path);
    let end = path.indexOf("/");
    while (end > 0) {
      ids.add("component:" + path.slice(0, end));
      end = path.indexOf("/", end + 1);
    }
  }
  for (const path of paths) withParents(changed, path);
  for (const id of impact?.affectedNodeIds ?? []) {
    if (id.startsWith("file:")) withParents(affected, id.slice(5));
  }
  return (node: Pick<ArchitectureNode, "id">) =>
    changed.has(node.id) ? "changed" : affected.has(node.id) ? "affected" : undefined;
}
