import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  type EnvironmentId,
  type AcceptanceMethodOption,
  type WorkflowBoardCliIntegrationCatalogDraft,
  type WorkflowBoardCliLocalMethodFacts,
  type WorkflowBoardCliMethodCatalogDraft,
  type WorkflowBoardCliMixedCatalogDraft,
  type WorkflowBoardPlannedCheck,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Textarea } from "../ui/textarea";
import type { DraftMethodCatalogEntry } from "./WorkflowBoardMethodOptionsEditor";

import { mixedAssuranceFactsAreCurrent } from "./workflowBoardCliBoundMethod.logic";

type LocalDraft = {
  readonly observed: boolean;
  readonly noFixtures: boolean;
  readonly fixtureText: string;
  readonly externalSource: string;
  readonly checkProcedure: string;
};

const EXIT_CODE_ZERO_DESCRIPTION = "exit code 0";

const EMPTY_LOCAL_DRAFT: LocalDraft = {
  observed: false,
  noFixtures: false,
  fixtureText: "",
  externalSource: "",
  checkProcedure: "",
};

function fixtureList(input: LocalDraft) {
  return input.noFixtures
    ? []
    : input.fixtureText
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean);
}

export function WorkflowBoardCliMethodAuthoring(props: {
  readonly source:
    | WorkflowBoardCliMethodCatalogDraft
    | WorkflowBoardCliIntegrationCatalogDraft
    | WorkflowBoardCliMixedCatalogDraft;
  readonly boundAssurance?: Extract<AcceptanceMethodOption, { kind: "assurance" }> | undefined;
  readonly disabled: boolean;
  readonly onUseCatalog: (
    catalog: readonly DraftMethodCatalogEntry[],
    checks?: readonly WorkflowBoardPlannedCheck[],
  ) => void;
}) {
  const gt = useGT();
  const [facts, setFacts] = useState<Record<string, LocalDraft>>({});
  const criteria = props.source.criteria.map((criterion) => ({
    criterion,
    methods: criterion.methods.map((method) => {
      const key = JSON.stringify([criterion.criterionId, method.id]);
      const local = facts[key] ?? EMPTY_LOCAL_DRAFT;
      const automated = method.kind === "integrationCheck" || method.kind === "taskCheck";
      const expected =
        typeof method.expectedObservation === "string"
          ? { kind: "observation" as const, text: method.expectedObservation }
          : method.expectedObservation;
      const argv = "argv" in method ? method.argv : undefined;
      const taskId = "taskId" in method ? method.taskId : undefined;
      const procedure = "procedure" in method ? method.procedure : undefined;
      return {
        method,
        key,
        local,
        fixtures: fixtureList(local),
        automated,
        argv,
        taskId,
        procedure,
        expected,
      };
    }),
  }));
  const ready =
    criteria.length > 0 &&
    criteria.every(
      ({ methods }) =>
        methods.length > 0 &&
        methods.every(
          ({ local, fixtures, method, automated, argv, taskId, procedure, expected }) =>
            method.kind === "assurance"
              ? props.boundAssurance?.id === method.id
              : local.observed &&
                (automated
                  ? local.noFixtures &&
                    local.checkProcedure.trim().length > 0 &&
                    argv !== undefined &&
                    expected.kind !== "observation" &&
                    (method.kind !== "taskCheck" || taskId !== undefined)
                  : procedure !== undefined && (local.noFixtures || fixtures.length > 0)) &&
                fixtures.length <= 20 &&
                new Set(fixtures).size === fixtures.length,
        ),
    );
  const use = () => {
    if (!ready || props.disabled) return;
    const catalog: readonly DraftMethodCatalogEntry[] = criteria.map(({ criterion, methods }) => ({
      criterionId: criterion.criterionId,
      methods: methods.flatMap<AcceptanceMethodOption>(
        ({ method, local, fixtures, automated, procedure, expected }) => {
          if (method.kind === "assurance")
            return props.boundAssurance?.id === method.id ? [props.boundAssurance] : [];
          const localProcedure = automated ? local.checkProcedure.trim() : procedure;
          if (!localProcedure) return [];
          return [
            {
              id: method.id,
              kind: method.kind,
              taskIds: criterion.taskIds,
              mapping: {
                criterionId: criterion.criterionId,
                method:
                  method.kind === "integrationCheck" || method.kind === "taskCheck"
                    ? "automated"
                    : method.kind,
                ...(automated ? { checkIds: [method.id] } : {}),
                ...(method.kind === "external" && local.externalSource.trim() !== ""
                  ? { externalSource: local.externalSource.trim() }
                  : {}),
                acceptanceProcedure: {
                  id: method.id,
                  procedure: localProcedure,
                  expectedObservation: expected,
                  phase: "preDelivery",
                  boundary: "real",
                  fixtures,
                  ...(criterion.notApplicableWhen === null
                    ? {}
                    : { applicabilityCondition: criterion.notApplicableWhen }),
                },
              },
            },
          ];
        },
      ),
    }));
    const sourceChecks = criteria.flatMap(({ criterion, methods }) =>
      methods.flatMap(({ method, automated, argv, taskId, expected }) =>
        automated && argv
          ? [
              {
                id: method.id,
                criterionId: criterion.criterionId,
                argv,
                ...(taskId === undefined ? {} : { ownerTaskId: taskId }),
                description:
                  expected.kind === "exitCode" ? EXIT_CODE_ZERO_DESCRIPTION : expected.text,
              },
            ]
          : [],
      ),
    );
    if (sourceChecks.length) {
      props.onUseCatalog(catalog, sourceChecks);
    } else {
      props.onUseCatalog(catalog);
    }
  };
  return (
    <details className="grid gap-2 rounded-lg border p-3 text-sm">
      <summary className="cursor-pointer font-medium">
        <T>Prepare imported acceptance methods</T>
      </summary>
      <p className="mt-2 text-muted-foreground">
        {props.source.criteria.some((criterion) =>
          criterion.methods.some((method) => method.kind === "assurance"),
        ) ? (
          <T>
            Inspect the bound validator and specify local facts for the Check before saving the
            Plan.
          </T>
        ) : (
          <T>
            Review each source method and specify the local observation and fixtures before saving
            the Plan.
          </T>
        )}
      </p>
      <div className="mt-2 grid gap-3">
        {criteria.map(({ criterion, methods }) => (
          <section key={criterion.criterionId} className="grid gap-2">
            <h4 className="font-medium">{criterion.criterionId}</h4>
            {methods.map(({ method, key, local, automated, procedure, expected }) => {
              if (method.kind === "assurance")
                return (
                  <div key={key} className="rounded-md border p-2">
                    <span>{method.id}</span>
                    <p>{expected.kind === "exitCode" ? "" : expected.text}</p>
                    {props.boundAssurance?.id === method.id ? (
                      <p>
                        <T>Exact bound validator inspected.</T>
                      </p>
                    ) : (
                      <p>
                        <T>Inspect the bound validator before loading these methods.</T>
                      </p>
                    )}
                    {props.boundAssurance?.id === method.id ? (
                      <details>
                        <summary className="cursor-pointer">
                          <T>Validator identities</T>
                        </summary>
                        <pre className="whitespace-pre-wrap break-all text-xs">
                          {JSON.stringify(props.boundAssurance.assurance, null, 2)}
                        </pre>
                      </details>
                    ) : null}
                  </div>
                );
              const update = (patch: Partial<LocalDraft>) =>
                setFacts((previous) => ({
                  ...previous,
                  [key]: { ...local, ...patch },
                }));
              return (
                <fieldset
                  key={key}
                  className="grid gap-2 rounded-md border p-2"
                  disabled={props.disabled}
                >
                  <legend className="px-1 font-medium">{method.id}</legend>
                  {automated && "sourceCommand" in method ? (
                    <>
                      <code className="break-all">{method.sourceCommand}</code>
                      <Textarea
                        aria-label={
                          method.kind === "taskCheck"
                            ? gt("Native task Check procedure for {method}", { method: method.id })
                            : gt("Native integration procedure for {method}", { method: method.id })
                        }
                        value={local.checkProcedure}
                        onChange={(event) => update({ checkProcedure: event.target.value })}
                      />
                    </>
                  ) : (
                    <p className="whitespace-pre-wrap">{procedure}</p>
                  )}
                  <p className="whitespace-pre-wrap text-muted-foreground">
                    {expected.kind === "exitCode" ? gt("Exit code zero") : expected.text}
                  </p>
                  <label className="flex items-center gap-2">
                    <Checkbox
                      checked={local.observed}
                      onCheckedChange={(checked) => update({ observed: checked === true })}
                    />
                    {method.kind === "manual" ? (
                      <T>Use real pre-delivery manual observation</T>
                    ) : method.kind === "external" ? (
                      <T>Use real pre-delivery external observation</T>
                    ) : method.kind === "taskCheck" ? (
                      <T>Use a real pre-delivery task Check</T>
                    ) : (
                      <T>Use a real pre-delivery integration Check</T>
                    )}
                  </label>
                  <label className="flex items-center gap-2">
                    <Checkbox
                      checked={local.noFixtures}
                      onCheckedChange={(checked) => update({ noFixtures: checked === true })}
                    />
                    <T>No fixtures required</T>
                  </label>
                  {!local.noFixtures && !automated ? (
                    <Textarea
                      aria-label={gt("Local fixtures for {method}", { method: method.id })}
                      placeholder={gt("One fixture per line")}
                      value={local.fixtureText}
                      onChange={(event) => update({ fixtureText: event.target.value })}
                    />
                  ) : null}
                  {method.kind === "external" ? (
                    <Input
                      aria-label={gt("External evidence source for {method}", {
                        method: method.id,
                      })}
                      value={local.externalSource}
                      onValueChange={(externalSource) => update({ externalSource })}
                    />
                  ) : null}
                </fieldset>
              );
            })}
          </section>
        ))}
      </div>
      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={props.disabled || !ready}
        onClick={use}
      >
        <T>Load authored methods into Plan</T>
      </Button>
    </details>
  );
}

