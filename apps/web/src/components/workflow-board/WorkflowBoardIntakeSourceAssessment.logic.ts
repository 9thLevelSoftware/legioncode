import type {
  WorkflowBoardIntakeSourceAssessment,
  WorkflowCardDetail,
} from "@legioncode/contracts";

export type IntakeSourceAssessmentCard = Pick<
  WorkflowCardDetail,
  "projectId" | "cardId" | "revision"
> & {
  readonly spec: Pick<WorkflowCardDetail["spec"], "specDigest"> & {
    readonly intakeAnalysis?:
      | Pick<NonNullable<WorkflowCardDetail["spec"]["intakeAnalysis"]>, "observedSources">
      | null
      | undefined;
  };
};

export function intakeSourceAssessmentMatches(
  assessment: WorkflowBoardIntakeSourceAssessment,
  card: IntakeSourceAssessmentCard,
): boolean {
  const captured = card.spec.intakeAnalysis?.observedSources ?? [];
  return (
    assessment.projectId === card.projectId &&
    assessment.cardId === card.cardId &&
    assessment.revision === card.revision &&
    assessment.specDigest === (card.spec.specDigest ?? null) &&
    assessment.observationBoundary === "currentRegisteredProjectRoot" &&
    assessment.sources.length === captured.length &&
    assessment.sources.every((source, index) => {
      const original = captured[index];
      return original?.path === source.path && original.digest === source.capturedDigest;
    })
  );
}
