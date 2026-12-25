import * as Schema from "effect/Schema";
import { GitPreparePullRequestThreadInput, GitRunStackedActionInput } from "./git.ts";
import {
  AuthAccessWriteScope,
  AuthEnvironmentMaintainScope,
  AuthFilesystemReadScope,
  AuthFilesystemWriteScope,
  AuthOrchestrationOperateScope,
  AuthOrchestrationReadScope,
  AuthPreviewOperateScope,
  AuthProvidersManageScope,
  AuthSettingsWriteScope,
  AuthSourceControlWriteScope,
  AuthTerminalOperateScope,
  type AuthEnvironmentScope,
} from "./auth.ts";
import { ORCHESTRATION_V2_WS_METHODS } from "./orchestrationV2.ts";
import { ProviderInstanceMutation } from "./providerInstance.ts";
import { WS_METHODS } from "./rpc.ts";
import { requiredScopesForServerSettingsPatch, ServerSettingsPatch } from "./settings.ts";

/** Incremental client enforcement; the server still authorizes every request. */
export const CLIENT_GUARDED_RPC_SCOPES = {
  [WS_METHODS.workflowBoardTilePropose]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardTileValidate]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardTileCancel]: AuthOrchestrationOperateScope,
  [WS_METHODS.architectureSnapshot]: AuthFilesystemReadScope,
  [WS_METHODS.architectureRefresh]: AuthFilesystemReadScope,
  [WS_METHODS.architectureImpact]: AuthFilesystemReadScope,
  [WS_METHODS.architectureSource]: AuthFilesystemReadScope,
  [WS_METHODS.architectureImports]: AuthFilesystemReadScope,
  [WS_METHODS.providerAuthRemoveMethod]: AuthProvidersManageScope,
  // An MCP sign-in stores a credential for the agent, as an account sign-in does.
  [WS_METHODS.providerMcpSignInStart]: AuthProvidersManageScope,
  [WS_METHODS.providerMcpSignInComplete]: AuthProvidersManageScope,
  [WS_METHODS.previewClose]: AuthPreviewOperateScope,
  // Stopping a server signals its processes, as closing a terminal does.
  [WS_METHODS.previewStopLocalServer]: AuthTerminalOperateScope,
  [WS_METHODS.serverRunStorageCleanup]: AuthSettingsWriteScope,
  [WS_METHODS.serverUpdateSettings]: AuthSettingsWriteScope,
  // Restarts the server, as an update does.
  [WS_METHODS.serverReclaimDatabaseSpace]: AuthEnvironmentMaintainScope,
  [WS_METHODS.serverCheckOtlpEndpoint]: AuthSettingsWriteScope,
  [WS_METHODS.serverCheckSecretSource]: AuthSettingsWriteScope,
  // Listing models spends the stored API key, so only those who can choose a model may.
  [WS_METHODS.serverListTextGeneratorModels]: AuthSettingsWriteScope,
  [WS_METHODS.serverRefreshProviders]: AuthOrchestrationReadScope,
  [WS_METHODS.pullRequestsRunAction]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsUpdate]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsComment]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsUpdateComment]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsSubmitReview]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsReplyToThread]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsSetThreadResolution]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsSetReaction]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsSetFilesViewed]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsRequestReviewers]: AuthSourceControlWriteScope,
  [WS_METHODS.pullRequestsSetLabels]: AuthSourceControlWriteScope,
  [WS_METHODS.issuesCreate]: AuthSourceControlWriteScope,
  [WS_METHODS.issuesComment]: AuthSourceControlWriteScope,
  [WS_METHODS.issuesUpdate]: AuthSourceControlWriteScope,
  [WS_METHODS.issuesSetState]: AuthSourceControlWriteScope,
  [WS_METHODS.issuesReact]: AuthSourceControlWriteScope,
  // A tracker credential and a project's binding are settings, saved under the same grant.
  [WS_METHODS.issueTrackersConnect]: AuthSettingsWriteScope,
  [WS_METHODS.issueTrackersBindProject]: AuthSettingsWriteScope,
  // Writing a guide runs a model on this environment's providers, which reading one does not.
  [WS_METHODS.pullRequestsGenerateReviewGuide]: AuthOrchestrationOperateScope,
  [WS_METHODS.projectsCreateFromThread]: AuthOrchestrationOperateScope,
  [WS_METHODS.projectsWriteFile]: AuthFilesystemWriteScope,
  [WS_METHODS.sourceControlCloneRepository]: AuthSourceControlWriteScope,
  [WS_METHODS.sourceControlPublishRepository]: AuthSourceControlWriteScope,
  [WS_METHODS.sourceControlStar]: AuthSourceControlWriteScope,
  // Signing in replaces the server's GitHub credential, as saving a token in Settings does.
  [WS_METHODS.sourceControlSignInStart]: AuthSettingsWriteScope,
  [WS_METHODS.sourceControlSignInWait]: AuthSettingsWriteScope,
  [WS_METHODS.sourceControlSignInCancel]: AuthSettingsWriteScope,
  [WS_METHODS.projectCloneStart]: AuthSourceControlWriteScope,
  [WS_METHODS.projectCloneCancel]: AuthSourceControlWriteScope,
  [WS_METHODS.projectCloneRetry]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsPull]: AuthSourceControlWriteScope,
  [WS_METHODS.gitRunStackedAction]: AuthSourceControlWriteScope,
  [WS_METHODS.gitPreparePullRequestThread]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsCreateWorktree]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsRemoveWorktree]: AuthSourceControlWriteScope,
  [WS_METHODS.workspaceAddTaskFolderRepository]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsCreateRef]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsSwitchRef]: AuthSourceControlWriteScope,
  [WS_METHODS.vcsInit]: AuthSourceControlWriteScope,

  // Starts an agent session on this environment that can read its logs and database.
  [WS_METHODS.serverPrepareTriage]: AuthOrchestrationOperateScope,
  [WS_METHODS.scheduledTasksUpsert]: AuthOrchestrationOperateScope,
  [WS_METHODS.scheduledTasksSetEnabled]: AuthOrchestrationOperateScope,
  [WS_METHODS.scheduledTasksDelete]: AuthOrchestrationOperateScope,
  [WS_METHODS.scheduledTasksRunNow]: AuthOrchestrationOperateScope,
  [WS_METHODS.scheduledTasksRotateWebhookToken]: AuthOrchestrationOperateScope,
  [ORCHESTRATION_V2_WS_METHODS.stopWorkflow]: AuthOrchestrationOperateScope,
  // An answer, a resume and a cancel each decide what a run's agents do next.
  [WS_METHODS.workflowsAnswer]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowsResume]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowsCancel]: AuthOrchestrationOperateScope,
  // The server runs this file: saving it is running code there, as a terminal does.
  [WS_METHODS.workflowsSaveDefinition]: AuthTerminalOperateScope,
  [WS_METHODS.workflowsDeleteDefinition]: AuthTerminalOperateScope,
  // Force stop kills agent processes, as Stop on a terminal does.
  [ORCHESTRATION_V2_WS_METHODS.forceStopThread]: AuthOrchestrationOperateScope,
  // A guest link hands thread access to someone outside, like a pairing link.
  [WS_METHODS.guestShareCreate]: AuthAccessWriteScope,
  [WS_METHODS.peerLinksLink]: AuthAccessWriteScope,
  [WS_METHODS.peerLinksUnlink]: AuthAccessWriteScope,
  // A link lets every agent here reach the other environment: Settings' bar.
  [WS_METHODS.peerLinksAnswerRequest]: AuthAccessWriteScope,
  [WS_METHODS.peerLinksPairClient]: AuthAccessWriteScope,
  [WS_METHODS.peerLinksPairLink]: AuthAccessWriteScope,
  // Send stores and sends a report from a thread's turn: the bar of running that thread.
  [WS_METHODS.agentFeedbackAnswerRequest]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardSubscribe]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetCard]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardAssessIntakeSources]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetArtifact]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardCreateCard]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardUpdateSpec]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardApproveSpec]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardStartStage]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardExploreStep]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardChallengeStep]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardUpdatePlan]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardApprovePlan]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardSelectAcceptanceMethod]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardReturnForRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardUnlinkChat]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetCardDiff]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardPauseCard]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardResumeCard]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRetryStep]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardProposeAmendment]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardResolveFinding]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetReviewRemediation]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardQualifyReviewFinding]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardAuthorizeStageDraft]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetStageDraftAuthorization]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRevokeStageDraftAuthorization]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRecordManualAcceptance]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardApproveDelivery]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliImport]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardApplyCliImport]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchGetContextPack]: AuthOrchestrationReadScope,
  [WS_METHODS.workbenchRefreshContextPack]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchGetHarnessHealth]: AuthOrchestrationReadScope,
  [WS_METHODS.workbenchSetAutonomyMode]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchUpdateHarnessPolicy]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchQualifyRuntime]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchListLessons]: AuthOrchestrationReadScope,
  [WS_METHODS.workbenchProposeLesson]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchResolveLesson]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchListArchives]: AuthOrchestrationReadScope,
  [WS_METHODS.workbenchArchiveRun]: AuthOrchestrationOperateScope,
  [WS_METHODS.workbenchImportHermesYaml]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardAdoptAssessedCliDraft]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardConfirmCliSpecMapping]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardConfirmCliPlanMapping]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardCompleteCliMethodCatalog]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliDecisionAdoption]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardAdoptCliDecisionGraph]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardSelectCliComparisonOption]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliComponentAssurance]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardBindCliComponentAssurance]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRunCliComponentAssurance]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliComponentAssuranceSet]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardBindCliComponentAssuranceSet]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetCliComponentAssuranceSet]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardPreviewCliVerificationOutput]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetCliVerificationOutputHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardRunCliVerificationOutput]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliTitleReconciliation]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetCliTitleReconciliationHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardAcceptCliTitleReconciliation]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetCliTitleSourceReviewHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardProposeCliTitleSourceRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardReviewCliTitleSourceRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliSourceReturn]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetCliSourceReturnHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardReturnCliSourceForRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewCliOriginalSourceRestoration]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetCliOriginalSourceRestorationHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardAcceptCliOriginalSourceRestoration]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetProductTarget]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetDesign]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardInspectDesignSources]: AuthFilesystemReadScope,
  [WS_METHODS.workflowBoardApplyDesignCommand]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetRelease]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetRequirementTracePage]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardApplyReleaseCommand]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRunReleaseNativeCheck]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetLocalDeliveryTarget]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardRunLocalDelivery]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardReconcileLocalDelivery]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewIntegrationRef]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardAdvanceIntegrationRef]: AuthSourceControlWriteScope,
  [WS_METHODS.workflowBoardIntegrationRefRecovery]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardReconcileIntegrationRef]: AuthSourceControlWriteScope,
  [WS_METHODS.workflowBoardGetExecutionObjective]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardApplyExecutionObjectiveCommand]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardListDecisions]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardGetDecisionDelegations]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetDecisionGraph]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardSetDecisionGraph]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardManageDecisionDelegation]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardRecordDecisionFollowup]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardGetDecisionInvestigationProbeState]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardRunDecisionInvestigationProbe]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardPreviewDecisionRevision]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardProposeDecisionRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardAcceptDecisionRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardWithdrawDecisionRevision]: AuthOrchestrationOperateScope,
  [WS_METHODS.workflowBoardDecisionRevisionHistory]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardExportProductIntent]: AuthOrchestrationReadScope,
  [WS_METHODS.workflowBoardApplyProductCommand]: AuthOrchestrationOperateScope,
} as const;
export type ClientGuardedRpcTag = keyof typeof CLIENT_GUARDED_RPC_SCOPES;

