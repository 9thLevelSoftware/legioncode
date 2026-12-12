import { useAtomValue } from "@effect/atom-react";
import { projectStageGraph, type StageNode } from "@legioncode/client-runtime/stage-graph";
import {
  WorkflowBoardNonGitArtifactKey,
  type WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import { useState } from "react";
import { workflowBoard } from "../../../state/workflowBoard";
import { randomUUID } from "../../../lib/utils";
import { useFeatureDraft, useWorkflowBoardAuthoringDrafts } from "../WorkflowBoardAuthoringDrafts";
import { buildPlanDraft } from "../WorkflowBoardPlanEditor";
import { buildSpecDraft } from "../WorkflowBoardSpecEditor";
import { EMPTY_DESIGN } from "../WorkflowBoardDesignEditor";
import {
  parseAcceptanceCriteriaLines,
  formatAcceptanceCriteriaLines,
  isSafeWorkflowBoardNonGitPath,
} from "../workflowBoard.logic";
import type { StageWorkspaceProps } from "./StageWorkspace";
import { canConnect, editDependency, type Item } from "./stageCanvas.logic";

export function useStageDraft(props: StageWorkspaceProps) {
  const { environmentId, projectId, stage, card, design, product } = props;
  const canPlan = useAtomValue(workflowBoard.updatePlan.permissionAtom(environmentId));
  const canSpec = useAtomValue(workflowBoard.updateSpec.permissionAtom(environmentId));
  const canDesign = useAtomValue(workflowBoard.applyDesignCommand.permissionAtom(environmentId));
  const canProduct = useAtomValue(workflowBoard.applyProductCommand.permissionAtom(environmentId));
  const {
    design: editing,
    setDesign,
    product: local,
    features,
    setProduct,
  } = useWorkflowBoardAuthoringDrafts(environmentId, projectId);
  const [plan, setPlan] = useFeatureDraft(environmentId, projectId, card?.cardId ?? "", "plan");
  const [spec, setSpec] = useFeatureDraft(environmentId, projectId, card?.cardId ?? "", "spec");
  const [undo, setUndo] = useState<{ run: () => void; draft: object } | null>(null);
  const criteria =
    card && spec
      ? parseAcceptanceCriteriaLines(
          spec.acceptanceText,
          card.spec.acceptanceCriteria.map((c) => c.id),
        )
      : (card?.spec.acceptanceCriteria ?? []);
  const content =
    editing?.content ?? design?.draft?.content ?? design?.accepted?.content ?? EMPTY_DESIGN;
  const target = local?.dirty
    ? local.target
    : (product?.draft?.target ?? product?.accepted?.target);
  const tasks = plan?.tasks ?? card?.plan?.tasks ?? card?.tasks ?? [];
  const persisted = projectStageGraph(props);
  const graph = projectStageGraph({
    ...props,
    cards: props.cards.map((item) => {
      const title = features[item.cardId]?.spec?.title;
      return title === undefined ? item : { ...item, title };
    }),
    card: card
      ? {
          ...card,
          ...(spec
            ? { title: spec.title, spec: { ...card.spec, acceptanceCriteria: criteria } }
            : {}),
          ...(stage === "plan" && plan
            ? { tasks, checks: plan.checks, acMappings: plan.acMappings }
            : {}),
        }
      : null,
    designDraft: editing?.content,
    targetDraft: stage === "spec" || local?.dirty ? target : undefined,
  });
  const allowed = (kind: Item["kind"]) => {
    switch (kind) {
      case "criterion":
      case "feature":
        return (
          stage === "spec" && canSpec && !!card && (!spec || spec.baseRevision === card.revision)
        );
      case "task":
        return (
          stage === "plan" && canPlan && !!card && (!plan || plan.baseRevision === card.revision)
        );
      case "artifact":
        return (
          stage === "plan" &&
          canDesign &&
          !!design?.currentBaselineId &&
          (!editing || editing.version.revision === design.revision)
        );
      case "capability":
      case "journey":
      case "requirement":
        return (
          stage === "spec" &&
          canProduct &&
          !!product &&
          !!target &&
          (!local?.dirty || local.version.revision === product.revision)
        );
      default:
        return false;
    }
  };
  function changeTasks(next: readonly WorkflowBoardTaskContract[]) {
    if (!card || !allowed("task")) return;
    const draft = { ...(plan ?? buildPlanDraft(card)), tasks: next };
    setUndo({ run: () => setPlan(plan), draft });
    setPlan(draft);
  }
  function changeArtifacts(artifacts: typeof content.artifacts) {
    if (!design || !allowed("artifact")) return;
    const draft = {
      version: editing?.version ?? {
        revision: design.revision,
        currentBaselineId: design.currentBaselineId,
      },
      content: { ...content, artifacts },
    };
    setUndo({ run: () => setDesign(editing), draft });
    setDesign(draft);
  }
  function edit(kind: Item["kind"], label: string, ref?: string, path?: string) {
    if (!allowed(kind) || !label.trim()) return;
    const value = label.trim();
    if (kind === "task") {
      if (ref) {
        changeTasks(tasks.map((t) => (t.taskId === ref ? { ...t, title: value } : t)));
        return;
      }
      if (!path || !isSafeWorkflowBoardNonGitPath(path)) return;
      let i = tasks.length + 1;
      const taskIds = new Set(tasks.map((task) => task.taskId));
      while (taskIds.has("TSK-" + i)) i += 1;
      const taskId = "TSK-" + i;
      changeTasks([
        ...tasks,
        {
          taskId,
          id: taskId,
          title: value,
          testingMethod: "test-first",
          filesAllowed: [WorkflowBoardNonGitArtifactKey.make(path)],
          blockedBy: [],
          blocks: [],
        },
      ]);
    } else if (kind === "artifact") {
      changeArtifacts(
        ref
          ? content.artifacts.map((a) => (a.id === ref ? { ...a, title: value } : a))
          : [
              ...content.artifacts,
              {
                id: randomUUID(),
                title: value,
                kind: "document",
                content: "",
                sourceRefs: path ? [path] : [],
                requirementIds: [],
              },
            ],
      );
    } else if ((kind === "criterion" || kind === "feature") && card) {
      let i = criteria.length + 1;
      const criterionIds = new Set(criteria.map((criterion) => criterion.id));
      while (criterionIds.has("AC-" + i)) i += 1;
      const next = ref
        ? criteria.map((c) => (c.id === ref ? { ...c, text: value } : c))
        : [...criteria, { id: "AC-" + i, text: value }];
      const draft = {
        ...(spec ?? buildSpecDraft(card)),
        ...(kind === "feature"
          ? { title: value }
          : { acceptanceText: formatAcceptanceCriteriaLines(next) }),
      };
      setUndo({ run: () => setSpec(spec), draft });
      setSpec(draft);
    } else if (target && product && ref) {
      const draft = {
        dirty: true,
        version: { revision: product.revision, baselineId: product.accepted?.baselineId ?? null },
        target: {
          ...target,
          capabilities: target.capabilities.map((c) =>
            kind === "capability" && c.id === ref ? { ...c, title: value } : c,
          ),
          journeys: target.journeys.map((j) =>
            kind === "journey" && j.id === ref ? { ...j, title: value } : j,
          ),
          requirements: target.requirements.map((r) =>
            kind === "requirement" && r.id === ref ? { ...r, statement: value } : r,
          ),
        },
      };
      setUndo({ run: () => setProduct(local), draft });
      setProduct(draft);
    }
  }
  function connect(a: StageNode, b: StageNode, remove = false) {
    if (
      !a.ref ||
      !b.ref ||
      !allowed(a.kind) ||
      a.kind !== b.kind ||
      (!remove && !canConnect(a, b, graph.edges))
    )
      return;
    const from = a.ref;
    if (a.kind === "task") changeTasks(editDependency(tasks, from, b.ref, remove));
    if (a.kind === "artifact" && props.artifactDependencies)
      changeArtifacts(
        content.artifacts.map((x) =>
          x.id === b.ref
            ? {
                ...x,
                dependsOnArtifactIds: remove
                  ? (x.dependsOnArtifactIds ?? []).filter((d) => d !== from)
                  : [...(x.dependsOnArtifactIds ?? []), from],
              }
            : x,
        ),
      );
  }
  const dirty =
    stage === "plan" ? !!plan || !!editing : stage === "spec" && (!!spec || local?.dirty);
  return {
    graph,
    persisted,
    edit,
    connect,
    allowed,
    dirty,
    plan,
    spec,
    editing,
    productDirty: local?.dirty,
    undo:
      undo && dirty && [spec, plan, editing, local].some((d) => d === undo.draft)
        ? () => {
            undo.run();
            setUndo(null);
          }
        : null,
  };
}
