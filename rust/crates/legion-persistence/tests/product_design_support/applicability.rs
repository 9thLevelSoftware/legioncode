use super::*;
use legion_contracts::workflow_board::design::{
    ProductDesignArtifactKind, ProductDesignDisposition,
};
use legion_contracts::workflow_board::product::ProductTargetRevision;
use rusqlite::Connection;

#[test]
fn authored_library_and_mobile_design_applicability_requires_exact_review() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    for mobile in [false, true] {
        let project = if mobile {
            "mobile-applicability"
        } else {
            "library-applicability"
        };
        let target = accept_target(conn, project, mobile)?;
        let content = design_content(mobile)?;
        if mobile {
            prove_missing_interaction_blocked(conn, project, &target, &content)?;
        }
        let state = get_design(conn, project)?;
        let saved = command(
            conn,
            project,
            &target,
            state.revision,
            "save-valid",
            ProductDesignAction::SaveDraft { content },
        )?;
        let design = saved.draft.ok_or("design")?;
        assert_applicability(&design, mobile)?;
        let submitted = command(
            conn,
            project,
            &target,
            saved.revision,
            "submit-valid",
            ProductDesignAction::SubmitDraft {
                design_id: design.design_id.clone(),
            },
        )?;
        let accept = ProductDesignAction::AcceptDesign {
            design_id: design.design_id.clone(),
            digest: design.digest.clone(),
        };
        assert!(
            command(
                conn,
                project,
                &target,
                submitted.revision,
                "without-review",
                accept.clone()
            )
            .is_err()
        );
        let review: ProductDesignReviewInput = serde_json::from_value(
            json!({"scope":"Exact authored requirement and area dispositions", "procedure":"Compare the accepted requirement with this exact artifact and inspect authored API compatibility or offline/error/permission states", "findings":[], "limitations":"Design review only; no runtime verification"}),
        )?;
        assert!(
            command(
                conn,
                project,
                &target,
                submitted.revision,
                "wrong-digest",
                ProductDesignAction::RecordReview {
                    expected_downstream_impact_digest: None,
                    design_id: design.design_id.clone(),
                    digest: "sha256:wrong".into(),
                    review: review.clone()
                }
            )
            .is_err()
        );
        let reviewed = command(
            conn,
            project,
            &target,
            submitted.revision,
            "exact-review",
            ProductDesignAction::RecordReview {
                expected_downstream_impact_digest: None,
                design_id: design.design_id,
                digest: design.digest.clone(),
                review,
            },
        )?;
        let accepted = command(
            conn,
            project,
            &target,
            reviewed.revision,
            "accept-reviewed",
            accept,
        )?
        .accepted
        .ok_or("accepted")?;
        assert_eq!(accepted.digest, design.digest);
        assert_eq!(
            accepted.content.artifacts[0].requirement_ids,
            vec!["contract"]
        );
        assert!(accepted.review.is_some());
    }
    Ok(())
}

fn accept_target(
    conn: &Connection,
    project: &str,
    mobile: bool,
) -> Result<ProductTargetRevision, Box<dyn std::error::Error>> {
    let statement = if mobile {
        "Mobile save interaction must describe offline draft retention, write errors and permission denial before retry"
    } else {
        "Library API preserves typed call signatures and compatibility; no end-user interaction surface exists"
    };
    let target: ProductTargetContent = serde_json::from_value(
        json!({"title":project,"purpose":statement,"users":[if mobile {"Mobile user"} else {"Library integrator"}],"outcomes":["Predictable contract"],"constraints":[],"exclusions":[],"finishConditions":["Contract designed"],"capabilities":[{"id":"api","title":"Contract","outcome":"Predictable behavior"}],"journeys":[],"requirements":[{"id":"contract","capabilityId":"api","statement":statement,"expectedObservation":"Exact authored contract is covered by accepted design"}]}),
    )?;
    let apply = |id: &str, expected_revision, action| {
        apply_product_command(
            conn,
            &ProductTargetCommand {
                project_id: project.into(),
                command_id: id.into(),
                actor_id: "owner".into(),
                session_id: "session".into(),
                expected_revision,
                expected_baseline_id: None,
                action,
            },
            NOW,
        )
    };
    let draft = apply("target", 0, ProductTargetAction::SaveDraft { target })?
        .draft
        .ok_or("target")?;
    apply(
        "submit",
        1,
        ProductTargetAction::SubmitDraft {
            baseline_id: draft.baseline_id.clone(),
        },
    )?;
    apply(
        "accept",
        2,
        ProductTargetAction::AcceptBaseline {
            baseline_id: draft.baseline_id,
            digest: draft.digest,
        },
    )?
    .accepted
    .ok_or_else(|| "accepted target".into())
}

