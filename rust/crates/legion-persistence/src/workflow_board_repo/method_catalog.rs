use super::{WorkflowBoardRepoError, types_m2::CardPlanningDetail};
use legion_contracts::workflow_board::{
    AcceptanceMethodCatalogEntry, AcceptanceMethodKind, AcceptanceMethodOption,
    AcceptanceMethodSelection, SelectAcceptanceMethodInput, WorkflowBoardPlanDocument,
};
use rusqlite::{Connection, OptionalExtension as _, params};

type Result<T> = std::result::Result<T, WorkflowBoardRepoError>;
fn invalid(message: impl Into<String>) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::Sqlite {
        operation: "acceptance_method_catalog",
        source,
    }
}
pub fn digest<T: serde::Serialize>(value: &T) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|error| invalid(error.to_string()))?;
    Ok(super::invalidation_digests::compute_prefixed_sha256(&bytes))
}
pub fn catalog(planning: &CardPlanningDetail) -> Result<Vec<AcceptanceMethodCatalogEntry>> {
    let Some(raw) = &planning.card_detail.card.plan_json else {
        return Ok(Vec::new());
    };
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| invalid(error.to_string()))?;
    let Some(value) = value.get("acceptanceMethodCatalog") else {
        return Ok(Vec::new());
    };
    serde_json::from_value(value.clone()).map_err(|error| invalid(error.to_string()))
}
pub fn identity(
    planning: &CardPlanningDetail,
) -> Result<Option<legion_contracts::workflow_board::AcceptanceMethodCatalogIdentity>> {
    let entries = catalog(planning)?;
    if entries.is_empty() {
        return Ok(None);
    }
    let methods = entries
        .iter()
        .flat_map(|entry| {
            entry.methods.iter().map(move |method| {
                Ok(legion_contracts::workflow_board::AcceptanceMethodIdentity {
                    criterion_id: entry.criterion_id.clone(),
                    method_id: method.id.clone(),
                    method_digest: digest(method)?,
                })
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(
        legion_contracts::workflow_board::AcceptanceMethodCatalogIdentity {
            catalog_digest: digest(&entries)?,
            methods,
        },
    ))
}
pub fn validate(planning: &CardPlanningDetail) -> Result<Vec<String>> {
    let entries = catalog(planning)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let authored = declared_plan(planning.card_detail.card.plan_json.as_deref())?;
    if entries.len() > 100
        || serde_json::to_vec(&entries)
            .map_err(|error| invalid(error.to_string()))?
            .len()
            > 262_144
    {
        return Err(invalid(
            "Acceptance method catalog exceeds its capture limit",
        ));
    }
    let criteria = super::plan_readiness::extract_spec_ac_ids(&planning.card_detail.card.spec_json);
    let mut ids = std::collections::BTreeSet::new();
    for entry in &entries {
        if authored.as_ref().is_some_and(|plan| {
            plan.ac_mappings
                .iter()
                .any(|mapping| mapping.criterion_id == entry.criterion_id)
        }) {
            return Err(invalid(
                "Catalog criteria cannot also have an authored legacy mapping; refresh the Plan editor",
            ));
        }
        if !criteria.contains(&entry.criterion_id)
            || !ids.insert(entry.criterion_id.clone())
            || entry.methods.is_empty()
            || entry.methods.len() > 8
        {
            return Err(invalid(
                "Method catalogs require distinct existing criteria and one to eight alternatives",
            ));
        }
        let mut methods = std::collections::BTreeSet::new();
        for method in &entry.methods {
            if method.id.trim().is_empty() || method.id.len() > 256 || !methods.insert(&method.id) {
                return Err(invalid(
                    "Method options require distinct nonempty IDs of at most 256 bytes",
                ));
            }
            validate_option(planning, entry, method)?;
        }
    }
    Ok(ids.into_iter().collect())
}
fn validate_assurance_option(
    planning: &CardPlanningDetail,
    option: &AcceptanceMethodOption,
) -> Result<()> {
    use legion_contracts::workflow_board::{
        AssuranceResultPredicate, WorkflowBoardAcceptanceBoundary as Boundary,
        WorkflowBoardAcceptancePhase as Phase,
    };
    let assurance = option
        .assurance
        .as_ref()
        .ok_or_else(|| invalid("Typed Assurance definition unavailable"))?;
    let AssuranceResultPredicate::AssuranceResult {
        validator_id,
        asset_entry_id,
        asset_entry_digest,
        binding_digest,
    } = &assurance.predicate;
    if option.mapping.is_some()
        || assurance.phase != Phase::PreDelivery
        || assurance.boundary != Boundary::Real
        || assurance.expected_observation.trim().is_empty()
        || assurance.expected_observation.len() > 16_384
        || validator_id.trim().is_empty()
        || asset_entry_id.trim().is_empty()
        || !binding_digest.starts_with("sha256:")
        || [asset_entry_digest, binding_digest].iter().any(|value| {
            let raw = value.strip_prefix("sha256:").unwrap_or(value);
            raw.len() != 64
                || !raw
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        || option.task_ids.is_empty()
        || option.task_ids.len() > 100
        || option
            .task_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != option.task_ids.len()
        || option
            .task_ids
            .iter()
            .any(|id| !planning.tasks.iter().any(|task| task.task_id == *id))
    {
        return Err(invalid(
            "Assurance requires exact responsible tasks and distinct real pre-delivery collector predicate",
        ));
    }
    Ok(())
}
fn validate_option(
    planning: &CardPlanningDetail,
    entry: &AcceptanceMethodCatalogEntry,
    option: &AcceptanceMethodOption,
) -> Result<()> {
    use legion_contracts::workflow_board::WorkflowBoardEvidenceMethod as Method;
    if option.kind == AcceptanceMethodKind::Assurance {
        return validate_assurance_option(planning, option);
    }
    let mapping = option.operational_mapping().map_err(invalid)?;
    if mapping.criterion_id != entry.criterion_id || mapping.acceptance_procedure.is_none() {
        return Err(invalid(
            "Each method requires its exact criterion and an explicit acceptance procedure",
        ));
    }
    legion_contracts::workflow_board::m2_validators::validate_ac_mappings_partial(
        std::slice::from_ref(mapping),
    )
    .map_err(invalid)?;
    super::acceptance_procedures::validate_declared_condition(
        &planning.card_detail.card.spec_json,
        &entry.criterion_id,
        mapping.acceptance_procedure.as_ref(),
    )?;
    let tasks: std::collections::BTreeSet<_> = option.task_ids.iter().collect();
    if tasks.len() != option.task_ids.len()
        || option.task_ids.len() > 100
        || tasks.iter().any(|id| {
            !planning
                .tasks
                .iter()
                .any(|task| task.task_id.as_str() == id.as_str())
        })
    {
        return Err(invalid(
            "Acceptance method responsible tasks must be unique existing task IDs",
        ));
    }
    let expected = match option.kind {
        AcceptanceMethodKind::TaskCheck | AcceptanceMethodKind::IntegrationCheck => {
            Method::Automated
        }
        AcceptanceMethodKind::Manual => Method::Manual,
        AcceptanceMethodKind::External => Method::External,
        AcceptanceMethodKind::Assurance => {
            return Err(invalid(
                "Assurance requires exact149 binding and collector-backed approval",
            ));
        }
    };
    if mapping.method != expected {
        return Err(invalid(
            "Acceptance method kind conflicts with its operational mapping",
        ));
    }
    if option.kind == AcceptanceMethodKind::IntegrationCheck && tasks.is_empty() {
        return Err(invalid(
            "Integration-check methods require their responsible task scope",
        ));
    }
    if mapping.method == Method::Automated {
        let ids = mapping.check_ids.as_deref().unwrap_or(&[]);
        if ids.is_empty() || mapping.command.is_some() {
            return Err(invalid("Catalog checks require explicit planned check IDs"));
        }
        for id in ids {
            let check = planning
                .planned_checks
                .iter()
                .find(|check| check.check_id == *id)
                .ok_or_else(|| invalid("Catalog method names an unplanned check"))?;
            if option.kind == AcceptanceMethodKind::TaskCheck
                && (tasks.is_empty()
                    || !option.task_ids.iter().any(|task_id| {
                        planning
                            .tasks
                            .iter()
                            .find(|task| task.task_id == *task_id)
                            .and_then(|task| {
                                serde_json::from_str::<Vec<Vec<String>>>(
                                    &task.verification_commands_json,
                                )
                                .ok()
                            })
                            .is_some_and(|commands| {
                                commands.iter().any(|argv| {
                                    serde_json::to_string(argv).ok().as_deref()
                                        == Some(check.argv_json.as_str())
                                })
                            })
                    }))
            {
                return Err(invalid(
                    "A task-check method must bind an exact check on a responsible task",
                ));
            }
        }
    }
    Ok(())
}
pub fn validate_check_selection(conn: &Connection, card: &str, check: &str) -> Result<()> {
    let planning = super::get_card_planning_detail(conn, card)?;
    for entry in catalog(&planning)? {
        let Some(selection) = selected(conn, card, &entry.criterion_id)? else {
            continue;
        };
        let Some(method) = entry
            .methods
            .iter()
            .find(|method| method.id == selection.method_id)
        else {
            return Err(invalid("The selected acceptance method is missing"));
        };
        if method.kind == AcceptanceMethodKind::IntegrationCheck
            && method
                .operational_mapping()
                .map_err(invalid)?
                .check_ids
                .as_ref()
                .is_some_and(|ids| ids.iter().any(|id| id == check))
            && method.task_ids.iter().any(|id| {
                !planning
                    .tasks
                    .iter()
                    .any(|task| task.task_id == *id && task.status == "completed")
            })
        {
            return Err(invalid(
                "Settle the integration method's responsible tasks before running its check",
            ));
        }
    }
    Ok(())
}
pub fn selections(conn: &Connection, card: &str) -> Result<Vec<AcceptanceMethodSelection>> {
    let mut stmt = conn.prepare("SELECT r.record_json FROM workflow_board_method_selections s JOIN workflow_board_method_selection_receipts r USING(selection_id) JOIN workflow_board_approvals a ON a.card_id=s.card_id AND a.id=json_extract(r.record_json,'$.planApprovalId') AND a.status='valid' WHERE s.card_id=?1 ORDER BY s.criterion_id").map_err(sql)?;
    stmt.query_map([card], |row| row.get::<_, String>(0))
        .map_err(sql)?
        .map(|raw| {
            serde_json::from_str(&raw.map_err(sql)?).map_err(|error| invalid(error.to_string()))
        })
        .collect()
}
pub fn selected(
    conn: &Connection,
    card: &str,
    criterion: &str,
) -> Result<Option<AcceptanceMethodSelection>> {
    Ok(selections(conn, card)?
        .into_iter()
        .find(|entry| entry.criterion_id == criterion))
}

pub fn checks_current(
    conn: &Connection,
    card: &str,
    criterion: &str,
    checks_json: &str,
) -> Result<bool> {
    let planning = super::get_card_planning_detail(conn, card)?;
    if !catalog(&planning)?
        .iter()
        .any(|entry| entry.criterion_id == criterion)
    {
        return Ok(true);
    }
    let Some(selection) = selected(conn, card, criterion)? else {
        return Ok(false);
    };
    let checks: Vec<String> =
        serde_json::from_str(checks_json).map_err(|error| invalid(error.to_string()))?;
    for check in checks {
        let fresh:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_planned_checks p JOIN workflow_board_check_receipts r ON r.id=p.last_receipt_id WHERE p.card_id=?1 AND p.check_id=?2 AND r.card_revision>=?3)",params![card,check,selection.card_revision],|row|row.get(0)).map_err(sql)?;
        if !fresh {
            return Ok(false);
        }
    }
    Ok(true)
}
pub fn replay(
    conn: &Connection,
    input: &SelectAcceptanceMethodInput,
    actor: &str,
    session: &str,
) -> Result<Option<AcceptanceMethodSelection>> {
    let prior: Option<(String, String)> = conn.query_row("SELECT request_digest,record_json FROM workflow_board_method_selection_receipts WHERE card_id=?1 AND command_id=?2",params![input.card_id.as_str(),input.command_id],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    prior
        .map(|(prior_digest, record)| {
            if prior_digest != digest(&(input, actor, session))? {
                return Err(invalid(
                    "The command ID was already used for different method selection authority",
                ));
            }
            serde_json::from_str(&record).map_err(|error| invalid(error.to_string()))
        })
        .transpose()
}
pub fn select(
    conn: &Connection,
    input: &SelectAcceptanceMethodInput,
    actor: &str,
    session: &str,
    now: &str,
) -> Result<AcceptanceMethodSelection> {
    if input.command_id.trim().is_empty() || input.command_id.len() > 256 {
        return Err(invalid("Method selection requires a bounded command ID"));
    }
    if let Some(prior) = replay(conn, input, actor, session)? {
        return Ok(prior);
    }
    let tx = super::WriteTx::begin(conn)?;
    let planning = super::get_card_planning_detail(conn, input.card_id.as_str())?;
    let card = &planning.card_detail.card;
    if card.revision
        != i64::try_from(input.expected_revision).map_err(|error| invalid(error.to_string()))?
    {
        return Err(WorkflowBoardRepoError::RevisionConflict {
            card_id: card.card_id.clone(),
            expected_revision: i64::try_from(input.expected_revision)
                .map_err(|error| invalid(error.to_string()))?,
            actual_revision: card.revision,
        });
    }
    if card.status != "active" || !matches!(card.stage.as_str(), "execute" | "ship") {
        return Err(invalid(
            "Select a method on an active approved Execute or Ship card",
        ));
    }
    super::product_governance::validate_current_plan_product_governance(conn, &card.card_id)?;
    let approval = planning
        .card_detail
        .approvals
        .iter()
        .find(|approval| {
            approval.id == input.expected_plan_approval_id
                && approval.gate == "plan"
                && approval.status == "valid"
                && Some(approval.artifact_digest.as_str()) == card.plan_digest.as_deref()
        })
        .ok_or_else(|| {
            invalid("Method selection requires the exact current native Plan approval")
        })?;
    validate(&planning)?;
    let entries = catalog(&planning)?;
    if digest(&entries)? != input.catalog_digest {
        return Err(invalid("The approved method catalog changed"));
    }
    let option = entries
        .iter()
        .find(|entry| entry.criterion_id == input.criterion_id)
        .and_then(|entry| {
            entry
                .methods
                .iter()
                .find(|method| method.id == input.method_id)
        })
        .ok_or_else(|| invalid("Method is outside the approved criterion catalog"))?;
    if digest(option)? != input.method_digest {
        return Err(invalid("The approved method definition changed"));
    }
    if option.kind == AcceptanceMethodKind::Assurance {
        let draft = super::cli_adoption_spec_mapping::adoption(conn, &card.card_id)?
            .ok_or_else(|| invalid("Assurance requires captured source adoption"))?;
        let plan = declared_plan(planning.card_detail.card.plan_json.as_deref())?
            .ok_or_else(|| invalid("Assurance Plan unavailable"))?;
        super::cli_adoption_assurance_method::require_catalog(conn, &card.card_id, &draft, &plan)?;
    }
    let revision = card.revision + 1;
    let selection = AcceptanceMethodSelection {
        selection_id: format!("method-{}", uuid::Uuid::new_v4().simple()),
        criterion_id: input.criterion_id.clone(),
        method_id: input.method_id.clone(),
        catalog_digest: input.catalog_digest.clone(),
        method_digest: input.method_digest.clone(),
        plan_approval_id: approval.id.clone(),
        card_revision: u64::try_from(revision).map_err(|error| invalid(error.to_string()))?,
        selected_by: actor.into(),
        selected_session: session.into(),
        selected_at: now.into(),
    };
    conn.execute("INSERT INTO workflow_board_method_selection_receipts(selection_id,card_id,command_id,request_digest,record_json) VALUES(?1,?2,?3,?4,?5)",params![selection.selection_id,card.card_id,input.command_id,digest(&(input,actor,session))?,serde_json::to_string(&selection).map_err(|error|invalid(error.to_string()))?]).map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_method_selections(card_id,criterion_id,selection_id) VALUES(?1,?2,?3) ON CONFLICT(card_id,criterion_id) DO UPDATE SET selection_id=excluded.selection_id",params![card.card_id,input.criterion_id,selection.selection_id]).map_err(sql)?;
    materialize(conn, &card.card_id, &input.criterion_id, option, now)?;
    conn.execute(
        "UPDATE workflow_board_cards SET revision=?2,updated_at=?3 WHERE card_id=?1",
        params![card.card_id, revision, now],
    )
    .map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_revisions(id,card_id,revision,stage,kind,summary,spec_digest,plan_digest,created_at,payload_json) VALUES(?1,?2,?3,?4,'acceptance_method_selected',?5,?6,?7,?8,?9)",params![format!("revision-{}",selection.selection_id),card.card_id,revision,card.stage,format!("Selected method {} for {}",input.method_id,input.criterion_id),card.spec_digest,card.plan_digest,now,serde_json::to_string(&selection).map_err(|error|invalid(error.to_string()))?]).map_err(sql)?;
    conn.execute("UPDATE workflow_board_review_runs SET status='stale' WHERE card_id=?1 AND status='completed'",[&card.card_id]).map_err(sql)?;
    tx.commit()?;
    Ok(selection)
}
fn materialize(
    conn: &Connection,
    card: &str,
    criterion: &str,
    option: &AcceptanceMethodOption,
    now: &str,
) -> Result<()> {
    if option.kind == AcceptanceMethodKind::Assurance {
        conn.execute(
            "DELETE FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2",
            params![card, criterion],
        )
        .map_err(sql)?;
        return super::plan_writes::insert_ac_evidence(
            conn,
            card,
            &super::types_m2::AcMappingInput {
                criterion_id: criterion,
                method: "automated",
                acceptance_procedure: None,
                check_ids: &[],
                command_argv: None,
                procedure: None,
                evidence_ref: None,
                external_source: None,
            },
            now,
        );
    }
    let m = option.operational_mapping().map_err(invalid)?;
    let checks: Vec<&str> = m
        .check_ids
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(String::as_str)
        .collect();
    let method = match m.method {
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::Automated => "automated",
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::Manual => "manual",
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::External => "external",
    };
    let input = super::types_m2::AcMappingInput {
        criterion_id: &m.criterion_id,
        method,
        acceptance_procedure: m.acceptance_procedure.as_ref(),
        check_ids: &checks,
        command_argv: m.command.as_deref(),
        procedure: m.procedure.as_deref(),
        evidence_ref: m.external_ref.as_deref(),
        external_source: m.external_source.as_deref(),
    };
    conn.execute(
        "DELETE FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2",
        params![card, m.criterion_id],
    )
    .map_err(sql)?;
    super::plan_writes::insert_ac_evidence(conn, card, &input, now)
}

pub fn declared_plan(raw: Option<&str>) -> Result<Option<WorkflowBoardPlanDocument>> {
    raw.map(|raw| serde_json::from_str(raw).map_err(|error| invalid(error.to_string())))
        .transpose()
}
