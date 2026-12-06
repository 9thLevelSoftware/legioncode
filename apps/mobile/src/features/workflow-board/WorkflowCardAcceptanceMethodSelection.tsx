import { useAtomValue } from "@effect/atom-react";
import {
  buildAcceptanceMethodSelectionInput,
  canSelectAcceptanceMethod,
  currentAcceptanceMethodSelection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardAcceptanceMethodSelection({
  card,
  environmentId,
  available,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly available: boolean;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const permitted = useAtomValue(
    workflowBoard.selectAcceptanceMethod.permissionAtom(environmentId),
  );
  const select = useAtomCommand(workflowBoard.selectAcceptanceMethod, {
    label: "workflow board select acceptance method",
    reportFailure: false,
  });
  const catalog = card.plan?.acceptanceMethodCatalog;
  const identity = card.acceptanceMethodCatalogIdentity;
  const canSelect = available && permitted && canSelectAcceptanceMethod(card);
  const kindLabel = {
    taskCheck: gt("Task check"),
    integrationCheck: gt("Integration check"),
    manual: gt("Manual"),
    external: gt("External"),
    assurance: gt("Component assurance"),
  };

  const choose = async (criterionId: string, methodId: string) => {
    if (!canSelect || pending) return;
    const input = buildAcceptanceMethodSelectionInput(card, criterionId, methodId, uuidv4());
    if (!input) return;
    setPending(true);
    setError(null);
    const result = await select({ environmentId, input });
    setPending(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(
        cause instanceof Error ? cause.message : gt("Could not select the acceptance method."),
      );
    }
  };

  if (!catalog?.length) return null;
  return (
    <ListSection title={gt("Acceptance method choices")}>
      <View className="gap-3 p-4">
        <Button
          label={expanded ? gt("Hide method choices") : gt("Inspect method choices")}
          tone="secondary"
          size="compact"
          onPress={() => setExpanded(!expanded)}
        />
        {expanded ? (
          <>
            {error ? <Notice tone="danger" message={error} /> : null}
            {catalog.map(({ criterionId, methods }) => {
              const criterion = card.spec.acceptanceCriteria.find(({ id }) => id === criterionId);
              const chosen = currentAcceptanceMethodSelection(card, criterionId);
              return (
                <View key={criterionId} className="gap-2">
                  <Text textRole="label">
                    {criterionId}
                    {criterion ? ` · ${criterion.text}` : ""}
                  </Text>
                  {chosen ? null : <Text textRole="footnote">{gt("Selection pending")}</Text>}
                  {methods.map((method) => {
                    const { id, kind, taskIds } = method;
                    const mapping = method.kind === "assurance" ? null : method.mapping;
                    const selected = chosen?.methodId === id;
                    const bound = identity?.methods.some(
                      (option) => option.criterionId === criterionId && option.methodId === id,
                    );
                    const procedure = mapping?.acceptanceProcedure;
                    const instructions =
                      procedure?.procedure ??
                      mapping?.procedure ??
                      mapping?.externalSource ??
                      mapping?.externalRef ??
                      (method.kind === "assurance"
                        ? method.assurance.expectedObservation
                        : undefined);
                    return (
                      <View key={id} className="gap-1">
                        <Text textRole="label">
                          {kindLabel[kind]} · {id}
                        </Text>
                        {selected ? <Text textRole="footnote">{gt("Selected")}</Text> : null}
                        {instructions ? <Text textRole="footnote">{instructions}</Text> : null}
                        {procedure ? (
                          <Text textRole="footnote">
                            <T>Expected observation</T>:{" "}
                            {procedure.expectedObservation.kind === "exitCode"
                              ? gt("Exit code zero")
                              : procedure.expectedObservation.text}
                          </Text>
                        ) : null}
                        {mapping?.checkIds?.length ? (
                          <Text textRole="footnote">{mapping.checkIds.join(" · ")}</Text>
                        ) : null}
                        {taskIds.length ? (
                          <Text textRole="footnote">{taskIds.join(" · ")}</Text>
                        ) : null}
                        {canSelect && bound && !selected ? (
                          <Button
                            label={gt("Choose method {methodId}", { methodId: id })}
                            size="compact"
                            tone="secondary"
                            disabled={pending}
                            onPress={() => void choose(criterionId, id)}
                          />
                        ) : null}
                      </View>
                    );
                  })}
                </View>
              );
            })}
          </>
        ) : null}
      </View>
    </ListSection>
  );
}
