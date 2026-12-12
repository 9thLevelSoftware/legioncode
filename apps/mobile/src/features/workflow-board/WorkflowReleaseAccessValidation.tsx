import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProductReleaseCandidate,
  ProductReleaseObservationInput,
  ProductReleaseSnapshot,
  ProjectId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";
import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { SegmentedControl } from "../../components/ui/SegmentedControl";
import { uuidv4 } from "../../lib/uuid";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

type Props = {
  readonly available: boolean;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly snapshot: Pick<ProductReleaseSnapshot, "projectId" | "revision" | "currentBaselineId">;
  readonly candidate: Pick<
    ProductReleaseCandidate,
    "candidateId" | "digest" | "baselineId" | "baselineCurrent" | "content"
  >;
  readonly criterionId: string;
};
export function WorkflowReleaseAccessValidation(props: Props) {
  const criterion = props.candidate.content.criteria.find((row) => row.id === props.criterionId);
  if (!props.available || !criterion?.accessSetup) return null;
  const key = JSON.stringify([
    props.environmentId,
    props.projectId,
    props.snapshot.projectId,
    props.snapshot.revision,
    props.snapshot.currentBaselineId,
    props.candidate.candidateId,
    props.candidate.digest,
    props.candidate.baselineId,
    props.candidate.baselineCurrent,
    props.candidate.content.artifactIdentity,
    props.candidate.content.sourceIdentity,
    props.candidate.content.destination,
    criterion,
  ]);
  return <AccessValidationEditor key={key} {...props} setup={criterion.accessSetup} />;
}
function AccessValidationEditor(
  props: Props & {
    readonly setup: NonNullable<
      ProductReleaseCandidate["content"]["criteria"][number]["accessSetup"]
    >;
  },
) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.releaseReadPermissionAtom(props.environmentId));
  const permitted = useAtomValue(
    workflowBoard.applyReleaseCommand.permissionAtom(props.environmentId),
  );
  const command = useAtomCommand(workflowBoard.applyReleaseCommand, {
    label: "workflow board record access validation",
    reportFailure: false,
  });
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [recorded, setRecorded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [boundary, setBoundary] = useState<
    ProductReleaseObservationInput["boundary"] | "unselected"
  >("unselected");
  const [result, setResult] = useState<ProductReleaseObservationInput["result"]>("pending");
  const [summary, setSummary] = useState("");
  const [limitations, setLimitations] = useState("");
  const inFlight = useRef(false);
  const attempt = useRef<{ key: string; commandId: string } | null>(null);
  const current =
    props.snapshot.projectId === props.projectId &&
    props.snapshot.currentBaselineId === props.candidate.baselineId &&
    props.candidate.baselineCurrent;
  const canAct = canRead && permitted && current;
  const ready =
    canAct &&
    !pending &&
    boundary !== "unselected" &&
    summary.trim() !== "" &&
    limitations.trim() !== "";
  async function save() {
    if (!ready || inFlight.current) return;
    const input = {
      projectId: props.projectId,
      expectedRevision: props.snapshot.revision,
      expectedBaselineId: props.snapshot.currentBaselineId,
      action: {
        type: "recordObservation" as const,
        candidateId: props.candidate.candidateId,
        candidateDigest: props.candidate.digest,
        observation: {
          kind: "accessValidation" as const,
          criterionId: props.criterionId,
          integratedReceiptIds: [],
          artifactIdentity: props.candidate.content.artifactIdentity,
          sourceIdentity: props.candidate.content.sourceIdentity,
          destination: props.candidate.content.destination,
          procedure: props.setup.validationProcedure,
          boundary,
          result,
          observationSummary: summary,
          limitations,
        },
      },
    };
    const key = JSON.stringify(input);
    if (attempt.current?.key !== key) attempt.current = { key, commandId: uuidv4() };
    inFlight.current = true;
    setPending(true);
    setError(null);
    const currentAttempt = attempt.current;
    return runWithCleanup(
      async () => {
        const response = await command({
          environmentId: props.environmentId,
          input: { ...input, commandId: currentAttempt.commandId },
        });
        if (response._tag === "Success") {
          setOpen(false);
          setRecorded(true);
        } else
          setError(
            workflowBoardErrorMessage(Cause.squash(response.cause), messages) ??
              gt("Could not record access validation."),
          );
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }
  return (
    <View className="gap-2">
      <Button
        label={gt("Record access validation")}
        tone="secondary"
        size="compact"
        disabled={!canAct || pending}
        onPress={() => {
          if (canAct && !pending) {
            setOpen(!open);
            setRecorded(false);
            setError(null);
          }
        }}
      />
      {recorded ? (
        <Text textRole="caption">
          <T>Access observation recorded. Check the current access status before continuing.</T>
        </Text>
      ) : null}
      {error ? <Notice tone="danger" message={error} /> : null}
      {open ? (
        <View className="gap-2 rounded border border-border p-3">
          <Text textRole="caption" selectable>
            <T>Artifact identity</T>: {props.candidate.content.artifactIdentity}
          </Text>
          <Text textRole="caption" selectable>
            <T>Source identity</T>: {props.candidate.content.sourceIdentity}
          </Text>
          <Text textRole="caption" selectable>
            <T>Destination</T>: {props.candidate.content.destination}
          </Text>
          <Text textRole="caption" selectable>
            <T>Access validation procedure</T>: {props.setup.validationProcedure}
          </Text>
          <Text textRole="caption">
            <T>Use references, not secret values.</T>
          </Text>
          <Text textRole="label">
            <T>Observation boundary</T>
          </Text>
          <SegmentedControl
            options={[
              { value: "unselected", label: gt("Not selected") },
              { value: "real", label: gt("Real") },
              { value: "simulated", label: gt("Simulated") },
            ]}
            selected={boundary}
            onSelect={(value) => {
              if (canAct && !pending) setBoundary(value);
            }}
          />
          <Text textRole="caption">
            <T>Simulated observations do not validate access.</T>
          </Text>
          <Text textRole="label">
            <T>Observed result</T>
          </Text>
          <SegmentedControl
            options={[
              { value: "pending", label: gt("Pending") },
              { value: "passed", label: gt("Passed") },
              { value: "failed", label: gt("Failed") },
            ]}
            selected={result}
            onSelect={(value) => {
              if (canAct && !pending) setResult(value);
            }}
          />
          <AppTextInput
            accessibilityLabel={gt("Access observation")}
            value={summary}
            editable={canAct && !pending}
            onChangeText={setSummary}
            multiline
          />
          <AppTextInput
            accessibilityLabel={gt("Observation limitations")}
            value={limitations}
            editable={canAct && !pending}
            onChangeText={setLimitations}
            multiline
          />
          <Button
            label={gt("Save access observation")}
            disabled={!ready}
            loading={pending}
            onPress={() => void save()}
          />
          <Button
            label={gt("Cancel")}
            tone="secondary"
            disabled={pending}
            onPress={() => setOpen(false)}
          />
        </View>
      ) : null}
    </View>
  );
}
