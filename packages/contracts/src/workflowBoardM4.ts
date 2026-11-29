import { WorkflowBoardComponentAssuranceCardState } from "./workflowBoardComponentAssurance.ts";
import * as Schema from "effect/Schema";
import { WorkflowBoardCliNativePreparationProposal } from "./workflowBoardCliPreparation.ts";
export * from "./workflowBoardCliPreparation.ts";
import {
  WorkflowBoardCliDesignComparison,
  WorkflowBoardCliPlanningDecisionPreview,
} from "./workflowBoardCliPlanning.ts";
export * from "./workflowBoardCliPlanning.ts";

import {
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import { ModelSelection } from "./modelSelection.ts";
import { OrchestrationV2ThreadLaunchWorkspaceStrategy } from "./orchestrationV2.ts";
import { ProviderInteractionMode, RuntimeMode } from "./providerPolicy.ts";
import {
  WorkflowBoardAcceptanceBoundary,
  WorkflowBoardAcceptancePhase,
  WorkflowBoardExpectedObservation,
} from "./workflowBoardAcceptance.ts";
import {
  WorkflowBoardArgvCommand,
  WorkflowBoardArtifactKey,
  WorkflowBoardPlanDocument,
  WorkflowBoardPlannedCheck,
  WorkflowBoardStrategyMetadata,
  WorkflowBoardTaskGranularity,
  WorkflowBoardSafeInputPath,
  WorkflowBoardTaskStatus,
} from "./workflowBoardPlanning.ts";

export const WorkflowBoardCliImportLockKind = Schema.Literals([
  "engine_lock",
  "live_spawn",
  "resume_json",
]);
export type WorkflowBoardCliImportLockKind = typeof WorkflowBoardCliImportLockKind.Type;

export const WorkflowBoardCliImportLockStatus = Schema.Literals(["active", "stale"]);
export type WorkflowBoardCliImportLockStatus = typeof WorkflowBoardCliImportLockStatus.Type;

export const WorkflowBoardCliImportLockEntry = Schema.Struct({
  kind: WorkflowBoardCliImportLockKind,
  relativePath: WorkflowBoardArtifactKey,
  status: WorkflowBoardCliImportLockStatus,
  pid: Schema.NullOr(PositiveInt),
  runId: Schema.NullOr(TrimmedNonEmptyString),
  startedAt: Schema.NullOr(TrimmedNonEmptyString),
  message: Schema.String,
});
export type WorkflowBoardCliImportLockEntry = typeof WorkflowBoardCliImportLockEntry.Type;

export const WorkflowBoardCliImportPolicyStatus = Schema.Literals(["unsupported", "acknowledged"]);
export type WorkflowBoardCliImportPolicyStatus = typeof WorkflowBoardCliImportPolicyStatus.Type;

export const WorkflowBoardCliImportUnsupportedPolicy = Schema.Struct({
  key: TrimmedNonEmptyString,
  category: TrimmedNonEmptyString,
  summary: TrimmedNonEmptyString,
  configuredValue: Schema.NullOr(Schema.String),
  status: WorkflowBoardCliImportPolicyStatus,
  blocksExecution: Schema.Boolean,
  sourcePath: WorkflowBoardArtifactKey,
});
export type WorkflowBoardCliImportUnsupportedPolicy =
  typeof WorkflowBoardCliImportUnsupportedPolicy.Type;

export const WorkflowBoardCliImportHistoricalReceiptKind = Schema.Literals([
  "spec_approval",
  "plan_approval",
  "execution",
  "review",
  "check",
]);
export type WorkflowBoardCliImportHistoricalReceiptKind =
  typeof WorkflowBoardCliImportHistoricalReceiptKind.Type;

export const WorkflowBoardCliImportHistoricalStatus = Schema.Literals(["historical"]);
export type WorkflowBoardCliImportHistoricalStatus =
  typeof WorkflowBoardCliImportHistoricalStatus.Type;

const HistoricalIntegrationCommand = Schema.Struct({
  index: NonNegativeInt,
  sourceValueDigest: TrimmedNonEmptyString,
  command: Schema.NullOr(Schema.String),
  ok: Schema.NullOr(Schema.Boolean),
  started: Schema.NullOr(Schema.Boolean),
  status: Schema.NullOr(
    Schema.Int.check(
      Schema.makeFilter(Number.isSafeInteger, { expected: "a safe integer exit status" }),
    ),
  ),
  timedOut: Schema.NullOr(Schema.Boolean),
  error: Schema.NullOr(Schema.String),
  trustTier: Schema.NullOr(Schema.String),
  trustTierNote: Schema.NullOr(Schema.String),
  log: Schema.NullOr(
    Schema.Struct({
      path: Schema.String,
      presence: Schema.Literals(["present", "missing", "unavailable"]),
      contentCaptured: Schema.Literal(false),
      diagnostic: Schema.NullOr(Schema.String),
    }),
  ),
  diagnostics: Schema.Array(Schema.String),
});

export const WorkflowBoardCliHistoricalExecutionEvidence = Schema.Struct({
  source: Schema.NullOr(
    Schema.Struct({ path: WorkflowBoardArtifactKey, digest: TrimmedNonEmptyString }),
  ),
  schemaVersion: Schema.NullOr(Schema.String),
  specId: Schema.NullOr(Schema.String),
  approvalId: Schema.NullOr(Schema.String),
  planFingerprint: Schema.NullOr(Schema.String),
  productFingerprint: Schema.NullOr(Schema.String),
  environmentFingerprint: Schema.NullOr(Schema.String),
  documentStatus: Schema.NullOr(Schema.String),
  updatedAt: Schema.NullOr(Schema.String),
  executedAt: Schema.NullOr(Schema.String),
  completedTaskIds: Schema.NullOr(Schema.Array(Schema.String)),
  commands: Schema.Array(HistoricalIntegrationCommand).check(Schema.isMaxLength(64)),
  omittedCommandCount: NonNegativeInt,
  omittedCommandsDigest: Schema.NullOr(Schema.String),
  diagnostics: Schema.Array(Schema.String),
});
export type WorkflowBoardCliHistoricalExecutionEvidence =
  typeof WorkflowBoardCliHistoricalExecutionEvidence.Type;

export const WorkflowBoardCliImportHistoricalReceipt = Schema.Struct({
  id: TrimmedNonEmptyString,
  kind: WorkflowBoardCliImportHistoricalReceiptKind,
  status: WorkflowBoardCliImportHistoricalStatus,
  sourcePath: WorkflowBoardArtifactKey,
  recordedAt: Schema.NullOr(TrimmedNonEmptyString),
  recordedBy: Schema.NullOr(TrimmedNonEmptyString),
  summary: Schema.String,
  requiresNativeRevalidation: Schema.Boolean,
  executionEvidence: Schema.optionalKey(WorkflowBoardCliHistoricalExecutionEvidence),
}).check(
  Schema.makeFilter(
    ({ executionEvidence, kind, requiresNativeRevalidation, sourcePath }) =>
      executionEvidence === undefined ||
      (kind === "execution" &&
        requiresNativeRevalidation &&
        (executionEvidence.source === null || executionEvidence.source.path === sourcePath)),
    { expected: "historical execution evidence bound to its receipt source" },
  ),
);
export type WorkflowBoardCliImportHistoricalReceipt =
  typeof WorkflowBoardCliImportHistoricalReceipt.Type;

export const WorkflowBoardCliImportMissingLogNote = Schema.Struct({
  taskId: Schema.NullOr(TrimmedNonEmptyString),
  checkId: Schema.NullOr(TrimmedNonEmptyString),
  relativePath: WorkflowBoardArtifactKey,
  command: Schema.NullOr(TrimmedNonEmptyString),
  note: Schema.String,
});
export type WorkflowBoardCliImportMissingLogNote = typeof WorkflowBoardCliImportMissingLogNote.Type;

export const WorkflowBoardCliImportTaskPreview = Schema.Struct({
  id: TrimmedNonEmptyString,
  taskId: TrimmedNonEmptyString,
  title: TrimmedNonEmptyString,
  status: WorkflowBoardTaskStatus,
  blockerSummary: Schema.NullOr(Schema.String),
  verificationCommands: Schema.Array(WorkflowBoardArgvCommand),
  missingLogNotes: Schema.Array(WorkflowBoardCliImportMissingLogNote),
});
export type WorkflowBoardCliImportTaskPreview = typeof WorkflowBoardCliImportTaskPreview.Type;

const WorkflowBoardCliImportPreparationMethod = Schema.Struct({
  id: Schema.String,
  kind: Schema.Literals(["task_check", "integration_check", "assurance", "manual", "external"]),
  expectedObservation: Schema.String,
  taskId: Schema.optional(Schema.String),
  command: Schema.optional(Schema.String),
  validatorId: Schema.optional(Schema.String),
  procedure: Schema.optional(Schema.String),
});

const WorkflowBoardCliImportPreparationMapping = Schema.Struct({
  criterionId: Schema.String,
  taskIds: Schema.Array(Schema.String),
  notApplicableWhen: Schema.optional(Schema.String),
  methods: Schema.Array(WorkflowBoardCliImportPreparationMethod),
  methodSelection: Schema.Literals(["sole_method", "explicit_method"]),
});

const WorkflowBoardCliImportPreparationArtifact = Schema.Struct({
  stage: Schema.String,
  path: Schema.String,
  digest: Schema.String,
  inputs: Schema.Array(Schema.Struct({ path: Schema.String, digest: Schema.String })),
  fields: Schema.Record(Schema.String, Schema.String),
});

export const WorkflowBoardCliNativePlanStrategyProposal = Schema.Struct({
  strategy: Schema.Literal("outcomes"),
  strategyRationale: Schema.String,
  granularity: Schema.optional(WorkflowBoardTaskGranularity),
  strategyMetadata: WorkflowBoardStrategyMetadata,
  authorityBoundary: Schema.Literal("proposalOnly"),
});
export type WorkflowBoardCliNativePlanStrategyProposal =
  typeof WorkflowBoardCliNativePlanStrategyProposal.Type;

export const WorkflowBoardCliStrategyPreview = Schema.Struct({
  nativePlanStrategyProposal: Schema.optional(WorkflowBoardCliNativePlanStrategyProposal),
  strategy: Schema.optional(
    Schema.Struct({
      kind: Schema.Literals(["outcomes", "risk-first", "expand-contract", "custom"]),
      rationale: Schema.optional(Schema.String),
      granularity: Schema.optional(Schema.Literals(["coarse", "balanced", "fine"])),
      outcomes: Schema.Array(
        Schema.Struct({
          id: Schema.String,
          statement: Schema.String,
          acceptanceIds: Schema.Array(Schema.String),
          taskIds: Schema.Array(Schema.String),
        }),
      ),
      risk: Schema.optional(
        Schema.Struct({
          uncertainty: Schema.String,
          probeTaskId: Schema.String,
          dependentTaskIds: Schema.Array(Schema.String),
        }),
      ),
      migration: Schema.optional(
        Schema.Struct({
          compatibility: Schema.String,
          transition: Schema.String,
          retirementTaskIds: Schema.Array(Schema.String),
          prerequisites: Schema.Array(
            Schema.Struct({ path: Schema.String, digest: Schema.String }),
          ),
        }),
      ),
    }),
  ),
  diagnostics: Schema.Array(Schema.String),
  prerequisites: Schema.Array(
    Schema.Struct({
      path: Schema.String,
      expectedDigest: Schema.String,
      observedDigest: Schema.optional(Schema.String),
      status: Schema.Literals(["matches", "mismatch", "unavailable", "invalid"]),
    }),
  ),
  prerequisitesTruncated: Schema.Boolean,
});
export type WorkflowBoardCliStrategyPreview = typeof WorkflowBoardCliStrategyPreview.Type;

export const WorkflowBoardCliTestingMethodPreview = Schema.Struct({
  methods: Schema.Array(
    Schema.Struct({
      taskId: Schema.String,
      method: Schema.Literals(["test-first", "regression-first", "existing-checks"]),
      behavior: Schema.String,
      testInterface: Schema.String,
      limitations: Schema.Array(Schema.String),
    }),
  ),
  diagnostics: Schema.Array(Schema.String),
  evidenceBoundary: Schema.Literal("declared_methodology"),
});
export type WorkflowBoardCliTestingMethodPreview = typeof WorkflowBoardCliTestingMethodPreview.Type;

export const WorkflowBoardCliComparisonPreview = Schema.Struct({
  comparisons: Schema.Array(WorkflowBoardCliDesignComparison),
  history: Schema.Array(
    Schema.Struct({
      sourcePath: Schema.String,
      sourceDigest: Schema.String,
      comparison: Schema.optional(WorkflowBoardCliDesignComparison),
      sourceDocument: Schema.Unknown,
      sourceText: Schema.optional(Schema.String),
    }),
  ),
  diagnostics: Schema.Array(Schema.String),
  historyTruncated: Schema.Boolean,
  authorityBoundary: Schema.Literal("historical_source"),
});
export type WorkflowBoardCliComparisonPreview = typeof WorkflowBoardCliComparisonPreview.Type;

export const WorkflowBoardCliImportNativeCheckTranslation = Schema.Struct({
  criterionId: TrimmedNonEmptyString,
  methodId: TrimmedNonEmptyString,
  kind: Schema.Literals(["task_check", "integration_check"]),
  sourceCommand: Schema.String,
  expectedObservation: Schema.String,
  taskIds: Schema.Array(TrimmedNonEmptyString),
  taskId: Schema.optional(TrimmedNonEmptyString),
  notApplicableWhen: Schema.optional(Schema.String),
  plannedCheck: WorkflowBoardPlannedCheck,
  limitations: Schema.Array(Schema.String),
});
export type WorkflowBoardCliImportNativeCheckTranslation =
  typeof WorkflowBoardCliImportNativeCheckTranslation.Type;

/** Source-only manual/external procedure; a native phase, route, and approval remain required. */
export const WorkflowBoardCliManualExternalProcedureProposal = Schema.Struct({
  criterionId: TrimmedNonEmptyString,
  methodId: TrimmedNonEmptyString,
  kind: Schema.Literals(["manual", "external"]),
  procedure: TrimmedNonEmptyString,
  expectedObservation: TrimmedNonEmptyString,
  sourcePath: TrimmedNonEmptyString,
  sourceDigest: TrimmedNonEmptyString,
  taskIds: Schema.Array(TrimmedNonEmptyString),
  notApplicableWhen: Schema.optional(TrimmedNonEmptyString),
  authorityBoundary: Schema.Literal("proposalOnly"),
  requiresNativePhaseConfirmation: Schema.Literal(true),
  requiresNativeRouteConfirmation: Schema.Literal(true),
  requiresNativeApproval: Schema.Literal(true),
});
export type WorkflowBoardCliManualExternalProcedureProposal =
  typeof WorkflowBoardCliManualExternalProcedureProposal.Type;

export const WorkflowBoardCliAcceptancePlanProposal = Schema.Struct({
  criterionId: Schema.String,
  methods: Schema.Array(
    Schema.Struct({
      id: Schema.String,
      kind: Schema.Literals(["taskCheck", "integrationCheck"]),
      taskIds: Schema.Array(Schema.String),
      taskId: Schema.optional(Schema.String),
      sourceCommand: Schema.String,
      plannedCheck: WorkflowBoardPlannedCheck,
      expectedObservation: Schema.Struct({
        kind: Schema.Literal("checkObservation"),
        text: Schema.String,
      }),
    }),
  ),
  notApplicableWhen: Schema.optional(Schema.String),
  authorityBoundary: Schema.Literal("proposalOnly"),
  requiresNativeProcedureConfirmation: Schema.Literal(true),
  requiresRouteConfirmation: Schema.Literal(true),
});
export type WorkflowBoardCliAcceptancePlanProposal =
  typeof WorkflowBoardCliAcceptancePlanProposal.Type;

const WorkflowBoardCliImportPreparationReview = Schema.Struct({
  nativePreparationProposal: Schema.optional(WorkflowBoardCliNativePreparationProposal),
  planningDecisionPreview: Schema.optional(WorkflowBoardCliPlanningDecisionPreview),
  nativeAcceptancePlanProposals: Schema.optional(
    Schema.Array(WorkflowBoardCliAcceptancePlanProposal),
  ),
  nativeAcceptancePlanProposalsTruncated: Schema.optional(Schema.Boolean),
  comparisonPreview: Schema.optional(WorkflowBoardCliComparisonPreview),
  testingMethodPreview: Schema.optional(WorkflowBoardCliTestingMethodPreview),
  strategyPreview: Schema.optional(WorkflowBoardCliStrategyPreview),
  nativeCheckTranslations: Schema.optional(
    Schema.Array(WorkflowBoardCliImportNativeCheckTranslation),
  ),
  nativeCheckAlternatives: Schema.optional(
    Schema.Array(WorkflowBoardCliImportNativeCheckTranslation),
  ),
  nativeCheckAlternativesTruncated: Schema.optional(Schema.Boolean),
  nativeCheckTranslationDiagnostics: Schema.optional(Schema.Array(Schema.String)),
  nativeManualExternalProcedureProposals: Schema.optional(
    Schema.Array(WorkflowBoardCliManualExternalProcedureProposal),
  ),
  schemaVersion: Schema.String,
  assessment: Schema.Struct({
    schemaVersion: Schema.String,
    policyVersion: PositiveInt,
    specId: Schema.String,
    inputFingerprint: Schema.String,
    stageDecisions: Schema.Array(
      Schema.Struct({
        stage: Schema.String,
        decision: Schema.String,
        rationale: Schema.String,
        evidenceRefs: Schema.Array(Schema.String),
      }),
    ),
    unresolvedDecisions: Schema.Array(Schema.String),
    predecessorSpecId: Schema.optional(Schema.String),
  }),
  specArtifacts: Schema.Array(WorkflowBoardCliImportPreparationArtifact),
  planArtifacts: Schema.Array(WorkflowBoardCliImportPreparationArtifact),
  sourceDocument: Schema.Json,
});

export const WorkflowBoardCliAcceptanceReceiptPreview = Schema.Struct({
  sourcePath: Schema.String,
  sourceDigest: Schema.String,
  status: Schema.Literal("historical"),
  receipt: Schema.optional(
    Schema.Struct({
      schemaVersion: Schema.String,
      specId: Schema.String,
      planFingerprint: Schema.String,
      approvalId: Schema.String,
      productFingerprint: Schema.String,
      recordedAt: Schema.String,
      recordedBy: Schema.String,
    }),
  ),
  entries: Schema.Array(
    Schema.Struct({
      criterionId: Schema.String,
      sourceStatus: Schema.Literals(["passed", "failed", "not_applicable"]),
      note: Schema.optional(Schema.String),
      methodId: Schema.optional(Schema.String),
      selectedMethod: Schema.optional(WorkflowBoardCliImportPreparationMethod),
      notApplicableWhen: Schema.optional(Schema.String),
      evidenceRef: Schema.optional(Schema.String),
      evidenceDigest: Schema.optional(Schema.String),
      boundary: Schema.Literal("unrecorded"),
    }),
  ),
  truncated: Schema.Boolean,
  diagnostics: Schema.Array(Schema.String),
  sourceDocument: Schema.Json,
});
export type WorkflowBoardCliAcceptanceReceiptPreview =
  typeof WorkflowBoardCliAcceptanceReceiptPreview.Type;

export const WorkflowBoardCliImportSpecManifestEntry = Schema.Struct({
  acceptanceReceipt: Schema.optional(WorkflowBoardCliAcceptanceReceiptPreview),
  specId: TrimmedNonEmptyString,
  specPath: Schema.NullOr(WorkflowBoardArtifactKey),
  preparationPath: Schema.NullOr(WorkflowBoardArtifactKey),
  preparationDigest: Schema.NullOr(TrimmedNonEmptyString),
  preparationPolicyVersion: Schema.NullOr(PositiveInt),
  predecessorSpecId: Schema.optionalKey(Schema.String),
  originalInputFingerprint: Schema.optionalKey(Schema.String),
  preparationAcceptanceMappings: Schema.optional(
    Schema.Array(WorkflowBoardCliImportPreparationMapping),
  ),
  preparationReview: Schema.optional(WorkflowBoardCliImportPreparationReview),
  preparationReviewError: Schema.optional(Schema.String),
});
export type WorkflowBoardCliImportSpecManifestEntry =
  typeof WorkflowBoardCliImportSpecManifestEntry.Type;

export const WorkflowBoardCliImportSourceSystem = Schema.Literals(["legion-cli"]);
export type WorkflowBoardCliImportSourceSystem = typeof WorkflowBoardCliImportSourceSystem.Type;

export const WorkflowBoardCliImportOwner = Schema.Literals(["legioncode"]);
export type WorkflowBoardCliImportOwner = typeof WorkflowBoardCliImportOwner.Type;

export const WorkflowBoardCliSourceInputManifest = Schema.Struct({
  captureVersion: PositiveInt,
  sourceDigest: TrimmedNonEmptyString,
  fileCount: NonNegativeInt,
  omittedFileCount: NonNegativeInt,
  files: Schema.Array(
    Schema.Struct({ path: WorkflowBoardArtifactKey, digest: TrimmedNonEmptyString }),
  ),
});

const CliAdoptionBlocker = Schema.Struct({
  field: TrimmedNonEmptyString,
  code: TrimmedNonEmptyString,
  message: TrimmedNonEmptyString,
});
const CliAdoptionSourceInput = Schema.Struct({
  path: TrimmedNonEmptyString,
  digest: TrimmedNonEmptyString,
});
const NullableSourceText = Schema.NullOr(Schema.String);
const NullableSourceTexts = Schema.NullOr(Schema.Array(Schema.String));
const WorkflowBoardCliAssuranceSource = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-cli-assurance-source/v1"),
  sourceDigest: TrimmedNonEmptyString,
  specId: TrimmedNonEmptyString,
  records: Schema.Array(
    Schema.Struct({
      key: Schema.String,
      sourcePath: Schema.String,
      source: Schema.NullOr(CliAdoptionSourceInput),
      sourcePointer: Schema.String,
      sourceSpecId: NullableSourceText,
      sourceSpec: Schema.NullOr(CliAdoptionSourceInput),
      kind: Schema.Literals([
        "plan",
        "approval",
        "execution",
        "checkEvidence",
        "acceptanceMethod",
        "unknown",
      ]),
      schemaVersion: NullableSourceText,
      payloadDigest: NullableSourceText,
      payload: Schema.Unknown,
      validatorCount: Schema.NullOr(NonNegativeInt),
      validators: Schema.Array(
        Schema.Struct({
          index: NonNegativeInt,
          id: NullableSourceText,
          extensionRef: NullableSourceText,
          extensionCheckId: NullableSourceText,
          componentDigest: NullableSourceText,
          inputUnitIds: NullableSourceTexts,
          inputFiles: NullableSourceTexts,
          acceptanceIds: NullableSourceTexts,
          configuration: Schema.Unknown,
          payloadDigest: Schema.String,
          blockers: Schema.Array(CliAdoptionBlocker),
        }),
      ),
      methods: Schema.Array(
        Schema.Struct({
          index: NonNegativeInt,
          id: NullableSourceText,
          validatorId: NullableSourceText,
          expectedObservation: NullableSourceText,
          payloadDigest: Schema.String,
          blockers: Schema.Array(CliAdoptionBlocker),
        }),
      ),
      blockers: Schema.Array(CliAdoptionBlocker),
    }),
  ),
  unavailableCount: NonNegativeInt,
  omittedSourceCount: NonNegativeInt,
  omittedSourcesDigest: NullableSourceText,
  digest: TrimmedNonEmptyString,
});
const CliAdoptionObligations = Schema.Struct({
  schemaVersion: Schema.Literals([
    "legioncode-cli-spec-obligations/v1",
    "legioncode-cli-plan-obligations/v1",
  ]),
  sourceDigest: TrimmedNonEmptyString,
  proposalDigest: TrimmedNonEmptyString,
  specId: TrimmedNonEmptyString,
  selectedSpec: Schema.NullOr(CliAdoptionSourceInput),
  obligations: Schema.Array(
    Schema.Struct({
      kind: Schema.Literals([
        "assessment",
        "assessment_lineage",
        "applicability",
        "artifact",
        "artifact_input",
        "criterion",
        "decision",
        "decision_unknown",
        "decision_reference",
        "knowledge_input",
        "source_extension",
        "task",
        "task_ownership",
        "task_hierarchy",
        "task_contract",
        "testing_intent",
        "strategy",
        "granularity",
        "strategy_prerequisite",
        "acceptance_method",
      ]),
      key: TrimmedNonEmptyString,
      digest: TrimmedNonEmptyString,
      sourceRefs: Schema.Array(CliAdoptionSourceInput),
      payload: Schema.optionalKey(Schema.Json),
      blockers: Schema.Array(CliAdoptionBlocker),
    }),
  ).check(Schema.isMaxLength(256)),
  unavailableCount: NonNegativeInt,
  digest: TrimmedNonEmptyString,
});
export const WorkflowBoardCliAdoptionDraft = Schema.Struct({
  assuranceSource: Schema.optionalKey(WorkflowBoardCliAssuranceSource),
  schemaVersion: Schema.Literal("legioncode-cli-adoption/v1"),
  sourceDigest: TrimmedNonEmptyString,
  preparationProposalDigest: TrimmedNonEmptyString,
  preparationSource: WorkflowBoardCliNativePreparationProposal.fields.source,
  artifactIdentityRule: TrimmedNonEmptyString,
  adoptedBy: TrimmedNonEmptyString,
  adoptedAt: IsoDateTime,
  authorityDigest: TrimmedNonEmptyString,
  blockers: Schema.Array(CliAdoptionBlocker).check(Schema.isMaxLength(65)),
  specObligations: Schema.optionalKey(CliAdoptionObligations),
  planObligations: Schema.optionalKey(CliAdoptionObligations),
  historicalMethodChoices: Schema.optionalKey(
    Schema.Struct({
      schemaVersion: Schema.Literal("legioncode-cli-method-history/v1"),
      sourceDigest: TrimmedNonEmptyString,
      specId: TrimmedNonEmptyString,
      sourcePath: TrimmedNonEmptyString,
      sourceFileDigest: Schema.NullOr(TrimmedNonEmptyString),
      state: Schema.Literals(["absent", "captured", "unavailable"]),
      receipt: Schema.NullOr(WorkflowBoardCliAcceptanceReceiptPreview),
      digest: TrimmedNonEmptyString,
    }),
  ),
});

