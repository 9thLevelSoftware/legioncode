import { useAtomValue } from "@effect/atom-react";
import {
  PositiveInt,
  type EnvironmentId,
  type WorkflowCardDetail,
  type WorkflowDecisionGraphNode,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";

type Kind = WorkflowDecisionGraphNode["kind"] | "unclassified";
type Blocking = "unset" | "blocking" | "nonblocking";
type Decision = { readonly id: string; readonly prompt: string };
type DraftNode = Omit<WorkflowDecisionGraphNode, "kind" | "blocking"> & {
  readonly kind: Kind;
  readonly blocking: Blocking;
};

const kinds: readonly Kind[] = ["unclassified", "preference", "fact", "scope", "design"];
const blockingOptions: readonly Blocking[] = ["unset", "blocking", "nonblocking"];

function kindLabel(kind: Kind, gt: ReturnType<typeof useGT>) {
  switch (kind) {
    case "unclassified":
      return gt("Unclassified");
    case "preference":
      return gt("Preference");
    case "fact":
      return gt("Fact");
    case "scope":
      return gt("Scope");
    case "design":
      return gt("Design");
  }
}

function blockingLabel(value: Blocking, gt: ReturnType<typeof useGT>) {
  switch (value) {
    case "unset":
      return gt("Choose an approval requirement");
    case "blocking":
      return gt("Required before approval");
    case "nonblocking":
      return gt("Record without blocking approval");
  }
}

export function WorkflowBoardDecisionGraphEditor({
  environmentId,
  card,
}: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<{
    readonly revision: number;
    readonly nodes: readonly DraftNode[];
  } | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const read = useAtomValue(workflowBoard.decisionGraphPermissionAtom(environmentId));
  const operate = useAtomValue(workflowBoard.setDecisionGraph.permissionAtom(environmentId));
  const command = useAtomCommand(workflowBoard.setDecisionGraph, {
    label: "workflow board set decision graph",
    reportFailure: false,
  });
  const query = useEnvironmentQuery(
    open && read
      ? workflowBoard.decisionGraph({
          environmentId,
          input: { cardId: card.cardId, projectId: card.projectId },
        })
      : null,
  );
  const decisions = [
    ...new Map<string, Decision>([
      ...(card.cliImport?.decisionIds ?? []).map((id) => [id, { id, prompt: id }] as const),
      ...(card.exploration?.decisions ?? []).map(({ id, prompt }) => [id, { id, prompt }] as const),
    ]).values(),
  ];
  const record = query.data;
  const committed = record?.graph.nodes ?? [];
  const canEdit =
    operate &&
    query.isSuccess &&
    card.stage === "spec" &&
    card.specApprovalStatus !== "valid" &&
    decisions.length > 0;
  const stale = draft !== null && draft.revision !== card.revision;
  const valid =
    draft !== null &&
    draft.nodes.every((node) => node.kind !== "unclassified" && node.blocking !== "unset");
  if (!read || (decisions.length === 0 && !record)) return null;

  function startEditing() {
    setError(null);
    setDraft({
      revision: card.revision,
      nodes: decisions.map(({ id }) => {
        const prior = committed.find((node) => node.decisionId === id);
        return {
          decisionId: id,
          kind: prior?.kind ?? "unclassified",
          blocking: prior ? (prior.blocking ? "blocking" : "nonblocking") : "unset",
          prerequisiteIds: prior?.prerequisiteIds ?? [],
        };
      }),
    });
  }

  async function save() {
    if (draft === null || !canEdit || !valid || stale || pending) return;
    const nodes = draft.nodes.flatMap(({ kind, blocking, ...rest }) =>
      kind === "unclassified" || blocking === "unset"
        ? []
        : [{ ...rest, kind, blocking: blocking === "blocking" }],
    );
    setPending(true);
    setError(null);
    const result = await command({
      environmentId,
      input: {
        cardId: card.cardId,
        expectedRevision: PositiveInt.make(draft.revision),
        graph: { schemaVersion: "legioncode-decisions/v1", nodes },
      },
    });
    setPending(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(
        cause instanceof Error ? cause.message : gt("Could not save decision prerequisites."),
      );
      return;
    }
    setDraft(null);
    query.refresh();
  }

  return (
    <details
      className="rounded-lg border p-3 text-sm"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer font-medium">
        <T>Decision prerequisites</T>
      </summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          {error || query.error ? <p role="alert">{error ?? query.error}</p> : null}
          {query.isPending ? (
            <p role="status">
              <T>Loading decision prerequisites…</T>
            </p>
          ) : null}
          {stale ? (
            <p role="status">
              <T>The card changed. Reload before saving decision prerequisites.</T>
            </p>
          ) : null}
          {draft ? (
            <>
              {draft.nodes.map((node) => (
                <DecisionNodeEditor
                  key={node.decisionId}
                  node={node}
                  decisions={decisions}
                  disabled={stale || pending || !canEdit}
                  onChange={(next) =>
                    setDraft(
                      (previous) =>
                        previous && {
                          ...previous,
                          nodes: previous.nodes.map((row) =>
                            row.decisionId === node.decisionId ? next : row,
                          ),
                        },
                    )
                  }
                />
              ))}
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  disabled={!canEdit || !valid || stale || pending}
                  onClick={() => void save()}
                >
                  <T>Save decision prerequisites</T>
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={pending}
                  onClick={() => {
                    setDraft(null);
                    setError(null);
                    query.refresh();
                  }}
                >
                  <T>Discard prerequisite edits</T>
                </Button>
              </div>
            </>
          ) : (
            <>
              {record ? (
                <ul className="grid gap-2 text-xs">
                  {committed.map((node) => (
                    <li key={node.decisionId} className="break-words">
                      {node.decisionId} · {kindLabel(node.kind, gt)} ·{" "}
                      {blockingLabel(node.blocking ? "blocking" : "nonblocking", gt)}
                      {node.prerequisiteIds.length ? (
                        <p>
                          {gt("Requires {decisions}", {
                            decisions: node.prerequisiteIds.join(" · "),
                          })}
                        </p>
                      ) : null}
                    </li>
                  ))}
                </ul>
              ) : null}
              {canEdit ? (
                <div>
                  <Button type="button" size="sm" variant="outline" onClick={startEditing}>
                    <T>Edit decision prerequisites</T>
                  </Button>
                </div>
              ) : null}
            </>
          )}
        </div>
      ) : null}
    </details>
  );
}