fn design_content(mobile: bool) -> Result<ProductDesignContent, Box<dyn std::error::Error>> {
    let id = if mobile {
        "save-interaction"
    } else {
        "api-compatibility"
    };
    let areas: Vec<_> = ["product","ux","domain","architecture","interfaces","quality","operations"].into_iter().map(|area| {
        let excluded = !mobile && area == "ux";
        json!({"area":area,"disposition":if excluded {"not_applicable"} else {"required"},"rationale":if excluded {"Library exposes only a typed API; no human interface or wireframe applies"} else {"Explicitly required by the authored contract"},"sourceRefs":["intent:contract"],"artifactIds":if excluded {vec![]} else {vec![id]}})
    }).collect();
    Ok(serde_json::from_value(
        json!({"title":"Authored applicability","areas":areas,"artifacts":[{"id":id,"title":"Exact contract","kind":if mobile {"interaction"} else {"document"},"content":if mobile {"Save control: while offline retain editable draft and display offline state. On write error retain text and offer deliberate retry. Permission denial disables save, explains missing permission, and preserves draft. On success show committed state."} else {"Public API accepts a typed request and returns a typed result. Additive optional fields preserve old call sites; incompatible signatures require a major version. No interaction design or wireframe is applicable."},"requirementIds":["contract"],"sourceRefs":["intent:contract"]}]}),
    )?)
}

fn prove_missing_interaction_blocked(
    conn: &Connection,
    project: &str,
    target: &ProductTargetRevision,
    content: &ProductDesignContent,
) -> TestResult {
    let mut omitted = content.clone();
    omitted.artifacts.clear();
    let saved = command(
        conn,
        project,
        target,
        0,
        "omit-interaction",
        ProductDesignAction::SaveDraft { content: omitted },
    )?;
    let draft = saved.draft.ok_or("incomplete design")?;
    assert!(
        draft
            .structural_issues
            .iter()
            .any(|issue| issue.contains("contract"))
    );
    assert!(
        draft
            .structural_issues
            .iter()
            .any(|issue| issue.contains("save-interaction"))
    );
    assert!(
        command(
            conn,
            project,
            target,
            saved.revision,
            "submit-omission",
            ProductDesignAction::SubmitDraft {
                design_id: draft.design_id
            }
        )
        .is_err()
    );
    assert!(get_design(conn, project)?.accepted.is_none());
    Ok(())
}

fn command(
    conn: &Connection,
    project: &str,
    target: &ProductTargetRevision,
    revision: u64,
    id: &str,
    action: ProductDesignAction,
) -> Result<
    legion_contracts::workflow_board::design::ProductDesignSnapshot,
    legion_persistence::product_target_repo::ProductTargetError,
> {
    apply_design_command(
        conn,
        &ProductDesignCommandInput {
            command_id: id.into(),
            project_id: ProjectId::new(project).expect("synthetic project"),
            expected_revision: revision,
            expected_baseline_id: Some(target.baseline_id.clone()),
            action,
        },
        "design-reviewer",
        "design-session",
        NOW,
    )
}

fn assert_applicability(
    design: &legion_contracts::workflow_board::design::ProductDesignRevision,
    mobile: bool,
) -> TestResult {
    assert_eq!(design.structural_issues, [] as [String; 0]);
    let ux = design
        .content
        .areas
        .iter()
        .find(|area| area.area == legion_contracts::workflow_board::design::ProductDesignArea::Ux)
        .ok_or("UX")?;
    assert_eq!(
        ux.disposition,
        if mobile {
            ProductDesignDisposition::Required
        } else {
            ProductDesignDisposition::NotApplicable
        }
    );
    assert_eq!(
        design.content.artifacts[0].kind,
        if mobile {
            ProductDesignArtifactKind::Interaction
        } else {
            ProductDesignArtifactKind::Document
        }
    );
    assert_eq!(
        design.content.artifacts[0].requirement_ids,
        vec!["contract"]
    );

    if mobile {
        for state in ["offline", "write error", "Permission denial"] {
            assert!(design.content.artifacts[0].content.contains(state));
        }
    }
    Ok(())
}