const WorkflowBoardCliSourceGuidance = Schema.Literals(["guided", "balanced", "direct"]);
export const WorkflowBoardCliAssistanceHistory = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-cli-assistance-history/v1"),
  historicalOnly: Schema.Literal(true),
  restoredAuthority: Schema.Literal("none"),
  records: Schema.Array(
    Schema.Struct({
      sourcePath: TrimmedNonEmptyString,
      sourceDigest: Schema.NullOr(TrimmedNonEmptyString),
      sourceText: Schema.NullOr(Schema.String),
      sourceDocument: Schema.Unknown,
      session: Schema.NullOr(
        Schema.Struct({
          schemaVersion: Schema.Literal("legion-cli-assistance/v1"),
          sessionId: TrimmedNonEmptyString,
          specId: Schema.NullOr(TrimmedNonEmptyString),
          guidance: WorkflowBoardCliSourceGuidance,
          paused: Schema.Boolean,
          cursor: Schema.Struct({
            stage: TrimmedNonEmptyString,
            questionId: Schema.optionalKey(TrimmedNonEmptyString),
            round: NonNegativeInt,
          }),
          decisionIds: Schema.Array(TrimmedNonEmptyString),
          comparisonIds: Schema.Array(TrimmedNonEmptyString),
        }),
      ),
      association: Schema.Literals(["selectedSpec", "otherSpec", "unallocated", "unknown"]),
      nativeGuidanceProposal: Schema.NullOr(WorkflowBoardCliSourceGuidance),
      diagnostics: Schema.Array(Schema.String),
    }),
  ).check(Schema.isMaxLength(33)),
  truncated: Schema.Boolean,
  compatibilityBlockers: Schema.Array(Schema.String),
});
export type WorkflowBoardCliAssistanceHistory = typeof WorkflowBoardCliAssistanceHistory.Type;

