//! Tagged RPC error contract for `workbench.*` (`_tag: "WorkbenchRequestError"`).

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

/// Machine-readable error codes emitted in [`WorkbenchRequestError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchRequestErrorCode {
    /// Target project does not exist.
    ProjectNotFound,
    /// Target workflow card does not exist.
    CardNotFound,
    /// Target workflow run does not exist.
    RunNotFound,
    /// Target Codify lesson proposal does not exist.
    LessonNotFound,
    /// Target archive bundle does not exist.
    ArchiveNotFound,
    /// Requested lesson or archive lifecycle transition is invalid.
    InvalidStateTransition,
    /// Action requires human approval or an interactive human client session.
    HumanGateRequired,
    /// Provider runtime or sandbox failed qualification.
    QualificationFailed,
    /// Harness policy blocked the requested operation.
    PolicyDenied,
    /// `hermes-workflows` YAML failed syntax or schema validation.
    YamlParseError,
    /// Caller supplied invalid input.
    InvalidInput,
    /// Unexpected internal persistence or runtime error.
    InternalError,
}

/// Tagged error payload returned by `workbench.*` RPC handlers (`_tag: "WorkbenchRequestError"`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct WorkbenchRequestError {
    /// Machine-readable error code.
    pub code: WorkbenchRequestErrorCode,
    /// Human-readable error message.
    pub message: String,
}

impl WorkbenchRequestError {
    /// Constructs a new [`WorkbenchRequestError`].
    #[must_use]
    pub fn new(code: WorkbenchRequestErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireWorkbenchRequestError<'a> {
    #[serde(rename = "_tag")]
    tag: &'static str,
    code: WorkbenchRequestErrorCode,
    message: &'a str,
}

impl Serialize for WorkbenchRequestError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WireWorkbenchRequestError {
            tag: "WorkbenchRequestError",
            code: self.code,
            message: &self.message,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for WorkbenchRequestError {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OwnedWire {
            #[serde(rename = "_tag")]
            tag: String,
            code: WorkbenchRequestErrorCode,
            message: String,
        }
        let wire = OwnedWire::deserialize(deserializer)?;
        if wire.tag != "WorkbenchRequestError" {
            return Err(de::Error::custom(format!(
                "expected _tag \"WorkbenchRequestError\", got \"{}\"",
                wire.tag
            )));
        }
        Ok(Self {
            code: wire.code,
            message: wire.message,
        })
    }
}