function currentFacts(
  card: WorkflowCardDetail,
): readonly WorkflowBoardCliLocalMethodFacts[] | null {
  const catalog = card.plan?.acceptanceMethodCatalog;
  if (!catalog?.length || !mixedAssuranceFactsAreCurrent(card)) return null;
  const facts: WorkflowBoardCliLocalMethodFacts[] = [];
  for (const entry of catalog) {
    for (const method of entry.methods) {
      if (method.kind === "assurance") {
        const source = card.cliAdoptionReview?.mixedCatalogDraft;
        const criterion = source?.criteria.find((row) => row.criterionId === entry.criterionId);
        const original = criterion?.methods.find((row) => row.id === method.id);
        if (
          !source ||
          original?.kind !== "assurance" ||
          original.expectedObservation.kind !== "observation" ||
          method.assurance.predicate.bindingDigest !==
            card.cliAdoptionReview?.componentAssurance?.bindingDigest ||
          method.assurance.expectedObservation !== original.expectedObservation.text
        )
          return null;
        continue;
      }
      const procedure = method.mapping.acceptanceProcedure;
      if (!procedure || (method.kind === "taskCheck" && !card.cliAdoptionReview?.mixedCatalogDraft))
        return null;
      facts.push({
        criterionId: entry.criterionId,
        methodId: method.id,
        phase: procedure.phase,
        boundary: procedure.boundary,
        fixtures: procedure.fixtures,
        route:
          method.kind === "manual"
            ? "manualHumanObservation"
            : method.kind === "external"
              ? "externalHumanObservation"
              : method.kind === "taskCheck"
                ? "taskCommand"
                : "integrationCommand",
        externalSource: method.mapping.externalSource ?? null,
      });
    }
  }
  return facts;
}