export const WorkflowBoardCliImportProvenance = Schema.Struct({
  adoption: Schema.optionalKey(WorkflowBoardCliAdoptionDraft),
  assistanceHistory: Schema.optionalKey(WorkflowBoardCliAssistanceHistory),
  sourceSystem: WorkflowBoardCliImportSourceSystem,
  sourceCliDir: WorkflowBoardArtifactKey,
  sourceSpecId: TrimmedNonEmptyString,
  owner: WorkflowBoardCliImportOwner,
  importedAt: IsoDateTime,
  lastSyncedAt: IsoDateTime,
  sourceDigest: Schema.NullOr(TrimmedNonEmptyString),
  sourceInputManifest: Schema.optional(WorkflowBoardCliSourceInputManifest),
  decisionIds: Schema.Array(TrimmedNonEmptyString),
  assumptionIds: Schema.Array(TrimmedNonEmptyString),
  acceptanceCriterionIds: Schema.Array(TrimmedNonEmptyString),
  historicalReceipts: Schema.Array(WorkflowBoardCliImportHistoricalReceipt),
  unsupportedPolicies: Schema.Array(WorkflowBoardCliImportUnsupportedPolicy),
  acknowledgedPolicies: Schema.Array(TrimmedNonEmptyString),
  missingLogNotes: Schema.Array(WorkflowBoardCliImportMissingLogNote),
  preservedArtifactPaths: Schema.Array(WorkflowBoardArtifactKey),
  assurancePolicySummary: Schema.NullOr(Schema.String),
});
export type WorkflowBoardCliImportProvenance = typeof WorkflowBoardCliImportProvenance.Type;

