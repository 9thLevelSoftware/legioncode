use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        WorkflowBoardAcceptanceBoundary as Boundary, WorkflowBoardAcceptancePhase as Phase,
        WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliPlanObligations as Manifest,
        WorkflowBoardPlanDocument as Plan,
    },
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[path = "cli_adoption_method_completion_catalog.rs"]
pub(super) mod catalog;

pub(super) fn source_selection(raw: &Value, count: usize) -> Result<&'static str> {
    if count == 0 || count > 8 {
        return Err(blocked("Complete bounded source alternatives required"));
    }
    match raw.get("methodSelection") {
        None => Ok(if count == 1 {
            "sole_method"
        } else {
            "explicit_method"
        }),
        Some(Value::String(value)) if value == "sole_method" && count == 1 => Ok("sole_method"),
        Some(Value::String(value)) if value == "explicit_method" => Ok("explicit_method"),
        _ => Err(blocked(
            "Source selection policy is malformed or contradictory",
        )),
    }
}
#[path = "cli_adoption_integration_completion.rs"]
mod integration;
#[path = "cli_adoption_mixed_completion.rs"]
mod mixed;
#[path = "cli_adoption_mixed_source.rs"]
mod mixed_source;
#[path = "cli_adoption_method_completion_projection.rs"]
mod projection;
type Result<T> = std::result::Result<T, Error>;
pub use legion_contracts::workflow_board::{
    WorkflowBoardCliLocalMethodFacts as LocalMethodFacts,
    WorkflowBoardCliNativeMethodRoute as NativeMethodRoute,
};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompleteMethodsInput {
    pub receipt_id: String,
    pub card_id: String,
    pub expected_revision: i64,
    pub expected_plan_digest: String,
    pub expected_manifest_digest: String,
    pub expected_catalog_digest: String,
    pub expected_historical_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub local_methods: Vec<LocalMethodFacts>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompletionSubject {
    pub receipt_id: String,
    pub digest: String,
    pub catalog_digest: String,
    pub historical_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompletionReceipt {
    pub schema_version: String,
    pub input: CompleteMethodsInput,
    pub source_digest: String,
    pub proposal_digest: String,
    pub plan_json_digest: String,
    pub spec_receipt_id: String,
    pub spec_receipt_digest: String,
    pub source_bindings: Vec<Value>,
    pub recorded_by: String,
    pub recorded_session: String,
    pub recorded_at: String,
    pub digest: String,
}
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_method_native_completion",
        source,
    }
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        &serde_json::to_vec(value).map_err(|_| blocked("Method completion cannot be encoded"))?,
    ))
}
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| blocked("Method completion cannot be encoded"))
}
fn receipt_digest(receipt: &CompletionReceipt) -> Result<String> {
    let mut unsigned = receipt.clone();
    unsigned.digest.clear();
    hash(&unsigned)
}
fn draft(conn: &Connection, card: &str) -> Result<Draft> {
    super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Native method completion requires an adopted source"))
}
fn manifest(draft: &Draft) -> Result<&Manifest> {
    let m = draft
        .plan_obligations
        .as_ref()
        .ok_or_else(|| blocked("Exact Plan source manifest is unavailable"))?;
    let mut unsigned = m.clone();
    unsigned.digest.clear();
    if m.digest != hash(&unsigned)?
        || m.source_digest != draft.source_digest
        || m.proposal_digest != draft.preparation_proposal_digest
        || m.spec_id != draft.preparation_source.spec_id
        || m.obligations.len() > 256
        || encode(m)?.len() > 256 * 1024
    {
        return Err(blocked("Plan source manifest is malformed or stale"));
    }
    let mut keys = std::collections::BTreeSet::new();
    for row in &m.obligations {
        let payload = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Plan source obligation is unavailable"))?;
        if row.key == "manifest/unavailable"
            || !keys.insert(&row.key)
            || row.digest != hash(payload)?
            || encode(payload)?.len() > 16 * 1024
        {
            return Err(blocked(
                "Plan source obligations are incomplete or malformed",
            ));
        }
    }
    Ok(m)
}
pub fn head(conn: &Connection, card: &str) -> Result<Option<CompletionReceipt>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT receipt_id FROM workflow_board_cli_method_completion_heads WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    let Some(id) = id else { return Ok(None) };
    let receipt = get(conn, &id)?.ok_or_else(|| blocked("Method completion head is missing"))?;
    if receipt.input.card_id != card {
        return Err(blocked("Method completion head belongs to another card"));
    }
    Ok(Some(receipt))
}
pub fn get(conn: &Connection, id: &str) -> Result<Option<CompletionReceipt>> {
    let raw:Option<(String,String)>=conn.query_row("SELECT card_id,record_json FROM workflow_board_cli_method_completions WHERE receipt_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let Some((card, raw)) = raw else {
        return Ok(None);
    };
    if raw.len() > 256 * 1024 {
        return Err(blocked("Persisted method completion is oversized"));
    }
    let receipt: CompletionReceipt = serde_json::from_str(&raw)
        .map_err(|_| blocked("Persisted method completion is malformed"))?;
    if receipt.schema_version != "legioncode-cli-method-completion/v1"
        || receipt.input.receipt_id != id
        || receipt.input.card_id != card
        || receipt.digest != receipt_digest(&receipt)?
        || receipt.recorded_by.trim().is_empty()
        || receipt.recorded_session.trim().is_empty()
        || crate::ownership::parse_iso8601_utc_millis(&receipt.recorded_at).is_none()
    {
        return Err(blocked("Persisted method completion identity is malformed"));
    }
    Ok(Some(receipt))
}
pub fn validate_source_catalog(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<()> {
    source_bindings(draft, manifest, plan).map(|_| ())
}
pub fn complete(
    conn: &Connection,
    input: &CompleteMethodsInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<CompletionReceipt> {
    let tx = WriteTx::begin(conn)?;
    require_authority(conn, actor, now)?;
    let current = super::cards::load_card_row(conn, &input.card_id)?;
    if current.revision != input.expected_revision
        || current.plan_digest.as_deref() != Some(input.expected_plan_digest.as_str())
        || current.stage != "plan"
        || !matches!(current.status.as_str(), "active" | "blocked")
        || current.archived_at.is_some()
    {
        return Err(blocked(
            "Method completion candidate revision, digest or stage changed",
        ));
    }
    let project:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL)",[&current.project_id],|r|r.get(0)).map_err(sql)?;
    if !project
        || input.receipt_id.trim() != input.receipt_id
        || input.receipt_id.is_empty()
        || input.receipt_id.len() > 256
    {
        return Err(blocked(
            "Method completion identity or project is unavailable",
        ));
    }
    let draft = draft(conn, &input.card_id)?;
    let manifest = manifest(&draft)?;
    let plan: Plan = serde_json::from_str(
        current
            .plan_json
            .as_deref()
            .ok_or_else(|| blocked("Authored Plan is unavailable"))?,
    )
    .map_err(|_| blocked("Authored Plan is malformed"))?;
    let spec = super::cli_adoption_spec_mapping::require_approved(conn, &input.card_id)?
        .ok_or_else(|| blocked("Approved native Spec ancestry is unavailable"))?;
    let bindings = candidate_bindings(conn, &input.card_id, &draft, manifest, &plan)?;
    validate_facts(input, &draft, manifest, &plan)?;
    validate_history_origin(conn, &input.card_id, &draft, manifest)?;
    if integration::contains_integration(&plan) {
        integration::require_origin(conn, &input.card_id, manifest)?;
    }
    if let Some(prior) = get(conn, &input.receipt_id)? {
        if prior.input != *input
            || prior.recorded_by != actor.subject
            || prior.recorded_session != actor.session
            || prior.source_digest != draft.source_digest
            || prior.proposal_digest != draft.preparation_proposal_digest
            || prior.plan_json_digest != hash(&current.plan_json)?
            || prior.spec_receipt_id != spec.input.receipt_id
            || prior.spec_receipt_digest != spec.digest
            || prior.source_bindings != bindings
            || head(conn, &input.card_id)?
                .as_ref()
                .map(|r| r.input.receipt_id.as_str())
                != Some(input.receipt_id.as_str())
        {
            return Err(blocked(
                "Method completion replay is changed, stale or superseded",
            ));
        }
        tx.commit()?;
        return Ok(prior);
    }
    if head(conn, &input.card_id)?
        .as_ref()
        .map(|r| r.input.receipt_id.as_str())
        != input.predecessor_receipt_id.as_deref()
    {
        return Err(blocked("Method completion predecessor changed"));
    }
    let mut receipt = CompletionReceipt {
        schema_version: "legioncode-cli-method-completion/v1".into(),
        input: input.clone(),
        source_digest: draft.source_digest,
        proposal_digest: draft.preparation_proposal_digest,
        plan_json_digest: hash(&current.plan_json)?,
        spec_receipt_id: spec.input.receipt_id,
        spec_receipt_digest: spec.digest,
        source_bindings: bindings,
        recorded_by: actor.subject.into(),
        recorded_session: actor.session.into(),
        recorded_at: now.into(),
        digest: String::new(),
    };
    receipt.digest = receipt_digest(&receipt)?;
    persist_completion(conn, input, &receipt, now)?;
    tx.commit()?;
    Ok(receipt)
}
fn validate_facts(
    input: &CompleteMethodsInput,
    draft: &Draft,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<()> {
    let catalog = plan
        .acceptance_method_catalog
        .as_ref()
        .ok_or_else(|| blocked("Native method catalog unavailable"))?;
    let history = catalog::history(draft, manifest)?;
    if input.expected_manifest_digest != manifest.digest
        || input.expected_catalog_digest != hash(catalog)?
        || input.expected_historical_digest != history.digest
    {
        return Err(blocked(
            "Native completion source, catalog or history subject changed",
        ));
    }
    let methods: Vec<_> = catalog
        .iter()
        .flat_map(|e| e.methods.iter().map(move |m| (&e.criterion_id, m)))
        .filter(|(_, method)| {
            method.kind != legion_contracts::workflow_board::AcceptanceMethodKind::Assurance
        })
        .collect();
    if input.local_methods.len() != methods.len() || methods.len() > 128 {
        return Err(blocked(
            "Every ordered source method requires explicit local completion",
        ));
    }
    for (facts, (criterion, method)) in input.local_methods.iter().zip(methods) {
        let operational = method.operational_mapping().map_err(blocked)?;
        let procedure = operational
            .acceptance_procedure
            .as_ref()
            .ok_or_else(|| blocked("Explicit native procedure unavailable"))?;
        let route = match method.kind {
            legion_contracts::workflow_board::AcceptanceMethodKind::Manual => {
                NativeMethodRoute::ManualHumanObservation
            }
            legion_contracts::workflow_board::AcceptanceMethodKind::External => {
                NativeMethodRoute::ExternalHumanObservation
            }
            legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck => {
                NativeMethodRoute::IntegrationCommand
            }
            legion_contracts::workflow_board::AcceptanceMethodKind::TaskCheck => {
                NativeMethodRoute::TaskCommand
            }
            legion_contracts::workflow_board::AcceptanceMethodKind::Assurance => {
                return Err(blocked(
                    "Assurance requires its typed149 binding and native collector route",
                ));
            }
        };
        if facts.criterion_id != *criterion
            || facts.method_id != method.id
            || facts.route != route
            || facts.phase != Phase::PreDelivery
            || facts.boundary != Boundary::Real
            || facts.phase != procedure.phase
            || facts.boundary != procedure.boundary
            || facts.fixtures != procedure.fixtures
            || facts.external_source != operational.external_source
        {
            return Err(blocked(
                "Explicit local phase, boundary, fixtures or route differs from authored method",
            ));
        }
    }
    Ok(())
}
pub fn require_current(
    conn: &Connection,
    card: &str,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<CompletionSubject> {
    let receipt = head(conn, card)?
        .ok_or_else(|| blocked("An authenticated native method completion is required"))?;
    let draft = draft(conn, card)?;
    let current_manifest = self::manifest(&draft)?;
    let current = super::cards::load_card_row(conn, card)?;
    let spec = super::cli_adoption_spec_mapping::require_approved(conn, card)?
        .ok_or_else(|| blocked("Approved native Spec ancestry unavailable"))?;
    validate_facts(&receipt.input, &draft, manifest, plan)?;
    let planning = super::get_card_planning_detail(conn, card)?;
    projection::validate(
        conn,
        &planning,
        plan,
        &receipt.input.expected_catalog_digest,
    )?;
    validate_history_origin(conn, card, &draft, manifest)?;
    if integration::contains_integration(plan) {
        integration::require_origin(conn, card, manifest)?;
    }
    if current_manifest != manifest
        || receipt.source_digest != draft.source_digest
        || receipt.proposal_digest != draft.preparation_proposal_digest
        || receipt.plan_json_digest != hash(&current.plan_json)?
        || receipt.input.expected_plan_digest.as_str()
            != current.plan_digest.as_deref().unwrap_or("")
        || receipt.spec_receipt_id != spec.input.receipt_id
        || receipt.spec_receipt_digest != spec.digest
        || receipt.source_bindings != source_bindings(&draft, manifest, plan)?
    {
        return Err(blocked("Native method completion is stale or foreign"));
    }
    if current.stage == "plan" {
        if current.revision != receipt.input.expected_revision {
            return Err(blocked("Native method completion revision changed"));
        }
    } else if matches!(current.stage.as_str(), "execute" | "ship") {
        let valid:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan' AND status='valid' AND revision=?2 AND artifact_digest=?3)",params![card,receipt.input.expected_revision.checked_add(1),current.plan_digest],|r|r.get(0)).map_err(sql)?;
        if !valid {
            return Err(blocked(
                "Native method completion has no current descendant Plan approval",
            ));
        }
    } else {
        return Err(blocked("Native method completion phase is unavailable"));
    }
    Ok(CompletionSubject {
        receipt_id: receipt.input.receipt_id,
        digest: receipt.digest,
        catalog_digest: receipt.input.expected_catalog_digest,
        historical_digest: receipt.input.expected_historical_digest,
    })
}

fn validate_history_origin(
    conn: &Connection,
    card: &str,
    draft: &Draft,
    manifest: &Manifest,
) -> Result<()> {
    use legion_contracts::workflow_board::WorkflowBoardCliMethodHistoryState as State;
    let history = catalog::history(draft, manifest)?;
    let import = super::get_cli_import_by_card(conn, card)?
        .ok_or_else(|| blocked("CLI source inventory is unavailable"))?;
    if history.source_path
        != format!(
            "{}/workflow/acceptance.yaml",
            import.source_cli_dir.trim_end_matches('/')
        )
    {
        return Err(blocked("Historical capture belongs to another source path"));
    }
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI source inventory is malformed"))?;
    let files = provenance
        .pointer("/sourceInputManifest/files")
        .and_then(Value::as_array)
        .ok_or_else(|| blocked("Original CLI input inventory is unavailable"))?;
    let matches: Vec<_> = files
        .iter()
        .filter(|f| f["path"] == history.source_path)
        .collect();
    match history.state {
        State::Captured => {
            if matches.len() != 1
                || matches[0]["digest"]
                    != serde_json::to_value(&history.source_file_digest)
                        .map_err(|_| blocked("Historical source identity is unavailable"))?
            {
                return Err(blocked(
                    "Historical capture does not match the exact original input file",
                ));
            }
        }
        State::Absent => {
            if !matches.is_empty() {
                return Err(blocked(
                    "Historical absence contradicts the original source capture",
                ));
            }
        }
        State::Unavailable => return Err(blocked("Original historical methods are unavailable")),
    }
    Ok(())
}

pub fn source_catalog_draft(
    draft: &Draft,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliMethodCatalogDraft> {
    catalog::source_draft(draft, manifest, plan)
}

fn require_authority(conn: &Connection, actor: DecisionPrincipal<'_>, now: &str) -> Result<()> {
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("Method completion timestamp is invalid"))?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        millis,
    )
    .map_err(|_| blocked("Method completion authority cannot be checked"))?
    {
        return Err(blocked(
            "Method completion requires a current human operate grant",
        ));
    }
    Ok(())
}

fn source_bindings(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<Vec<Value>> {
    if integration::is_integration(plan) {
        integration::bindings(draft, manifest, plan)
    } else if mixed::is_automated_catalog(plan) {
        mixed::bindings(draft, manifest, plan)
    } else {
        catalog::bindings(draft, manifest, plan)
    }
}
pub fn candidate_bindings(
    conn: &Connection,
    card: &str,
    draft: &Draft,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<Vec<Value>> {
    let bindings = source_bindings(draft, manifest, plan)?;
    if super::cli_adoption_assurance_method::has_source_assurance(manifest) {
        super::cli_adoption_assurance_method::require_catalog(conn, card, draft, plan)?;
    }
    Ok(bindings)
}

fn persist_completion(
    conn: &Connection,
    input: &CompleteMethodsInput,
    receipt: &CompletionReceipt,
    now: &str,
) -> Result<()> {
    let json = encode(&receipt)?;
    if json.len() > 256 * 1024 {
        return Err(blocked("Method completion exceeds 256 KiB"));
    }
    conn.execute(
        "INSERT INTO workflow_board_cli_method_completions VALUES(?1,?2,?3)",
        params![input.receipt_id, input.card_id, json],
    )
    .map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_cli_method_completion_heads VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET receipt_id=excluded.receipt_id",params![input.card_id,input.receipt_id]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![input.card_id, now],
    )
    .map_err(sql)?;
    Ok(())
}

pub fn integration_source_draft(
    draft: &Draft,
    manifest: &Manifest,
    expected_path: &str,
    captured: &[legion_contracts::workflow_board::WorkflowBoardCliSourceInput],
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliIntegrationCatalogDraft> {
    integration::source_draft(draft, manifest, expected_path, captured)
}

pub fn validate_integration_input_plan(
    draft: &Draft,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<()> {
    integration::validate_pending(draft, manifest, plan)
}

pub fn mixed_source_draft(
    draft: &Draft,
    manifest: &Manifest,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliMixedCatalogDraft> {
    mixed_source::build(draft, manifest)
}
pub fn validate_mixed_input_plan(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<()> {
    mixed::validate_pending(draft, manifest, plan)
}
pub fn has_source_task_method(manifest: &Manifest) -> bool {
    mixed::has_source_task_check(manifest)
}

pub fn only_source_integration_methods(manifest: &Manifest) -> bool {
    mixed::only_source_integration(manifest)
}
pub fn has_source_automated_method(manifest: &Manifest) -> bool {
    mixed::has_source_automated(manifest)
}
