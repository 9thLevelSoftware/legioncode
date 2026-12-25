#![forbid(unsafe_code)]
//! Dual Sensor Registry (`computational` vs `inferential`) and `HarnessHealthReport`
//! aggregation (`workbench.getHarnessHealth`).

use std::path::{Path, PathBuf};

use legion_contracts::ids::ProjectId;
use legion_contracts::workbench::{
    AegisCanaryState, AegisCanaryStatus, AutonomyMode, HarnessHealthReport, LessonProposalStatus,
    SensorKind, SensorStatus, SensorSummary, WorkbenchGetHarnessHealthInput, WorkbenchRequestError,
    WorkbenchRequestErrorCode,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{
    ensure_workbench_schema, get_project_mode_state, list_lessons, list_qualifications,
};
use legion_persistence::workflow_board_repo::{get_board_snapshot, get_card_execution_detail};
use rusqlite::Connection;

use crate::aegis_bridge::{WorkspaceHarnessInspection, evaluate_aegis_status};
use crate::context_pack::{internal_wb, invalid_in, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;
use crate::protected_inputs::{load_verification_manifest, verify_protected_inputs_unchanged};
pub use crate::workbench_gates::{ReportSensorInput, record_reported_sensor, set_autonomy_mode};
use crate::workbench_gates::{compute_active_human_gates, read_reported_sensors};
use crate::workflow_board_fs::{
    resolve_card_workspace_root, resolve_confined_card_dir_if_exists, validate_safe_card_id,
};

/// Evaluates and aggregates [`HarnessHealthReport`] (`workbench.getHarnessHealth`).
pub async fn build_harness_health_report(
    conn_mutex: &std::sync::Mutex<Connection>,
    input: &WorkbenchGetHarnessHealthInput,
) -> Result<HarnessHealthReport, WorkbenchRequestError> {
    let pre = {
        let conn = conn_mutex
            .lock()
            .map_err(|_| internal_wb("Database mutex poisoned"))?;
        load_health_db_snapshot(&conn, input)?
    };

    let (inspection, canary) = evaluate_aegis_status(&pre.ws_root).await;
    let policy_overrides = if pre.db_overrides.is_empty() {
        inspection.file_overrides.clone()
    } else {
        pre.db_overrides
    };

    let reported = read_reported_sensors(&pre.ws_root);
    let (computational_sensors, inferential_sensors) = assemble_dual_sensors(
        &pre.ws_root,
        &inspection,
        &canary,
        &pre.card_ids,
        &pre.check_summaries,
        pre.review_summary.as_ref(),
        &reported,
    );
    let active_human_gates = compute_active_human_gates(
        &pre.ws_root,
        &pre.touched_paths,
        pre.awaiting_ship,
        pre.has_pending_codify,
    );

    Ok(HarnessHealthReport {
        project_id: ProjectId::new(&pre.project_id).map_err(invalid_in)?,
        autonomy_mode: pre.autonomy_mode,
        harness_present: inspection.harness_present,
        policy_overrides,
        canary,
        qualifications: pre.qualifications,
        computational_sensors,
        inferential_sensors,
        active_human_gates,
        generated_at: utc_now_iso(),
    })
}

struct DbHealthSnapshot {
    project_id: String,
    ws_root: PathBuf,
    autonomy_mode: AutonomyMode,
    db_overrides: Vec<legion_contracts::workbench::HarnessRuleOverride>,
    qualifications: Vec<legion_contracts::workbench::RuntimeQualificationRecord>,
    card_ids: Vec<String>,
    check_summaries: Vec<SensorSummary>,
    review_summary: Option<SensorSummary>,
    touched_paths: Vec<String>,
    awaiting_ship: bool,
    has_pending_codify: bool,
}

fn load_health_db_snapshot(
    conn: &Connection,
    input: &WorkbenchGetHarnessHealthInput,
) -> Result<DbHealthSnapshot, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let proj = find_project_by_id_or_workspace(conn, input.project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", input.project_id.as_str()),
            )
        })?;
    let mut ws_root = PathBuf::from(&proj.workspace_root);
    let mode_state = get_project_mode_state(conn, &proj.id).map_err(map_wb_repo_err)?;
    let autonomy_mode = mode_state
        .as_ref()
        .map_or(AutonomyMode::Delegate, |s| s.autonomy_mode);
    let db_overrides = mode_state.map_or_default(|s| s.policy_overrides);
    let qualifications = list_qualifications(conn, &proj.id).map_err(map_wb_repo_err)?;

    let card_ids: Vec<String> = if let Some(ref cid) = input.card_id {
        let safe = validate_safe_card_id(cid.as_str()).map_err(|e| {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidInput, e.message)
        })?;
        vec![safe.to_owned()]
    } else {
        get_board_snapshot(conn, &proj.id, &utc_now_iso()).map_or_else(
            |_| Vec::new(),
            |b| b.cards.into_iter().map(|c| c.card_id).collect(),
        )
    };

    let mut check_summaries = Vec::new();
    let mut rev_agg = ReviewSensorAccum::default();
    let mut touched_paths = Vec::new();
    let mut awaiting_ship = false;

    for cid in &card_ids {
        let exec = match get_card_execution_detail(conn, cid) {
            Ok(e) if e.planning.card_detail.card.project_id == proj.id => e,
            _ if input.card_id.is_some() => {
                return Err(WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::CardNotFound,
                    format!(
                        "Workflow card `{cid}` was not found in project `{}`",
                        proj.id
                    ),
                ));
            }
            _ => continue,
        };
        if input.card_id.is_some()
            && let Ok(cws) = resolve_card_workspace_root(conn, &exec.planning.card_detail.card)
        {
            ws_root = cws;
        }
        awaiting_ship |= exec.planning.card_detail.card.stage == "ship";
        for t in &exec.planning.tasks {
            if let Ok(allowed) = serde_json::from_str::<Vec<String>>(&t.files_allowed_json) {
                touched_paths.extend(allowed);
            }
        }
        collect_card_check_sensors(&exec, &mut check_summaries);
        rev_agg.observe_runs(&exec.review_runs);
    }

    let review_summary = rev_agg.into_summary();

    let lessons = list_lessons(conn, &proj.id, None).map_err(map_wb_repo_err)?;
    let has_pending_codify = lessons.iter().any(|l| {
        matches!(
            l.status,
            LessonProposalStatus::Proposed | LessonProposalStatus::Approved
        )
    });

    Ok(DbHealthSnapshot {
        project_id: proj.id,
        ws_root,
        autonomy_mode,
        db_overrides,
        qualifications,
        card_ids,
        check_summaries,
        review_summary,
        touched_paths,
        awaiting_ship,
        has_pending_codify,
    })
}