export const WorkflowBoardPreviewCliImportInput = Schema.Struct({
  projectId: ProjectId,
  cliDir: Schema.optional(WorkflowBoardSafeInputPath),
  specId: Schema.optional(TrimmedNonEmptyString),
});
export type WorkflowBoardPreviewCliImportInput = typeof WorkflowBoardPreviewCliImportInput.Type;

export const WorkflowBoardApplyCliImportInput = Schema.Struct({
  projectId: ProjectId,
  cliDir: Schema.optional(WorkflowBoardSafeInputPath),
  specId: Schema.optional(TrimmedNonEmptyString),
  expectedSourceDigest: Schema.optional(TrimmedNonEmptyString),
  acknowledgeUnsupportedPolicies: Schema.optional(Schema.Boolean),
  acknowledgedPolicies: Schema.optional(Schema.Array(TrimmedNonEmptyString)),
  modelSelection: Schema.optional(ModelSelection),
  runtimeMode: Schema.optional(RuntimeMode),
  interactionMode: Schema.optional(ProviderInteractionMode),
  workspaceStrategy: Schema.optional(OrchestrationV2ThreadLaunchWorkspaceStrategy),
});
export type WorkflowBoardApplyCliImportInput = typeof WorkflowBoardApplyCliImportInput.Type;

