use crate::workflow_board_stage_prep::ResolvedLaunchConfig;
use legion_contracts::{
    orchestration::ProviderInteractionMode,
    policy::RuntimeMode,
    workflow_board::{
        WorkflowBoardAssuranceAssessment as Assessment, WorkflowBoardAssuranceControl as Control,
        WorkflowBoardAssuranceControlKind as Kind, WorkflowBoardAssuranceLevel as Level,
        WorkflowBoardAssuranceRoute as Route, WorkflowBoardAssuranceStage as Stage,
        WorkflowBoardCliImportUnsupportedPolicy, WorkflowBoardEffectiveAssurance as Profile,
        WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    },
};
use legion_persistence::workflow_board_repo::{types::StageRunRow, types_m3::CardExecutionDetail};

#[path = "workflow_board_preventive_controls.rs"]
mod preventive;
pub(crate) use preventive::{
    require_check_controls, require_check_plan_authority, require_mutable_check_controls,
    require_planned_check_controls, require_stage_controls,
};

pub(crate) fn successful_check_profile(immutable: bool) -> Profile {
    let mut value = check_profile(Assessment::ResolvedLaunch);
    if immutable && cfg!(target_os = "linux") {
        for control in &mut value.controls {
            if control.control == Kind::NetworkAccess {
                *control = self::control(
                    Kind::NetworkAccess,
                    Level::HostPreventive,
                    "Outbound IP network denial for this successfully completed copied-candidate Check",
                    "The root-owned Bubblewrap runner used an unshared network namespace with no host network bind and disabled nested user namespaces. This does not attest mutable host toolchain bytes or provider-stage network controls.",
                );
            }
        }
    }
    value
}

