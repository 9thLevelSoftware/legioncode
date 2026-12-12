use legion_contracts::orchestration::{ProviderApprovalDecision, ProviderInteractionMode};
use legion_contracts::policy::RuntimeMode;

#[test]
fn approval_policy_preserves_human_decisions_and_plan_boundaries() {
    let cases = [
        (
            RuntimeMode::ApprovalRequired,
            ProviderInteractionMode::Default,
            false,
            true,
            None,
        ),
        (
            RuntimeMode::ApprovalRequired,
            ProviderInteractionMode::Default,
            true,
            true,
            None,
        ),
        (
            RuntimeMode::Auto,
            ProviderInteractionMode::Default,
            false,
            true,
            None,
        ),
        (
            RuntimeMode::AutoAcceptEdits,
            ProviderInteractionMode::Default,
            true,
            true,
            Some(ProviderApprovalDecision::Accept),
        ),
        (
            RuntimeMode::AutoAcceptEdits,
            ProviderInteractionMode::Default,
            false,
            true,
            None,
        ),
        (
            RuntimeMode::FullAccess,
            ProviderInteractionMode::Default,
            false,
            true,
            Some(ProviderApprovalDecision::Accept),
        ),
        (
            RuntimeMode::FullAccess,
            ProviderInteractionMode::Plan,
            false,
            true,
            Some(ProviderApprovalDecision::Decline),
        ),
        (
            RuntimeMode::FullAccess,
            ProviderInteractionMode::Plan,
            false,
            false,
            Some(ProviderApprovalDecision::Accept),
        ),
    ];
    for (mode, interaction, edit, mutating, expected) in cases {
        assert_eq!(
            super::automatic_decision(mode, interaction, edit, mutating),
            expected,
            "{mode:?} {interaction:?} edit={edit} mutating={mutating}"
        );
    }
}
