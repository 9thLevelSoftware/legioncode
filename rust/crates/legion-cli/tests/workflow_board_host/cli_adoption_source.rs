use serde_json::json;
use std::{fs, path::Path};

fn hash(bytes: &[u8]) -> String {
    legion_workflows::sha256_prefixed(bytes)
        .trim_start_matches("sha256:")
        .into()
}

pub(super) fn write(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let context = ".legion-cli/specs/spec-supported/context.md";
    let requirements = ".legion-cli/specs/spec-supported/requirements.md";
    let architecture = ".legion-cli/plans/spec-supported/architecture.md";
    for (path, body) in [
        (context, "context"),
        (requirements, "requirements"),
        (architecture, "architecture"),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().ok_or("parent")?)?;
        fs::write(path, body)?;
    }
    let spec = json!({"schemaVersion":"legion-cli-spec/v1","workflowPolicyVersion":2,"id":"spec-supported","title":"Scoped native draft","problem":"Preserve local behavior","decisions":[],"acceptance":[{"id":"AC-01","statement":"Preserve local output"}]});
    fs::write(
        root.join(".legion-cli/specs/spec-supported/SPEC.md"),
        format!("---\n{spec}\n---\nContext.\n"),
    )?;
    fs::create_dir_all(root.join(".legion-cli/discuss"))?;
    fs::write(
        root.join(".legion-cli/discuss/DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: []\n---\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    fs::write(
        root.join(".legion-cli/tasks/task.md"),
        "---\nid: task\ntitle: Local task\nspecId: spec-supported\nblockedBy: []\nblocks: []\ncontract:\n  filesAllowed: [src/input.rs]\n  filesForbidden: []\n  expectedArtifacts: []\n  verificationCommands: [\"git diff --exit-code\"]\n---\n",
    )?;
    let stages = [
        "context",
        "requirements",
        "user-experience",
        "functional-design",
        "architecture",
        "nfr-design",
        "infrastructure-design",
        "delivery-handoff",
    ];
    let context_digest = hash(b"context");
    let input_fingerprint = legion_contracts::workflow_board::preparation_input_fingerprint([(
        context,
        context_digest.as_str(),
    )])?;
    let preparation = json!({"schemaVersion":"legion-cli-workflow-preparation/v1","assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec-supported","inputFingerprint":input_fingerprint,"stageDecisions":stages.map(|stage|json!({"stage":stage,"decision":if ["context","requirements","architecture"].contains(&stage){"required"}else{"not_applicable"},"rationale":"Exact local source scope","evidenceRefs":["assumption:local scope"]})),"unresolvedDecisions":[]},"specArtifacts":[{"stage":"context","path":context,"digest":hash(b"context"),"inputs":[],"fields":{"goal":"Retain output","affectedPaths":"src","constraints":"Local only","assumptions":"Single host"}},{"stage":"requirements","path":requirements,"digest":hash(b"requirements"),"inputs":[{"path":context,"digest":hash(b"context")}],"fields":{"outcomes":"Retain output","invariants":"Output unchanged","acceptanceIds":"AC-01","qualityAttributes":"Bounded work"}}],"planArtifacts":[{"stage":"architecture","path":architecture,"digest":hash(b"architecture"),"inputs":[{"path":context,"digest":hash(b"context")},{"path":requirements,"digest":hash(b"requirements")}],"fields":{"decision":"Keep local","interfaces":"Local call","failureCompatibility":"Same behavior","verification":"Exact Check"}}],"strategy":{"kind":"outcomes","rationale":"Preserve local behavior","granularity":"balanced","outcomes":[{"id":"outcome","statement":"Preserve local output","acceptanceIds":["AC-01"],"taskIds":["task"]}]},"testingMethods":[{"taskId":"task","method":"existing-checks","behavior":"Preserve local output","testInterface":"git diff --exit-code","limitations":[]}],"acceptanceMappings":[{"criterionId":"AC-01","taskIds":["task"],"methods":[{"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"exit code 0"}],"methodSelection":"sole_method"}]});
    fs::create_dir_all(root.join(".legion-cli/workflow/spec-supported"))?;
    fs::write(
        root.join(".legion-cli/workflow/spec-supported/preparation.yaml"),
        serde_json::to_string(&preparation)?,
    )?;
    Ok(())
}