export const WorkflowBoardCliMethodCatalogDraft = Schema.Struct({
  sourceDigest: TrimmedNonEmptyString,
  manifestDigest: TrimmedNonEmptyString,
  historicalDigest: TrimmedNonEmptyString,
  requiredLocalFields: Schema.Array(Schema.Literals(["phase", "boundary", "fixtures", "route"])),
  criteria: Schema.Array(
    Schema.Struct({
      criterionId: TrimmedNonEmptyString,
      taskIds: Schema.Array(TrimmedNonEmptyString),
      notApplicableWhen: Schema.NullOr(TrimmedNonEmptyString),
      methodSelection: Schema.Literals(["sole_method", "explicit_method"]),
      sourceKey: TrimmedNonEmptyString,
      sourceDigest: TrimmedNonEmptyString,
      methods: Schema.Array(
        Schema.Struct({
          id: TrimmedNonEmptyString,
          kind: Schema.Literals(["manual", "external"]),
          procedure: TrimmedNonEmptyString,
          expectedObservation: TrimmedNonEmptyString,
          sourceDigest: TrimmedNonEmptyString,
        }),
      ),
    }),
  ),
});
export type WorkflowBoardCliMethodCatalogDraft = typeof WorkflowBoardCliMethodCatalogDraft.Type;
export const WorkflowBoardCliIntegrationCatalogDraft = Schema.Struct({
  sourceDigest: TrimmedNonEmptyString,
  manifestDigest: TrimmedNonEmptyString,
  historicalDigest: TrimmedNonEmptyString,
  integrationSource: CliAdoptionSourceInput,
  requiredLocalFields: Schema.Array(
    Schema.Literals(["procedure", "phase", "boundary", "fixtures", "route"]),
  ),
  criteria: Schema.Array(
    Schema.Struct({
      criterionId: TrimmedNonEmptyString,
      taskIds: Schema.Array(TrimmedNonEmptyString),
      notApplicableWhen: Schema.NullOr(TrimmedNonEmptyString),
      methodSelection: Schema.Literals(["sole_method", "explicit_method"]),
      sourceKey: TrimmedNonEmptyString,
      sourceDigest: TrimmedNonEmptyString,
      methods: Schema.Array(
        Schema.Struct({
          id: TrimmedNonEmptyString,
          kind: Schema.Literal("integrationCheck"),
          sourceCommand: TrimmedNonEmptyString,
          argv: WorkflowBoardArgvCommand,
          expectedObservation: Schema.Union([
            Schema.Struct({ kind: Schema.Literal("exitCode"), exitCode: Schema.Literal(0) }),
            Schema.Struct({
              kind: Schema.Literal("checkObservation"),
              text: TrimmedNonEmptyString,
            }),
          ]),
          sourceDigest: TrimmedNonEmptyString,
        }),
      ),
    }),
  ),
});
export type WorkflowBoardCliIntegrationCatalogDraft =
  typeof WorkflowBoardCliIntegrationCatalogDraft.Type;