fn collect_card_check_sensors(
    exec: &legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail,
    out: &mut Vec<SensorSummary>,
) {
    for chk in &exec.planning.planned_checks {
        let pass_count = exec
            .check_receipts
            .iter()
            .filter(|r| r.check_id == chk.check_id && r.status == "passed")
            .count() as u64;
        let fail_count = exec
            .check_receipts
            .iter()
            .filter(|r| r.check_id == chk.check_id && r.status == "failed")
            .count() as u64;
        let status = match chk.status.as_str() {
            "passed" => SensorStatus::Passed,
            "failed" => SensorStatus::Failed,
            "running" => SensorStatus::Running,
            _ => SensorStatus::Idle,
        };
        out.push(SensorSummary {
            sensor_id: format!("check:{}", chk.check_id),
            label: chk.label.clone().unwrap_or_else(|| chk.check_id.clone()),
            kind: SensorKind::Computational,
            status,
            pass_count,
            fail_count,
            last_run_at: chk.last_run_at.clone(),
            detail: chk.last_output_excerpt.clone(),
        });
    }
}

#[derive(Default)]
struct ReviewSensorAccum {
    pass_count: u64,
    fail_count: u64,
    last_run_at: Option<String>,
    detail: Option<String>,
}

impl ReviewSensorAccum {
    fn observe_runs(
        &mut self,
        runs: &[legion_persistence::workflow_board_repo::types_m3::ReviewRunRow],
    ) {
        for r in runs {
            if r.verdict == "approved" {
                self.pass_count += 1;
            } else if matches!(r.verdict.as_str(), "failed" | "changes_requested") {
                self.fail_count += 1;
            }
            if self
                .last_run_at
                .as_ref()
                .is_none_or(|prev| &r.updated_at > prev)
            {
                self.last_run_at = Some(r.updated_at.clone());
                self.detail.clone_from(&r.summary);
            }
        }
    }

