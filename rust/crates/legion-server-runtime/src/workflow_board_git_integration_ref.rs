use super::{Result, environment, invalid, run_git, run_git_exit, verify_accepted_commit_source};
use crate::workflow_board_check_identity::CheckLaunchIdentity;
use legion_contracts::workflow_board::{
    ProductIntegrationRefSubject, ProductIntegrationRefTargetState as TargetState,
};
use legion_process_ffi::env::SanitizedChildEnv;
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Subject {
    pub(crate) common_dir_digest: String,
    pub(crate) checkout_digest: String,
    pub(crate) source_digest: String,
    pub(crate) git_runner_digest: String,
    pub(crate) target_ref: String,
    pub(crate) expected_old_oid: Option<String>,
    pub(crate) desired_oid: String,
    pub(crate) target_state: TargetState,
}
pub(crate) struct Capture {
    root: PathBuf,
    project: String,
    subject: Subject,
    git: PathBuf,
    env: SanitizedChildEnv,
    hooks: tempfile::TempDir,
    _config: tempfile::NamedTempFile,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Advance {
    RefChanged(Option<String>),
    Advanced,
    Unavailable,
    InDoubt(Option<String>),
}

impl Capture {
    pub(crate) fn new(root: &Path, project: &str, desired: &str) -> Result<Self> {
        let root = root.canonicalize().map_err(|_| invalid())?;
        let identity = CheckLaunchIdentity::capture(&root, "git").map_err(|_| invalid())?;
        let config = tempfile::NamedTempFile::new().map_err(|_| invalid())?;
        let env = environment(config.path());
        let hooks = tempfile::tempdir().map_err(|_| invalid())?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let size = oid_size(&identity.program, &root, &env, deadline)?;
        if !valid_oid(desired, size) {
            return Err(invalid());
        }
        let source_digest = verify_accepted_commit_source(&root, desired)?;
        let common_dir_digest = common_dir_digest(&identity.program, &root, &env, deadline)?;
        let target_ref = target_ref(project);
        let old = read_ref(&identity.program, &root, &env, &target_ref, size)?;
        let old = (old.bytes().any(|b| b != b'0')).then_some(old);
        let target_state = target_state(
            &identity.program,
            &root,
            &env,
            deadline,
            old.as_deref(),
            desired,
        );
        let subject = Subject {
            common_dir_digest,
            checkout_digest: path_digest(&root),
            source_digest,
            git_runner_digest: identity.digest,
            target_ref,
            expected_old_oid: old,
            desired_oid: desired.to_owned(),
            target_state,
        };
        Ok(Self {
            root,
            project: project.to_owned(),
            subject,
            git: identity.program,
            env,
            hooks,
            _config: config,
        })
    }
    pub(crate) fn subject(&self) -> &Subject {
        &self.subject
    }
    #[cfg(test)]
    pub(crate) fn advance(self) -> Advance {
        self.advance_guarded(|| true)
    }
    pub(crate) fn advance_guarded(self, authorized: impl FnOnce() -> bool) -> Advance {
        let Ok(current) = Self::new(&self.root, &self.project, &self.subject.desired_oid) else {
            return Advance::RefChanged(None);
        };
        if current.subject != self.subject || self.subject.target_state != TargetState::CanAdvance {
            return Advance::RefChanged(current.subject.expected_old_oid);
        }
        let hooks = format!("core.hooksPath={}", self.hooks.path().to_string_lossy());
        let expected = self
            .subject
            .expected_old_oid
            .clone()
            .unwrap_or_else(|| "0".repeat(self.subject.desired_oid.len()));
        if !authorized() {
            return Advance::Unavailable;
        }
        let result = run_git(
            &self.git,
            &self.root,
            &[
                "--no-replace-objects",
                "-c",
                &hooks,
                "update-ref",
                "--no-deref",
                &self.subject.target_ref,
                &self.subject.desired_oid,
                &expected,
            ],
            &self.env,
            Instant::now() + Duration::from_secs(10),
        );
        let observed = read_ref(
            &self.git,
            &self.root,
            &self.env,
            &self.subject.target_ref,
            self.subject.desired_oid.len(),
        );
        if result.is_ok()
            && matches!(observed.as_ref(), Ok(oid) if oid == &self.subject.desired_oid)
        {
            Advance::Advanced
        } else {
            Advance::InDoubt(observed.ok().filter(|oid| oid.bytes().any(|b| b != b'0')))
        }
    }
}

pub(crate) fn observe_claim_target(
    root: &Path,
    project: &str,
    subject: &ProductIntegrationRefSubject,
) -> Result<Option<String>> {
    let root = root.canonicalize().map_err(|_| invalid())?;
    let identity = CheckLaunchIdentity::capture(&root, "git").map_err(|_| invalid())?;
    let config = tempfile::NamedTempFile::new().map_err(|_| invalid())?;
    let env = environment(config.path());
    let deadline = Instant::now() + Duration::from_secs(10);
    let size = oid_size(&identity.program, &root, &env, deadline)?;
    if subject.target_ref != target_ref(project)
        || subject.checkout_digest != path_digest(&root)
        || subject.repository_digest != common_dir_digest(&identity.program, &root, &env, deadline)?
        || subject.git_runner_digest != identity.digest
        || !valid_oid(&subject.desired_commit, size)
    {
        return Err(invalid());
    }
    let oid = read_ref(&identity.program, &root, &env, &subject.target_ref, size)?;
    if oid.bytes().all(|b| b == b'0') {
        return Ok(None);
    }
    let commit = format!("{oid}^{{commit}}");
    let resolved = run_git(
        &identity.program,
        &root,
        &["rev-parse", "--verify", &commit],
        &env,
        deadline,
    )?;
    if resolved.trim() != oid {
        return Err(invalid());
    }
    Ok(Some(oid))
}

fn oid_size(git: &Path, root: &Path, env: &SanitizedChildEnv, deadline: Instant) -> Result<usize> {
    let format = run_git(
        git,
        root,
        &["rev-parse", "--show-object-format"],
        env,
        deadline,
    )?;
    match format.trim() {
        "sha1" => Ok(40),
        "sha256" => Ok(64),
        _ => Err(invalid()),
    }
}

fn valid_oid(oid: &str, size: usize) -> bool {
    oid.len() == size
        && oid
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn target_ref(project: &str) -> String {
    format!(
        "refs/legioncode/integration/{:x}",
        Sha256::digest(project.as_bytes())
    )
}

fn common_dir_digest(
    git: &Path,
    root: &Path,
    env: &SanitizedChildEnv,
    deadline: Instant,
) -> Result<String> {
    let common = run_git(git, root, &["rev-parse", "--git-common-dir"], env, deadline)?;
    let common = root
        .join(common.trim())
        .canonicalize()
        .map_err(|_| invalid())?;
    Ok(path_digest(&common))
}

fn target_state(
    git: &Path,
    root: &Path,
    env: &SanitizedChildEnv,
    deadline: Instant,
    old: Option<&str>,
    desired: &str,
) -> TargetState {
    let Some(old) = old else {
        return TargetState::CanAdvance;
    };
    if old == desired {
        return TargetState::Current;
    }
    match run_git_exit(
        git,
        root,
        &[
            "--no-replace-objects",
            "-c",
            "core.commitGraph=false",
            "merge-base",
            "--is-ancestor",
            old,
            desired,
        ],
        env,
        deadline,
    ) {
        Ok((0, _)) => TargetState::CanAdvance,
        Ok((1, _)) => TargetState::Diverged,
        _ => TargetState::Unknown,
    }
}

fn path_digest(path: &Path) -> String {
    format!(
        "sha256:{:x}",
        Sha256::digest(path.as_os_str().as_encoded_bytes())
    )
}
fn read_ref(
    git: &Path,
    root: &Path,
    env: &SanitizedChildEnv,
    target: &str,
    size: usize,
) -> Result<String> {
    match run_git_exit(
        git,
        root,
        &["symbolic-ref", "--quiet", target],
        env,
        Instant::now() + Duration::from_secs(10),
    )? {
        (1, _) => {}
        _ => return Err(invalid()),
    }
    let text = run_git(
        git,
        root,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname) %(symref)",
            target,
        ],
        env,
        Instant::now() + Duration::from_secs(10),
    )?;
    let mut matched = None;
    for line in text.lines() {
        let mut fields = line.split(' ');
        if fields.next() != Some(target) {
            continue;
        }
        let oid = fields.next().ok_or_else(invalid)?;
        if fields.next() != Some("") || fields.next().is_some() || !valid_oid(oid, size) {
            return Err(invalid());
        }
        if matched.replace(oid.to_owned()).is_some() {
            return Err(invalid());
        }
    }
    Ok(matched.unwrap_or_else(|| "0".repeat(size)))
}

#[cfg(test)]
#[path = "workflow_board_git_integration_ref_tests.rs"]
mod tests;