fn control(control: Kind, assurance: Level, scope: &str, limitations: &str) -> Control {
    Control {
        control,
        assurance,
        scope: scope.into(),
        limitations: vec![limitations.into()],
    }
}
fn profile(stage: Stage, route: Route, assessment: Assessment) -> Profile {
    let provider = route == Route::ProviderStage;
    let unverified = if provider {
        Level::Unknown
    } else {
        Level::Unsupported
    };
    let mut controls = vec![
        control(
            Kind::FilesystemConfinement,
            unverified,
            "Filesystem access outside the prepared workspace",
            "A workspace directory and runtime mode do not establish an enforced filesystem boundary.",
        ),
        control(
            Kind::HardenedSandbox,
            Level::Unsupported,
            "Host-verified hardened execution boundary",
            "This native route supplies no verified hardened sandbox attestation.",
        ),
        control(
            Kind::NetworkAccess,
            unverified,
            "Outbound network access",
            "No effective network policy was verified for this launch.",
        ),
        control(
            Kind::ToolMediation,
            unverified,
            "Provider tools or arbitrary subprocess behavior",
            "No complete tool or command allowlist is attested.",
        ),
        control(
            Kind::ApprovalInterception,
            unverified,
            "Effective approval interception",
            "Configured permission preferences are not evidence that every action is intercepted.",
        ),
        control(
            Kind::Cancellation,
            Level::Unknown,
            "Interruption of actual external work",
            "A cancellation request does not prove all child or remote effects have stopped.",
        ),
        control(
            Kind::Reconnect,
            unverified,
            "Reconnect to already accepted provider work",
            "Stable native launch keys do not prove provider-side reconnect support.",
        ),
        control(
            Kind::SourceStability,
            Level::PostRunDetection,
            if provider {
                "Captured mutable workspace source endpoints"
            } else {
                "Captured mutable workspace source, direct executable, and launch environment endpoints"
            },
            "Endpoint comparison does not isolate execution, capture the full toolchain, or detect transient edits that are reverted.",
        ),
        control(
            Kind::UsageAccounting,
            unverified,
            "Provider usage and cost accounting",
            "No hard cost cap or complete accounting is established by this report.",
        ),
    ];
    if provider {
        controls.extend([
            control(Kind::StructuredOutput,Level::PostRunDetection,"Native parsing of agent proposals and settlement output","Provider output itself is not forced to be structured; invalid claims cannot establish completion."),
            control(Kind::OutputLimits,Level::Unknown,"Provider turn output limits","No adapter/version-specific hard output bound was verified."),
            control(Kind::RuntimeLimit,Level::Unknown,"Provider turn runtime limits","Dispatch budgets and runtime permission modes are not wall-clock limits."),
        ]);
        if stage == Stage::Review {
            controls.push(control(Kind::ReadOnlyReview,Level::Advisory,"Review instructions request no source modifications","The prompt is advisory; source endpoint comparison detects drift but does not prevent writes."));
        }
        if stage == Stage::Execute {
            controls.push(control(Kind::WriteScope,Level::PostRunDetection,"Task contract inspection of captured workspace changes at settlement","This does not prevent writes or inspect arbitrary files outside the captured workspace."));
        }
    } else {
        let lifetime_scope = format!(
            "{}-second runtime deadline; {}-second output drain bound after direct-child exit",
            crate::workflow_board_checks::MAX_CHECK_DURATION.as_secs(),
            crate::workflow_board_check_process::MAX_CHECK_DRAIN_DURATION.as_secs(),
        );
        let lifetime_limits = if cfg!(windows) {
            "Windows terminates members of the check's owned kill-on-close Job Object on direct-child exit, failure, deadline or cancellation. Attachment is post-spawn: pre-attachment descendants, escaped processes and remote effects remain outside this guarantee; attachment failure or incomplete capture fails the check. This is lifecycle cleanup, not a sandbox."
        } else {
            "This platform kills the direct child on cancellation/deadline but supplies no verified descendant-tree containment. Pipe drain is bounded; incomplete capture fails the check. Escaped/background processes and remote effects may survive and are outside this guarantee."
        };
        controls.extend([
            control(Kind::CommandShape,Level::HostPreventive,"Validated argv-only check command without shell wrappers/operators","The selected executable can still perform arbitrary operations allowed by its environment."),
            control(Kind::OutputLimits,Level::HostPreventive,&format!("{}-byte capture limit for each stdout/stderr stream", crate::workflow_board_checks::MAX_CHECK_STREAM_BYTES),"This bounds captured output, not every external side effect or descendant process."),
            control(Kind::RuntimeLimit,Level::HostPreventive,&lifetime_scope,lifetime_limits),
            control(Kind::StructuredOutput,Level::HostPreventive,"Runner-owned typed receipt fields","An exit code is not proof of arbitrary narrative acceptance outcomes."),
        ]);
    }
    Profile{profile_version:1,route,assessment,stage,provider_instance_id:None,runtime_mode:None,interaction_mode:None,provider_version:None,controls,limitations:vec!["Diagnostic capability assessment, not an attestation that historical work used these controls.".into(),"Provider enforcement is unknown without a verified adapter/version/environment capability profile.".into()]}
}
pub(crate) fn provider_profile(
    stage: &str,
    instance: &str,
    runtime: RuntimeMode,
    interaction: ProviderInteractionMode,
    assessment: Assessment,
) -> Option<Profile> {
    let stage = match stage {
        "execute" => Stage::Execute,
        "review" => Stage::Review,
        _ => return None,
    };
    let mut value = profile(stage, Route::ProviderStage, assessment);
    value.provider_instance_id = Some(instance.into());
    value.runtime_mode = Some(runtime);
    value.interaction_mode = Some(interaction);
    if assessment == Assessment::CurrentRoute {
        value.limitations.push("Settings identify the latest recorded stage launch; this refreshed assessment does not attest its historical enforcement or select settings for the next launch.".into());
    }
    Some(value)
}
pub(crate) fn from_config(config: &ResolvedLaunchConfig, stage: &str) -> Option<Profile> {
    provider_profile(
        stage,
        config.model_selection.instance_id.as_str(),
        config.runtime_mode,
        config.interaction_mode,
        Assessment::ResolvedLaunch,
    )
}
pub(crate) fn from_row(row: &StageRunRow, assessment: Assessment) -> Option<Profile> {
    provider_profile(
        &row.stage,
        &row.provider_instance_id,
        serde_json::from_value(serde_json::json!(row.runtime_mode)).ok()?,
        serde_json::from_value(serde_json::json!(row.interaction_mode)).ok()?,
        assessment,
    )
}
pub(crate) fn check_profile(assessment: Assessment) -> Profile {
    profile(Stage::Check, Route::NativeCheck, assessment)
}
pub(crate) fn latest_profiles(exec: &CardExecutionDetail) -> Vec<Profile> {
    let mut values = Vec::new();
    for stage in ["execute", "review"] {
        if let Some(row) = exec
            .planning
            .card_detail
            .stage_runs
            .iter()
            .filter(|row| row.stage == stage)
            .max_by_key(|row| (row.attempt, &row.created_at))
            && let Some(value) = from_row(row, Assessment::CurrentRoute)
        {
            values.push(value);
        }
    }
    values.push(check_profile(Assessment::CurrentRoute));
    values
}
pub(crate) fn require_supported_policies(
    policies: &[WorkflowBoardCliImportUnsupportedPolicy],
) -> Result<(), WorkflowBoardRequestError> {
    if policies
        .iter()
        .any(|policy| policy.key == "sandbox.requireHardened" && policy.blocks_execution)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "sandbox.requireHardened requires a verified hardened execution boundary unavailable on this native route. Acknowledgement does not activate that control; revise the requirement through an authorized policy/import review or select a route with verified support.",
        ));
    }
    Ok(())
}
pub(crate) fn require_card_supported(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(cli) = legion_persistence::workflow_board_repo::get_cli_import_by_card(conn, card)
        .map_err(crate::workflow_board_types::map_repo_err)?
    else {
        return Ok(());
    };
    let policies: Vec<WorkflowBoardCliImportUnsupportedPolicy> =
        serde_json::from_str(&cli.unsupported_policies_json).map_err(|_| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                "Imported execution policy metadata is unreadable; review it before dispatch",
            )
        })?;
    require_supported_policies(&policies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_and_native_check_do_not_overstate_prevention() {
        let review = provider_profile(
            "review",
            "unverified-provider",
            RuntimeMode::FullAccess,
            ProviderInteractionMode::Default,
            Assessment::CurrentRoute,
        )
        .expect("review profile");
        assert!(
            review
                .controls
                .iter()
                .any(|control| control.control == Kind::ReadOnlyReview
                    && control.assurance == Level::Advisory)
        );
        assert!(
            review
                .controls
                .iter()
                .any(|control| control.control == Kind::SourceStability
                    && control.assurance == Level::PostRunDetection)
        );
        assert!(
            review
                .controls
                .iter()
                .all(|control| control.assurance != Level::ProviderPreventive)
        );
        let check = check_profile(Assessment::ResolvedLaunch);
        assert!(
            check
                .controls
                .iter()
                .any(|control| control.control == Kind::NetworkAccess
                    && control.assurance == Level::Unsupported)
        );
        assert!(check.controls.iter().any(|control| {
            control.control == Kind::RuntimeLimit
                && control.scope.contains(
                    &crate::workflow_board_checks::MAX_CHECK_DURATION
                        .as_secs()
                        .to_string(),
                )
        }));
        let runtime = check
            .controls
            .iter()
            .find(|control| control.control == Kind::RuntimeLimit)
            .expect("runtime report");
        assert!(runtime.scope.contains("output drain"));
        assert!(
            runtime
                .limitations
                .iter()
                .any(|text| text.contains(if cfg!(windows) {
                    "pre-attachment descendants"
                } else {
                    "no verified descendant-tree containment"
                }))
        );
    }
}