export const WorkflowBoardCliMixedCatalogDraft = Schema.Struct({
  sourceDigest: TrimmedNonEmptyString,
  manifestDigest: TrimmedNonEmptyString,
  historicalDigest: TrimmedNonEmptyString,
  integrationSource: Schema.optionalKey(CliAdoptionSourceInput),
  criteria: Schema.Array(
    Schema.Struct({
      criterionId: TrimmedNonEmptyString,
      taskIds: Schema.Array(TrimmedNonEmptyString),
      notApplicableWhen: Schema.NullOr(TrimmedNonEmptyString),
      methodSelection: Schema.Literals(["sole_method", "explicit_method"]),
      sourceKey: TrimmedNonEmptyString,
      sourceDigest: TrimmedNonEmptyString,
      methods: Schema.Array(
        Schema.Struct({
          id: TrimmedNonEmptyString,
          kind: Schema.Literals([
            "taskCheck",
            "integrationCheck",
            "manual",
            "external",
            "assurance",
          ]),
          taskId: Schema.optionalKey(TrimmedNonEmptyString),
          sourceCommand: Schema.optionalKey(TrimmedNonEmptyString),
          argv: Schema.optionalKey(WorkflowBoardArgvCommand),
          procedure: Schema.optionalKey(TrimmedNonEmptyString),
          expectedObservation: WorkflowBoardExpectedObservation,
          sourceDigest: TrimmedNonEmptyString,
          requiredLocalFields: Schema.Array(
            Schema.Literals(["procedure", "phase", "boundary", "fixtures", "route"]),
          ),
        }).check(
          Schema.makeFilter(
            (method) =>
              method.kind !== "assurance" ||
              (method.taskId === undefined &&
                method.sourceCommand === undefined &&
                method.argv === undefined &&
                method.procedure === undefined &&
                method.expectedObservation.kind === "observation" &&
                method.requiredLocalFields.length === 0),
            { message: "Imported Assurance obtains its procedure only from a trusted binding." },
          ),
        ),
      ),
    }),
  ),
});
export type WorkflowBoardCliMixedCatalogDraft = typeof WorkflowBoardCliMixedCatalogDraft.Type;
export const WorkflowBoardCliLocalMethodFacts = Schema.Struct({
  criterionId: TrimmedNonEmptyString,
  methodId: TrimmedNonEmptyString,
  phase: WorkflowBoardAcceptancePhase,
  boundary: WorkflowBoardAcceptanceBoundary,
  fixtures: Schema.Array(TrimmedNonEmptyString),
  route: Schema.Literals([
    "manualHumanObservation",
    "externalHumanObservation",
    "integrationCommand",
    "taskCommand",
  ]),
  externalSource: Schema.NullOr(TrimmedNonEmptyString),
});
export type WorkflowBoardCliLocalMethodFacts = typeof WorkflowBoardCliLocalMethodFacts.Type;
export const WorkflowBoardCliMethodCompletionResult = Schema.Struct({
  receiptId: TrimmedNonEmptyString,
  receiptDigest: TrimmedNonEmptyString,
  projectId: ProjectId,
  cardId: TrimmedNonEmptyString,
  cardRevision: PositiveInt,
  planDigest: TrimmedNonEmptyString,
  manifestDigest: TrimmedNonEmptyString,
  catalogDigest: TrimmedNonEmptyString,
  historicalDigest: TrimmedNonEmptyString,
  specReceiptId: TrimmedNonEmptyString,
  specReceiptDigest: TrimmedNonEmptyString,
  predecessorReceiptId: Schema.optionalKey(Schema.NullOr(TrimmedNonEmptyString)),
  recordedBy: TrimmedNonEmptyString,
  recordedAt: IsoDateTime,
});
const WorkflowBoardCliMethodCompletionReview = Schema.Struct({
  status: Schema.Literals(["pending", "confirmable", "confirmed", "stale", "blocked"]),
  expectedRevision: PositiveInt,
  planDigest: Schema.NullOr(TrimmedNonEmptyString),
  manifestDigest: Schema.NullOr(TrimmedNonEmptyString),
  catalogDigest: Schema.NullOr(TrimmedNonEmptyString),
  historicalDigest: Schema.NullOr(TrimmedNonEmptyString),
  predecessorReceiptId: Schema.NullOr(TrimmedNonEmptyString),
  receipt: Schema.NullOr(WorkflowBoardCliMethodCompletionResult),
  blocker: Schema.NullOr(Schema.String),
});

