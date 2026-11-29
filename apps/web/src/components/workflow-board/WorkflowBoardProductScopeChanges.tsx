import type { compareProductScope } from "@legioncode/client-runtime/workflow-board";
import type {
  ProductTargetContent,
  ProductTargetSnapshot,
  WorkflowBoardCardSummary,
} from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import type { ReactNode } from "react";

import { Button } from "../ui/button";

type Requirement = ProductTargetContent["requirements"][number];
type ScopeChanges = ReturnType<typeof compareProductScope>;

function RequirementChangeValue({ label, value }: { label: string; value: string }) {
  return (
    <div className="grid gap-0.5">
      <dt className="font-medium">{label}</dt>
      <dd className="whitespace-pre-wrap wrap-anywhere text-muted-foreground">{value}</dd>
    </div>
  );
}

function Disclosure({ title, children }: { title: ReactNode; children: ReactNode }) {
  return (
    <details className="rounded-lg border p-3">
      <summary className="cursor-pointer text-sm font-medium">{title}</summary>
      {children}
    </details>
  );
}

function RequirementChanges({
  changes,
  capabilityTitles,
}: {
  changes: ScopeChanges["requirements"];
  capabilityTitles: ReadonlyMap<string, string>;
}) {
  const gt = useGT();
  const count = changes.added.length + changes.removed.length + changes.changed.length;
  if (count === 0) return null;

  const capabilityTitle = (id: string) => capabilityTitles.get(id) || id;
  const value = (
    requirement: Requirement,
    field: ScopeChanges["requirements"]["changed"][number]["fields"][number],
  ) => {
    switch (field) {
      case "capabilityId":
        return capabilityTitle(requirement.capabilityId);
      case "statement":
        return requirement.statement;
      case "expectedObservation":
        return requirement.expectedObservation;
      case "decisionLinks":
        return (
          requirement.decisionLinks
            ?.map(({ cardId, decisionId }) => `${cardId} · ${decisionId}`)
            .join("\n") || gt("None")
        );
      case "allowReleaseException":
        return requirement.allowReleaseException === true ? gt("Allowed") : gt("Disallowed");
    }
  };
  const labels = {
    capabilityId: gt("Capability"),
    statement: gt("Requirement"),
    expectedObservation: gt("Expected observation"),
    decisionLinks: gt("Linked decisions"),
    allowReleaseException: gt("Release exception eligibility"),
  };

  return (
    <Disclosure
      title={
        <T>
          Requirements · <Var>{changes.added.length}</Var> added,{" "}
          <Var>{changes.removed.length}</Var> removed, <Var>{changes.changed.length}</Var> changed
        </T>
      }
    >
      <ul className="mt-2 flex flex-col divide-y text-sm">
        {[
          ...changes.added.map((requirement) => ({ requirement, status: gt("Added") })),
          ...changes.removed.map((requirement) => ({ requirement, status: gt("Removed") })),
        ].map(({ requirement, status }) => (
          <li key={requirement.id} className="py-2">
            <p className="font-medium wrap-anywhere">
              {requirement.id} · {status}
            </p>
            <dl className="mt-1 flex flex-col gap-2 text-xs">
              <RequirementChangeValue
                label={labels.capabilityId}
                value={value(requirement, "capabilityId")}
              />
              <RequirementChangeValue label={labels.statement} value={requirement.statement} />
              <RequirementChangeValue
                label={labels.expectedObservation}
                value={requirement.expectedObservation}
              />
              <RequirementChangeValue
                label={labels.decisionLinks}
                value={value(requirement, "decisionLinks")}
              />
              <RequirementChangeValue
                label={labels.allowReleaseException}
                value={value(requirement, "allowReleaseException")}
              />
            </dl>
          </li>
        ))}
        {changes.changed.map(({ prior, proposed, fields }) => (
          <li key={proposed.id} className="py-2">
            <p className="font-medium wrap-anywhere">
              {proposed.id} · <T>Changed</T>
            </p>
            <dl className="mt-1 flex flex-col gap-2 text-xs">
              {fields.map((field) => (
                <div key={field} className="grid gap-1">
                  <dt className="font-medium">{labels[field]}</dt>
                  <dd className="grid gap-1 text-muted-foreground sm:grid-cols-2">
                    <div className="whitespace-pre-wrap wrap-anywhere">
                      <T>Accepted</T>
                      {": "}
                      {value(prior, field)}
                    </div>
                    <div className="whitespace-pre-wrap wrap-anywhere">
                      <T>Proposed</T>
                      {": "}
                      {value(proposed, field)}
                    </div>
                  </dd>
                </div>
              ))}
            </dl>
          </li>
        ))}
      </ul>
    </Disclosure>
  );
}

function TextChanges({
  label,
  changes,
}: {
  label: string;
  changes: ScopeChanges["finishConditions"];
}) {
  if (changes.added.length === 0 && changes.removed.length === 0) return null;

  return (
    <Disclosure title={label}>
      <ul className="mt-2 flex flex-col divide-y text-sm">
        {changes.added.map((value) => (
          <li key={value} className="py-1 wrap-anywhere">
            <T>Added</T>
            {": "}
            {value}
          </li>
        ))}
        {changes.removed.map((value) => (
          <li key={value} className="py-1 wrap-anywhere">
            <T>Removed</T>
            {": "}
            {value}
          </li>
        ))}
      </ul>
    </Disclosure>
  );
}

export function WorkflowBoardProductScopeChanges({
  accepted,
  proposed,
  changes,
  coverage,
  cardsById,
  onOpenCard,
}: {
  accepted: ProductTargetContent;
  proposed: ProductTargetContent;
  changes: ScopeChanges;
  coverage: ProductTargetSnapshot["coverage"];
  cardsById: ReadonlyMap<string, WorkflowBoardCardSummary>;
  onOpenCard?: ((card: WorkflowBoardCardSummary) => void) | undefined;
}) {
  const gt = useGT();
  const capabilityTitles = new Map(
    [...accepted.capabilities, ...proposed.capabilities].map(({ id, title }) => [id, title]),
  );
  const affected = new Set(changes.affectedCapabilityIds);
  const linkedCardIds = new Set(
    coverage
      .filter(({ capabilityId }) => affected.has(capabilityId))
      .flatMap(({ cardIds }) => cardIds),
  );

  return (
    <>
      <RequirementChanges changes={changes.requirements} capabilityTitles={capabilityTitles} />
      <TextChanges label={gt("Changed finish conditions")} changes={changes.finishConditions} />
      <TextChanges label={gt("Changed exclusions")} changes={changes.exclusions} />
      {linkedCardIds.size > 0 ? (
        <Disclosure title={gt("Linked work to review ({count})", { count: linkedCardIds.size })}>
          <ul className="mt-2 list-disc space-y-1 ps-4 text-sm">
            {[...linkedCardIds].map((cardId) => {
              const card = cardsById.get(cardId);
              return (
                <li key={cardId} className="wrap-anywhere">
                  {card && onOpenCard ? (
                    <Button type="button" variant="link" size="xs" onClick={() => onOpenCard(card)}>
                      {card.title}
                    </Button>
                  ) : (
                    card?.title || cardId
                  )}
                </li>
              );
            })}
          </ul>
        </Disclosure>
      ) : null}
    </>
  );
}
