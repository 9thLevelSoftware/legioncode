import { useAtomValue } from "@effect/atom-react";
import {
  formatArchiveBundleSummary,
  workbenchErrorMessage,
} from "@legioncode/client-runtime/workbench";
import {
  type ArchiveBundleRecord,
  type EnvironmentId,
  type ProjectId,
  type WorkflowCardId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { AlertTriangleIcon, ArchiveIcon, CheckCircle2Icon, PackageCheckIcon } from "lucide-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Input } from "../ui/input";
import { buildArchiveRunTarget } from "./workbench.logic";

const STANDARD_ARTIFACTS: readonly string[] = [
  "contract.json",
  "context-pack.json",
  "baseline.json",
  "checks/*.json",
  "review.md",
  "candidate.patch",
  "delivery-receipt.json",
];

export function ArtifactArchivePanel(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId?: WorkflowCardId | null | undefined;
  readonly runId?: string | null | undefined;
  readonly workbenchSupported: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [cardIdInput, setCardIdInput] = useState<string>(props.cardId ?? "");
  const [runIdInput, setRunIdInput] = useState<string>(props.runId ?? "");
  const [sealedRecords, setSealedRecords] = useState<ReadonlyArray<ArchiveBundleRecord>>([]);
  const [archiving, setArchiving] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));
  const canArchive = useAtomValue(workbench.archiveRun.permissionAtom(permEnv));

  const archivesQuery = useEnvironmentQuery(
    props.workbenchSupported && canRead
      ? workbench.listArchives({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );

  const archiveRun = useAtomCommand(workbench.archiveRun, {
    label: "workbench archive run",
    reportFailure: false,
  });

  const effectiveCardInput = cardIdInput || (props.cardId ?? "");
  const effectiveRunInput = runIdInput || (props.runId ?? "");
  const archiveTarget = buildArchiveRunTarget({
    projectId: props.projectId,
    cardIdInput: effectiveCardInput,
    runIdInput: effectiveRunInput,
  });

  const serverArchives = archivesQuery.data?.archives ?? [];
  const mergedArchives: ReadonlyArray<ArchiveBundleRecord> = [
    ...sealedRecords.filter(
      (local) =>
        local.projectId === props.projectId &&
        !serverArchives.some((remote) => remote.archiveId === local.archiveId),
    ),
    ...serverArchives,
  ];

  const handleArchiveRun = async () => {
    if (!canArchive || archiving || archiveTarget === null) return;
    setArchiving(true);
    setActionError(null);
    setActionNotice(null);

    const result = await archiveRun({
      environmentId: props.environmentId,
      input: archiveTarget,
    });
    setArchiving(false);

    if (result._tag === "Failure") {
      setActionError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not seal archive bundle."),
      );
      return;
    }

    setSealedRecords((current) => [result.value, ...current]);
    setActionNotice(
      gt("Sealed immutable archive {id} at {path}.", {
        id: result.value.archiveId,
        path: result.value.bundlePath,
      }),
    );
    archivesQuery.refresh();
  };

  if (!props.workbenchSupported) {
    return (
      <section
        aria-labelledby="workbench-archive-heading"
        className="flex flex-col gap-3 rounded-lg border bg-card p-4"
      >
        <h2 id="workbench-archive-heading" className="text-sm font-semibold text-foreground">
          <T>Artifact creation & archive vault</T>
        </h2>
        <p className="text-xs text-muted-foreground">
          <T>This environment does not advertise immutable run archival yet.</T>
        </p>
      </section>
    );
  }

  return (
    <section
      aria-labelledby="workbench-archive-heading"
      className="flex flex-col gap-4 rounded-lg border bg-card p-4"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <ArchiveIcon className="size-4 text-muted-foreground" />
            <h2 id="workbench-archive-heading" className="text-sm font-semibold text-foreground">
              <T>Artifact creation & archive vault</T>
            </h2>
            <Badge variant="outline" size="sm">
              {mergedArchives.length}
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            <T>
              Seals run evidence with an immutable SHA-256 manifest under .legion/archives/ for
              deterministic audit and replay provenance.
            </T>
          </p>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {STANDARD_ARTIFACTS.map((artifact) => (
          <Badge key={artifact} variant="secondary" size="sm">
            <span className="font-mono">{artifact}</span>
          </Badge>
        ))}
      </div>

      <div className="flex flex-wrap items-center gap-2 rounded-md border bg-background p-3">
        <Input
          aria-label={gt("Card ID to archive")}
          placeholder={gt("Card ID (optional if Run ID set)")}
          value={cardIdInput}
          disabled={!canArchive || archiving}
          onChange={(event) => setCardIdInput(event.target.value)}
          className="max-w-52"
        />
        <Input
          aria-label={gt("Run ID to archive")}
          placeholder={gt("Run ID (optional if Card ID set)")}
          value={runIdInput}
          disabled={!canArchive || archiving}
          onChange={(event) => setRunIdInput(event.target.value)}
          className="max-w-52"
        />
        <Button
          type="button"
          size="xs"
          disabled={!canArchive || archiving || archiveTarget === null}
          onClick={() => void handleArchiveRun()}
        >
          <PackageCheckIcon />
          {archiving ? <T>Sealing archive…</T> : <T>Archive run</T>}
        </Button>
      </div>

      {actionError !== null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      ) : null}

      {actionNotice !== null ? (
        <Alert variant="success" role="status">
          <CheckCircle2Icon />
          <AlertDescription>{actionNotice}</AlertDescription>
        </Alert>
      ) : null}

      {archivesQuery.error !== null && archivesQuery.data === null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{archivesQuery.error}</AlertDescription>
        </Alert>
      ) : archivesQuery.data === null && sealedRecords.length === 0 ? (
        <p className="text-xs text-muted-foreground" role="status">
          <T>Loading archive vault…</T>
        </p>
      ) : mergedArchives.length === 0 ? (
        <div className="rounded-md border border-dashed p-4 text-xs text-muted-foreground">
          <T>No archived runs sealed for this project yet.</T>
        </div>
      ) : (
        <ul className="flex flex-col gap-2">
          {mergedArchives.map((record) => {
            const formatted = formatArchiveBundleSummary(record, messages);
            return (
              <li
                key={record.archiveId}
                data-archive-id={record.archiveId}
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border bg-background px-3 py-2.5 text-xs"
              >
                <div className="flex flex-col gap-0.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono font-semibold text-foreground">
                      {formatted.archiveId}
                    </span>
                    <Badge variant="outline" size="sm">
                      {formatted.scopeLabel}
                    </Badge>
                    <Badge variant="secondary" size="sm">
                      {formatted.artifactCountLabel}
                    </Badge>
                  </div>
                  <span className="font-mono text-2xs text-muted-foreground">
                    {formatted.bundlePath}
                  </span>
                </div>
                <div className="flex flex-col items-end gap-0.5 font-mono text-2xs text-muted-foreground">
                  <span>{formatted.shortManifestDigest}</span>
                  <span>{formatted.archivedAt}</span>
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