export const WorkflowBoardCliAdoptionCompatibility = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-cli-adoption-compatibility/v1"),
  sourceDigest: TrimmedNonEmptyString,
  proposalDigest: Schema.NullOr(TrimmedNonEmptyString),
  specManifestDigest: Schema.NullOr(TrimmedNonEmptyString),
  planManifestDigest: Schema.NullOr(TrimmedNonEmptyString),
  verdict: Schema.Literals(["supportedDraft", "needsNativeInput", "unsupported"]),
  assuranceSource: Schema.optionalKey(WorkflowBoardCliAssuranceSource),
  methodCatalogDraft: Schema.optionalKey(WorkflowBoardCliMethodCatalogDraft),
  integrationCatalogDraft: Schema.optionalKey(WorkflowBoardCliIntegrationCatalogDraft),
  mixedCatalogDraft: Schema.optionalKey(WorkflowBoardCliMixedCatalogDraft),
  requiredNativeInputs: Schema.optionalKey(
    Schema.Array(
      Schema.Literals([
        "acceptanceMethods",
        "integrationMethods",
        "mixedMethods",
        "orderedTesting",
        "riskProbeExit",
        "retirementChecks",
        "componentAssurance",
      ]),
    ),
  ),
  blockers: Schema.Array(CliAdoptionBlocker),
  compatibilityDigest: TrimmedNonEmptyString,
});

