use crate::workflow_board_component_assurance::factory;
use legion_contracts::workflow_board::release::{
    ProductReleaseDeliveryOperation as Operation,
    WorkflowBoardLocalDeliveryObservation as Observation,
};
use legion_workflows::sha256_prefixed;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};
const PROCEDURE: &str = "Atomically install the exact candidate artifact in an immutable operation directory, then query the installed bytes and exact operation commitment.";
const CAP: u64 = 8 * 1024 * 1024;
#[derive(Clone)]
pub struct LocalDeliveryTarget {
    root: PathBuf,
    source: Option<(PathBuf, String)>,
    identity: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Commitment {
    schema_version: u32,
    project_id: String,
    target_digest: String,
    operation_id: String,
    operation_digest: String,
    candidate_id: String,
    candidate_digest: String,
    artifact_identity: String,
    source_identity: String,
}
impl LocalDeliveryTarget {
    /// Operator-only injection; roots and artifact paths never come from a client request.
    pub fn open(root: &Path, artifact: &Path) -> Result<Self, String> {
        let mut target = Self::query_only(root)?;
        let source_root =
            factory::physical_root(artifact.parent().ok_or("Artifact parent unavailable")?)?;
        let source_name = artifact
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("Artifact file name unavailable")?
            .to_owned();
        target.source = Some((source_root, source_name));
        Ok(target)
    }
    pub fn query_only(root: &Path) -> Result<Self, String> {
        let root = factory::physical_root(root)?;
        if !root.is_dir() {
            return Err("Configured target must be an existing directory".into());
        }
        let identity = sha256_prefixed(
            root.to_str()
                .ok_or("Configured target path encoding unsupported")?
                .as_bytes(),
        );
        Ok(Self {
            root,
            source: None,
            identity,
        })
    }
    fn artifact_bytes(&self) -> Result<Vec<u8>, String> {
        let (root, name) = self
            .source
            .as_ref()
            .ok_or("An operator artifact source is required before installation")?;
        Ok(factory::capture_regular_file(root, name, CAP)?.bytes)
    }
    pub fn procedure(&self) -> &'static str {
        PROCEDURE
    }
    pub fn operation(&self) -> String {
        format!("local-immutable-artifact/v1:{}", self.identity)
    }
    pub(super) fn outside_workspace(&self, workspace: &Path) -> Result<(), String> {
        let workspace = factory::physical_root(workspace)?;
        if self.root.starts_with(&workspace) || workspace.starts_with(&self.root) {
            return Err("Local delivery target must be separate from the source checkout".into());
        }
        Ok(())
    }
    pub(super) fn validate(&self, project: &str, op: &Operation) -> Result<(), String> {
        self.commitment(project, op)?;
        if sha256_prefixed(&self.artifact_bytes()?) != op.artifact_identity {
            return Err("Configured artifact differs from exact candidate".into());
        }
        Ok(())
    }
    fn commitment(&self, project: &str, op: &Operation) -> Result<Commitment, String> {
        if op.procedure != PROCEDURE {
            return Err(
                "The configured local target requires its exact native install-and-query procedure"
                    .into(),
            );
        }
        if op.operation != self.operation()
            || Path::new(&op.destination).canonicalize().ok().as_ref() != Some(&self.root)
        {
            return Err(
                "The delivery is not authorized for this exact configured local target".into(),
            );
        }
        Ok(Commitment {
            schema_version: 1,
            project_id: project.into(),
            target_digest: self.identity.clone(),
            operation_id: op.operation_id.clone(),
            operation_digest: op.digest.clone(),
            candidate_id: op.candidate_id.clone(),
            candidate_digest: op.candidate_digest.clone(),
            artifact_identity: op.artifact_identity.clone(),
            source_identity: op.source_identity.clone(),
        })
    }
    fn directory(&self, op: &Operation) -> PathBuf {
        self.root
            .join(sha256_prefixed(op.operation_id.as_bytes()).replace(':', "-"))
    }
    pub(super) fn query(&self, project: &str, op: &Operation) -> Observation {
        match self.query_exact(project,op) {
            Ok(value) => value,
            Err(_) => Observation::Unknown {note:"The configured local target cannot establish this exact operation and installed artifact; do not repeat the effect blindly".into()}
        }
    }
    fn query_exact(&self, project: &str, op: &Operation) -> Result<Observation, String> {
        if factory::physical_root(&self.root)? != self.root {
            return Err("Configured target changed".into());
        }
        let expected = self.commitment(project, op)?;
        let root = factory::physical_root(&self.directory(op))?;
        if fs::read_dir(&root)
            .map_err(|_| "Target inventory unavailable")?
            .take(3)
            .count()
            != 2
        {
            return Err("Target operation inventory differs".into());
        }
        let record = factory::capture_regular_file(&root, "receipt.json", 32768)?;
        let actual: Commitment =
            serde_json::from_slice(&record.bytes).map_err(|_| "Target commitment malformed")?;
        let artifact = factory::capture_regular_file(&root, "artifact.bin", CAP)?;
        if actual != expected || sha256_prefixed(&artifact.bytes) != op.artifact_identity {
            return Err("Target artifact or operation differs".into());
        }
        Ok(Observation::Delivered {
            target_receipt_digest: sha256_prefixed(&record.bytes),
            artifact_identity: op.artifact_identity.clone(),
        })
    }
    pub(super) fn install(&self, project: &str, op: &Operation) -> Result<Observation, String> {
        if factory::physical_root(&self.root)? != self.root {
            return Err("Configured target changed".into());
        }
        let commitment = self.commitment(project, op)?;
        if self.directory(op).exists() {
            return self.query_exact(project, op);
        }
        let bytes = self.artifact_bytes()?;
        if sha256_prefixed(&bytes) != op.artifact_identity {
            return Err("Configured artifact bytes differ from the authorized candidate".into());
        }
        let stage = tempfile::Builder::new()
            .prefix(".local-delivery-")
            .tempdir_in(&self.root)
            .map_err(|_| "Target staging unavailable")?;
        write(&stage.path().join("artifact.bin"), &bytes)?;
        write(
            &stage.path().join("receipt.json"),
            &serde_json::to_vec(&commitment).map_err(|_| "Target commitment encoding failed")?,
        )?;
        let _ = fs::rename(stage.path(), self.directory(op));
        self.query_exact(project, op)
    }
}
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Target staging write failed")?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Target staging sync failed".into())
}