    fn into_summary(self) -> Option<SensorSummary> {
        (self.pass_count > 0 || self.fail_count > 0).then(|| SensorSummary {
            sensor_id: "stage-review".to_owned(),
            label: "Fresh-Context Stage Reviewer".to_owned(),
            kind: SensorKind::Inferential,
            status: if self.fail_count > 0 && self.pass_count == 0 {
                SensorStatus::Failed
            } else {
                SensorStatus::Passed
            },
            pass_count: self.pass_count,
            fail_count: self.fail_count,
            last_run_at: self.last_run_at,
            detail: self.detail,
        })
    }
}

fn assemble_dual_sensors(
    ws_root: &Path,
    inspection: &WorkspaceHarnessInspection,
    canary: &AegisCanaryStatus,
    card_ids: &[String],
    check_summaries: &[SensorSummary],
    review_summary: Option<&SensorSummary>,
    reported: &[SensorSummary],
) -> (Vec<SensorSummary>, Vec<SensorSummary>) {
    let mut comp = Vec::new();
    let mut inf = Vec::new();

    let mut tampered_all = Vec::new();
    let mut checked_manifests = 0_u64;
    for cid in card_ids {
        if let Ok(Some(card_dir)) = resolve_confined_card_dir_if_exists(ws_root, cid)
            && let Some(manifest) = load_verification_manifest(&card_dir)
        {
            checked_manifests += 1;
            tampered_all
                .extend(verify_protected_inputs_unchanged(ws_root, &manifest).tampered_paths);
        }
    }
    comp.push(SensorSummary {
        sensor_id: "protected-inputs".to_owned(),
        label: "Protected Verification Input Integrity".to_owned(),
        kind: SensorKind::Computational,
        status: if !tampered_all.is_empty() {
            SensorStatus::Failed
        } else if checked_manifests > 0 {
            SensorStatus::Passed
        } else {
            SensorStatus::Idle
        },
        pass_count: if tampered_all.is_empty() {
            checked_manifests
        } else {
            0
        },
        fail_count: u64::from(!tampered_all.is_empty()),
        last_run_at: canary.checked_at.clone(),
        detail: (!tampered_all.is_empty()).then(|| {
            format!(
                "Tampered protected verification inputs: {}",
                tampered_all.join(", ")
            )
        }),
    });

    comp.push(SensorSummary {
        sensor_id: "aegis-canary".to_owned(),
        label: "Aegis PreToolUse & Hook Fixtures".to_owned(),
        kind: SensorKind::Computational,
        status: match canary.state {
            AegisCanaryState::Healthy => SensorStatus::Passed,
            AegisCanaryState::Degraded => SensorStatus::Failed,
            AegisCanaryState::Uninitialized => {
                if inspection.hook_test_counts.0 > 0
                    && inspection.hook_test_counts.1 == inspection.hook_test_counts.0
                {
                    SensorStatus::Passed
                } else {
                    SensorStatus::Idle
                }
            }
            AegisCanaryState::Unavailable => SensorStatus::Unavailable,
        },
        pass_count: canary.passed_checks,
        fail_count: canary.total_checks.saturating_sub(canary.passed_checks),
        last_run_at: canary.checked_at.clone(),
        detail: canary.message.clone(),
    });
    comp.extend(check_summaries.iter().cloned());

    inf.push(review_summary.cloned().unwrap_or_else(|| SensorSummary {
        sensor_id: "stage-review".to_owned(),
        label: "Fresh-Context Stage Reviewer".to_owned(),
        kind: SensorKind::Inferential,
        status: SensorStatus::Idle,
        pass_count: 0,
        fail_count: 0,
        last_run_at: None,
        detail: None,
    }));
    let evals_present = ws_root.join("evals").is_dir();
    inf.push(SensorSummary {
        sensor_id: "eval-suite".to_owned(),
        label: "Offline & Live Evaluation Graders".to_owned(),
        kind: SensorKind::Inferential,
        status: if evals_present {
            SensorStatus::Idle
        } else {
            SensorStatus::Unavailable
        },
        pass_count: 0,
        fail_count: 0,
        last_run_at: None,
        detail: (!evals_present).then(|| "No `evals/` directory found in workspace".to_owned()),
    });

    for rep in reported {
        let dest = match rep.kind {
            SensorKind::Computational => &mut comp,
            SensorKind::Inferential => &mut inf,
        };
        if let Some(slot) = dest.iter_mut().find(|s| s.sensor_id == rep.sensor_id) {
            *slot = rep.clone();
        } else {
            dest.push(rep.clone());
        }
    }
    (comp, inf)
}
