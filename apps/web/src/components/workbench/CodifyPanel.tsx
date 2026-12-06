import { useAtomValue } from "@effect/atom-react";
import {
  availableLessonActions,
  groupLessonProposals,
  lessonProposalStatusLabel,
  lessonResolutionActionLabel,
  lessonTargetKindLabel,
  workbenchErrorMessage,
} from "@legioncode/client-runtime/workbench";
import {
  type EnvironmentId,
  type LessonProposal,
  type LessonResolutionAction,
  type ProjectId,
  type WorkbenchLessonId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { AlertTriangleIcon, BookOpenCheckIcon, CheckCircle2Icon, ClockIcon } from "lucide-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Input } from "../ui/input";
import { filterLessonsByStatus, type LessonFilterTab } from "./workbench.logic";

const FILTER_TABS: readonly LessonFilterTab[] = [
  "all",
  "proposed",
  "approved",
  "applied",
  "dismissed",
];

function filterTabLabel(tab: LessonFilterTab, gt: ReturnType<typeof useGT>): string {
  switch (tab) {
    case "all":
      return gt("All", { $context: "codify lesson filter tab" });
    case "proposed":
      return gt("Proposed", { $context: "codify lesson filter tab" });
    case "approved":
      return gt("Approved", { $context: "codify lesson filter tab" });
    case "applied":
      return gt("Applied", { $context: "codify lesson filter tab" });
    case "dismissed":
      return gt("Dismissed", { $context: "codify lesson filter tab" });
  }
}

export function CodifyPanel(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly workbenchSupported: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [filterTab, setFilterTab] = useState<LessonFilterTab>("all");
  const [notes, setNotes] = useState<Readonly<Record<string, string>>>({});
  const [resolvedById, setResolvedById] = useState<Readonly<Record<string, LessonProposal>>>({});
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));
  const canResolve = useAtomValue(workbench.resolveLesson.permissionAtom(permEnv));

  const lessonsQuery = useEnvironmentQuery(
    props.workbenchSupported && canRead
      ? workbench.listLessons({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );

  const resolveLesson = useAtomCommand(workbench.resolveLesson, {
    label: "workbench resolve lesson",
    reportFailure: false,
  });

  const rawLessons = (lessonsQuery.data?.lessons ?? []).map(
    (lesson) => resolvedById[lesson.lessonId] ?? lesson,
  );
  const grouped = groupLessonProposals(rawLessons);
  const orderedLessons = filterLessonsByStatus(
    [...grouped.pending, ...grouped.resolved],
    filterTab,
  );

  const handleResolve = async (lessonId: WorkbenchLessonId, action: LessonResolutionAction) => {
    if (!canResolve || busyKey !== null) return;
    const key = `${lessonId}:${action}`;
    setBusyKey(key);
    setActionError(null);
    setActionNotice(null);

    const trimmedNote = (notes[lessonId] ?? "").trim();
    const result = await resolveLesson({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        lessonId,
        action,
        ...(trimmedNote.length > 0 ? { note: trimmedNote } : {}),
      },
    });
    setBusyKey(null);

    if (result._tag === "Failure") {
      setActionError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not resolve Codify lesson proposal."),
      );
      return;
    }
    setResolvedById((current) => ({
      ...current,
      [lessonId]: result.value.lesson,
    }));
    setActionNotice(
      gt("Lesson {id} marked {status}.", {
        id: lessonId,
        status: lessonProposalStatusLabel(result.value.lesson.status, messages),
      }),
    );
    lessonsQuery.refresh();
  };

  if (!props.workbenchSupported) {
    return (
      <section
        aria-labelledby="workbench-codify-heading"
        className="flex flex-col gap-3 rounded-lg border bg-card p-4"
      >
        <h2 id="workbench-codify-heading" className="text-sm font-semibold text-foreground">
          <T>Compound engineering: Codify triage queue</T>
        </h2>
        <p className="text-xs text-muted-foreground">
          <T>This environment does not advertise Codify lesson proposals yet.</T>
        </p>
      </section>
    );
  }

  return (
    <section
      aria-labelledby="workbench-codify-heading"
      className="flex flex-col gap-4 rounded-lg border bg-card p-4"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <BookOpenCheckIcon className="size-4 text-muted-foreground" />
            <h2 id="workbench-codify-heading" className="text-sm font-semibold text-foreground">
              <T>Compound engineering: Codify triage queue</T>
            </h2>
            <Badge variant="outline" size="sm">
              <T>
                <Var>{grouped.pending.length}</Var> pending
              </T>
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            <T>
              Recurring PreToolUse denials, sensor failures, and reviewer findings synthesize
              proposal patches. Nothing promotes into AGENTS.md, lint rules, or policy without
              explicit human approval.
            </T>
          </p>
        </div>

        <div className="flex items-center gap-1.5 rounded-md border bg-background px-2.5 py-1.5 text-2xs text-muted-foreground">
          <ClockIcon className="size-3.5 shrink-0" />
          <span>
            <T>
              Scheduled template{" "}
              <span className="font-mono text-foreground">entropy-cleanup@1</span> runs
              proposal-only drift checks (never auto-merged).
            </T>
          </span>
        </div>
      </div>

      <div
        role="group"
        aria-label={gt("Filter Codify lessons")}
        className="flex flex-wrap items-center gap-1"
      >
        {FILTER_TABS.map((tab) => (
          <Button
            key={tab}
            type="button"
            size="xs"
            variant={filterTab === tab ? "secondary" : "ghost"}
            aria-pressed={filterTab === tab}
            onClick={() => setFilterTab(tab)}
          >
            {filterTabLabel(tab, gt)}
          </Button>
        ))}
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

      {lessonsQuery.error !== null && lessonsQuery.data === null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{lessonsQuery.error}</AlertDescription>
        </Alert>
      ) : lessonsQuery.data === null ? (
        <p className="text-xs text-muted-foreground" role="status">
          <T>Loading Codify proposals…</T>
        </p>
      ) : orderedLessons.length === 0 ? (
        <div className="rounded-md border border-dashed p-4 text-xs text-muted-foreground">
          <T>No Codify lesson proposals match this filter.</T>
        </div>
      ) : (
        <ul className="flex flex-col gap-3">
          {orderedLessons.map((lesson) => {
            const actions = availableLessonActions(lesson.status);
            return (
              <li
                key={lesson.lessonId}
                data-lesson-id={lesson.lessonId}
                className="flex flex-col gap-3 rounded-md border bg-background p-3.5 text-xs"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex flex-col gap-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-semibold text-foreground">{lesson.title}</span>
                      <Badge
                        variant={
                          lesson.status === "applied"
                            ? "success"
                            : lesson.status === "approved"
                              ? "info"
                              : lesson.status === "dismissed"
                                ? "secondary"
                                : "warning"
                        }
                        size="sm"
                      >
                        {lessonProposalStatusLabel(lesson.status, messages)}
                      </Badge>
                      <Badge variant="outline" size="sm">
                        {lessonTargetKindLabel(lesson.targetKind, messages)}
                      </Badge>
                      <Badge variant="outline" size="sm">
                        <T>
                          <Var>{lesson.recurrenceCount}</Var>x recurrence
                        </T>
                      </Badge>
                    </div>
                    <span className="font-mono text-2xs text-muted-foreground">
                      {lesson.targetPath}
                    </span>
                  </div>
                  <span className="font-mono text-2xs text-muted-foreground">
                    {lesson.lessonId}
                  </span>
                </div>

                {lesson.summary.trim().length > 0 ? (
                  <p className="text-foreground">{lesson.summary}</p>
                ) : null}

                {lesson.incidentIds.length > 0 || lesson.sourceRefs.length > 0 ? (
                  <div className="flex flex-wrap items-center gap-1.5">
                    {lesson.incidentIds.map((incident) => (
                      <Badge key={incident} variant="outline" size="sm">
                        <span className="font-mono">{incident}</span>
                      </Badge>
                    ))}
                    {lesson.sourceRefs.map((ref) => (
                      <Badge key={ref} variant="secondary" size="sm">
                        <span className="font-mono">{ref}</span>
                      </Badge>
                    ))}
                  </div>
                ) : null}

                <pre className="max-h-56 overflow-auto rounded-md border bg-muted/30 p-2.5 font-mono text-2xs text-foreground">
                  {lesson.proposedDiff}
                </pre>

                {actions.length > 0 ? (
                  <div className="flex flex-wrap items-center justify-between gap-2 border-t pt-2.5">
                    <Input
                      aria-label={gt("Resolution note for {title}", { title: lesson.title })}
                      placeholder={gt("Optional human review note...")}
                      value={notes[lesson.lessonId] ?? ""}
                      disabled={!canResolve || busyKey !== null}
                      onChange={(event) =>
                        setNotes((current) => ({
                          ...current,
                          [lesson.lessonId]: event.target.value,
                        }))
                      }
                      className="max-w-sm"
                    />
                    <div className="flex flex-wrap items-center gap-2">
                      {actions.map((action) => {
                        const key = `${lesson.lessonId}:${action}`;
                        return (
                          <Button
                            key={action}
                            type="button"
                            size="xs"
                            variant={
                              action === "apply"
                                ? "default"
                                : action === "approve"
                                  ? "secondary"
                                  : "outline"
                            }
                            disabled={!canResolve || busyKey !== null}
                            onClick={() => void handleResolve(lesson.lessonId, action)}
                          >
                            {busyKey === key ? (
                              <T>Saving…</T>
                            ) : (
                              lessonResolutionActionLabel(action, messages)
                            )}
                          </Button>
                        );
                      })}
                    </div>
                  </div>
                ) : lesson.resolutionNote ? (
                  <p className="text-2xs text-muted-foreground">
                    <T>
                      Note: <Var>{lesson.resolutionNote}</Var>
                    </T>
                  </p>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