const decodePrepareThread = Schema.decodeUnknownSync(GitPreparePullRequestThreadInput);
const decodeStackedAction = Schema.decodeUnknownSync(GitRunStackedActionInput);
const SettingsUpdate = Schema.Struct({
  patch: ServerSettingsPatch,
  providerInstanceMutation: Schema.optionalKey(ProviderInstanceMutation),
});
const decodeSettingsUpdate = Schema.decodeUnknownSync(Schema.toType(SettingsUpdate));

export function clientRpcRequiredScopes(
  method: string,
  input: unknown,
): readonly AuthEnvironmentScope[] {
  if (
    method === WS_METHODS.workflowBoardAdvanceIntegrationRef ||
    method === WS_METHODS.workflowBoardReconcileIntegrationRef
  ) {
    return [AuthSourceControlWriteScope, AuthOrchestrationOperateScope];
  }
  if (
    method === WS_METHODS.workflowBoardRunDecisionInvestigationProbe ||
    method === WS_METHODS.workflowBoardTilePropose ||
    method === WS_METHODS.workflowBoardTileValidate ||
    method === WS_METHODS.workflowBoardTileCancel
  ) {
    return [AuthOrchestrationOperateScope, AuthFilesystemReadScope];
  }
  if (method === WS_METHODS.serverUpdateSettings && input !== undefined) {
    const payload = decodeSettingsUpdate(input);
    const scopes = requiredScopesForServerSettingsPatch(payload.patch);
    if (payload.providerInstanceMutation === undefined) return scopes;
    return Object.values(payload.patch).every((value) => value === undefined)
      ? [AuthProvidersManageScope]
      : [...new Set([...scopes, AuthProvidersManageScope])];
  }
  if (method === WS_METHODS.gitPreparePullRequestThread && input !== undefined) {
    const payload = decodePrepareThread(input);
    if (payload.mode === "worktree" && payload.threadId !== undefined)
      return [AuthSourceControlWriteScope, AuthOrchestrationOperateScope];
  }
  if (method === WS_METHODS.gitRunStackedAction && input !== undefined) {
    const payload = decodeStackedAction(input);
    if (
      payload.threadId !== undefined &&
      (payload.action === "create_pr" || payload.action === "commit_push_pr")
    )
      return [AuthSourceControlWriteScope, AuthOrchestrationReadScope];
  }
  return Object.hasOwn(CLIENT_GUARDED_RPC_SCOPES, method)
    ? [CLIENT_GUARDED_RPC_SCOPES[method as ClientGuardedRpcTag]]
    : [];
}