export const WorkflowBoardAdoptAssessedCliDraftInput = Schema.Struct({
  draft: Schema.Struct({
    source: WorkflowBoardApplyCliImportInput,
    preparationProposal: WorkflowBoardCliNativePreparationProposal,
  }),
  expectedCompatibilityDigest: TrimmedNonEmptyString,
});
export type WorkflowBoardAdoptAssessedCliDraftInput =
  typeof WorkflowBoardAdoptAssessedCliDraftInput.Type;

const CliAdoptionPhaseReview = Schema.Struct({
  status: Schema.Literals(["pending", "blocked", "confirmable", "confirmed", "approved"]),
  manifestDigest: Schema.NullOr(TrimmedNonEmptyString),
  subjectDigest: Schema.NullOr(TrimmedNonEmptyString),
  predecessorReceiptId: Schema.NullOr(TrimmedNonEmptyString),
  currentReceiptId: Schema.NullOr(TrimmedNonEmptyString),
  approvedSpecReceiptId: Schema.NullOr(TrimmedNonEmptyString),
  blocker: Schema.NullOr(Schema.String),
});
export const WorkflowBoardCliAdoptionReview = Schema.Struct({
  componentAssurance: Schema.optionalKey(WorkflowBoardComponentAssuranceCardState),
  sourceDigest: TrimmedNonEmptyString,
  sourceOmitsGranularity: Schema.optionalKey(Schema.Boolean),
  spec: CliAdoptionPhaseReview,
  plan: CliAdoptionPhaseReview,
  suggestedPlan: Schema.optionalKey(WorkflowBoardPlanDocument),
  methodCatalogDraft: Schema.optionalKey(WorkflowBoardCliMethodCatalogDraft),
  integrationCatalogDraft: Schema.optionalKey(WorkflowBoardCliIntegrationCatalogDraft),
  mixedCatalogDraft: Schema.optionalKey(WorkflowBoardCliMixedCatalogDraft),
  methodInputPlan: Schema.optionalKey(WorkflowBoardPlanDocument),
  methodCompletion: Schema.optionalKey(WorkflowBoardCliMethodCompletionReview),
});
