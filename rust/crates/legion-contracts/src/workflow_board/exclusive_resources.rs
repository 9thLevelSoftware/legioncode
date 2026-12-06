use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardResourceKind {
    SharedSchema,
    Port,
    Database,
    GeneratedOutput,
    DeploymentTarget,
}

impl WorkflowBoardResourceKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SharedSchema => "sharedSchema",
            Self::Port => "port",
            Self::Database => "database",
            Self::GeneratedOutput => "generatedOutput",
            Self::DeploymentTarget => "deploymentTarget",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardExclusiveResource {
    pub task_id: String,
    pub kind: WorkflowBoardResourceKind,
    pub key: String,
}

pub fn validate_workflow_board_resources(
    resources: &[WorkflowBoardExclusiveResource],
    tasks: Option<&[super::WorkflowBoardTaskContract]>,
) -> Result<(), String> {
    if resources.len() > 64 {
        return Err("A Plan can declare up to 64 exclusive resource reservations".into());
    }
    let mut unique = BTreeSet::new();
    for resource in resources {
        let valid_key = !resource.key.is_empty()
            && resource.key.len() <= 96
            && resource.key.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'-' | b'_' | b':')
            })
            && resource.key.as_bytes()[0].is_ascii_alphanumeric()
            && resource.key.as_bytes()[resource.key.len() - 1].is_ascii_alphanumeric();
        let valid_port = resource.kind != WorkflowBoardResourceKind::Port
            || resource
                .key
                .split_once(':')
                .is_some_and(|(protocol, value)| {
                    matches!(protocol, "tcp" | "udp")
                        && value
                            .parse::<u16>()
                            .is_ok_and(|port| port != 0 && port.to_string() == value)
                });
        if !valid_key
            || !valid_port
            || resource.task_id.is_empty()
            || resource.task_id.len() > 256
            || tasks.is_some_and(|tasks| !tasks.iter().any(|task| task.task_id == resource.task_id))
            || !unique.insert((&resource.task_id, resource.kind, &resource.key))
        {
            return Err("Exclusive resource reservations require distinct canonical keys and existing task owners. Use tcp:<port> or udp:<port> for port reservations.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_keys_reject_aliases_and_duplicate_task_reservations() {
        let mut resource = WorkflowBoardExclusiveResource {
            task_id: "TSK-1".into(),
            kind: WorkflowBoardResourceKind::Port,
            key: "tcp:43127".into(),
        };
        assert!(validate_workflow_board_resources(std::slice::from_ref(&resource), None).is_ok());
        assert!(
            validate_workflow_board_resources(&[resource.clone(), resource.clone()], None).is_err()
        );
        for invalid in [
            "43127",
            "TCP:43127",
            "tcp:043127",
            "tcp:0",
            "udp:65536",
            "tcp:43127\n",
        ] {
            invalid.clone_into(&mut resource.key);
            assert!(
                validate_workflow_board_resources(std::slice::from_ref(&resource), None).is_err(),
                "{invalid:?}"
            );
        }
    }
}