function DecisionNodeEditor(props: {
  readonly node: DraftNode;
  readonly decisions: readonly Decision[];
  readonly disabled: boolean;
  readonly onChange: (next: DraftNode) => void;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const { node } = props;
  const decision = props.decisions.find((candidate) => candidate.id === node.decisionId);
  return (
    <details
      className="rounded-md border p-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer wrap-anywhere text-xs font-medium">
        {node.decisionId} · {decision?.prompt}
      </summary>
      {open ? (
        <fieldset className="mt-2 grid gap-2 text-xs" disabled={props.disabled}>
          <WorkflowBoardSelectField
            label={gt("Decision kind")}
            value={node.kind}
            options={kinds}
            labelFor={(kind) => kindLabel(kind, gt)}
            onChange={(kind) => props.onChange({ ...node, kind })}
          />
          <WorkflowBoardSelectField
            label={gt("Approval requirement")}
            value={node.blocking}
            options={blockingOptions}
            labelFor={(value) => blockingLabel(value, gt)}
            onChange={(blocking) => props.onChange({ ...node, blocking })}
          />
          {props.decisions
            .filter(({ id }) => id !== node.decisionId)
            .map(({ id, prompt }) => (
              <label key={id} className="flex items-center gap-2">
                <Checkbox
                  checked={node.prerequisiteIds.includes(id)}
                  onCheckedChange={(checked) =>
                    props.onChange({
                      ...node,
                      prerequisiteIds: checked
                        ? [...node.prerequisiteIds, id]
                        : node.prerequisiteIds.filter((entry) => entry !== id),
                    })
                  }
                />
                {gt("Requires {decision}", { decision: `${id} · ${prompt}` })}
              </label>
            ))}
        </fieldset>
      ) : null}
    </details>
  );
}
