use crate::permissions::CLIENT_ONLY_REQUIRED_MESSAGE;
use crate::workflow_board::{
    WorkflowBoardChallengeConcern as Concern, WorkflowBoardChallengeDisposition as Disposition,
    WorkflowBoardChallengeStepAction as Action, WorkflowBoardChallengeStepInput as Input,
};

pub fn validate_native_draft_challenge(input: &Input, prior: Option<&str>) -> Result<(), String> {
    if matches!(
        input.action,
        Action::Resolve | Action::Complete | Action::ManualFallback
    ) || input.answers.is_some()
    {
        return Err(CLIENT_ONLY_REQUIRED_MESSAGE.into());
    }
    let concerns = input.concerns.as_deref().unwrap_or_default();
    let previous: Vec<Concern> = prior
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| "Current recorded challenge concerns cannot be read")?
        .unwrap_or_default();
    let closed = previous
        .iter()
        .filter(|item| item.disposition != Disposition::Unresolved);
    for item in concerns {
        if item.disposition == Disposition::Unresolved
            && item.answer.is_none()
            && item.reason.is_none()
        {
            continue;
        }
        if input.action == Action::Start
            || !closed.clone().any(|old| {
                old.id == item.id
                    && old.disposition == item.disposition
                    && old.summary == item.summary
                    && old.why_matters == item.why_matters
                    && old.evidence == item.evidence
                    && old.assumption == item.assumption
                    && old.answer == item.answer
                    && old.reason == item.reason
            })
        {
            return Err(CLIENT_ONLY_REQUIRED_MESSAGE.into());
        }
    }
    if (input.action == Action::Synthesize || !concerns.is_empty())
        && previous.iter().any(|old| {
            !concerns.iter().any(|item| {
                item.id == old.id
                    && item.disposition == old.disposition
                    && item.answer == old.answer
                    && item.reason == old.reason
            })
        })
    {
        return Err("Carry forward every recorded challenge disposition verbatim".into());
    }
    Ok(())
}