export function WorkflowBoardCliMethodCompletion(props: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly unsavedPlan: boolean;
  readonly onActionError: (message: string | null) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card, environmentId } = props;
  const canOperate = useAtomValue(
    workflowBoard.completeCliMethodCatalog.permissionAtom(environmentId),
  );
  const complete = useAtomCommand(workflowBoard.completeCliMethodCatalog, {
    label: "workflow board complete CLI method catalog",
    reportFailure: false,
  });
  const [pending, setPending] = useState(false);
  const [confirmedKey, setConfirmedKey] = useState<string | null>(null);
  const lastAttempt = useRef<{ key: string; receiptId: string } | null>(null);
  const inFlight = useRef(false);
  const review = card.cliAdoptionReview?.methodCompletion;
  if (!review) return null;
  const {
    expectedRevision,
    planDigest,
    manifestDigest,
    catalogDigest,
    historicalDigest,
    predecessorReceiptId,
  } = review;
  const key = JSON.stringify([
    expectedRevision,
    planDigest,
    manifestDigest,
    catalogDigest,
    historicalDigest,
    predecessorReceiptId,
  ]);
  const confirmed = review.status === "confirmed" || confirmedKey === key;
  const localMethods = currentFacts(card);
  const eligible =
    (review.status === "confirmable" || review.status === "stale") &&
    expectedRevision === card.revision &&
    card.stage === "plan" &&
    card.plan?.planDigest === planDigest &&
    planDigest !== null &&
    manifestDigest !== null &&
    catalogDigest !== null &&
    historicalDigest !== null &&
    localMethods !== null;
  const confirm = async () => {
    if (
      inFlight.current ||
      !canOperate ||
      confirmed ||
      !eligible ||
      props.unsavedPlan ||
      !planDigest ||
      !manifestDigest ||
      !catalogDigest ||
      !historicalDigest
    )
      return;
    if (!localMethods) return;
    const receiptId =
      lastAttempt.current?.key === key ? lastAttempt.current.receiptId : randomUUID();
    lastAttempt.current = { key, receiptId };
    inFlight.current = true;
    setPending(true);
    props.onActionError(null);
    return runWithCleanup(
      async () => {
        const result = await complete({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            receiptId,
            expectedRevision,
            expectedPlanDigest: planDigest,
            expectedManifestDigest: manifestDigest,
            expectedCatalogDigest: catalogDigest,
            expectedHistoricalDigest: historicalDigest,
            localMethods,
            ...(predecessorReceiptId === null ? {} : { predecessorReceiptId }),
          },
        });
        if (result._tag === "Failure") {
          props.onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not confirm the imported acceptance methods."),
          );
        } else {
          setConfirmedKey(key);
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  return (
    <section
      className="grid gap-2 rounded-lg border p-3 text-sm"
      aria-label={gt("Imported method confirmation")}
    >
      <h4 className="font-medium">
        <T>Imported method confirmation</T>
      </h4>
      {confirmed ? (
        <p>
          <T>Local acceptance methods confirmed.</T>
        </p>
      ) : null}
      {review.blocker ? <p className="text-muted-foreground">{review.blocker}</p> : null}
      {review.receipt ? (
        <p className="break-all text-xs text-muted-foreground">
          <T>
            Mapping receipt <Var>{review.receipt.receiptId}</Var>
          </T>
        </p>
      ) : null}
      {eligible && canOperate && !confirmed ? (
        <div>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={pending || props.unsavedPlan}
            onClick={() => void confirm()}
          >
            <T>Confirm local acceptance methods</T>
          </Button>
        </div>
      ) : null}
    </section>
  );
}
