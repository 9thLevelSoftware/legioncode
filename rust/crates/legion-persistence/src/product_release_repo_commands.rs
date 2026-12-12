use super::{
    BTreeSet, Connection, Error, OptionalExtension, ProductReleaseAction, ProductReleaseCandidate,
    ProductReleaseCommandInput, ProductReleaseObservation, ProductReleaseObservationInput,
    ProductReleaseObservationKind, ProductReleaseObservationResult, ProductReleasePhase,
    ProductReleaseSnapshot, ReleaseApplyRoute, Result, Uuid, WriteTx, access, baseline, delivery,
    digest, exceptions, get_accepted_product_baseline, get_release_revision, git_integration,
    invalid, managed_delivery_required, native_check, ongoing, params, read, receipt_current, text,
    validate_content,
};

pub fn apply_release_command(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_collected(conn, input, actor, session, now, None)
}

pub fn replay_release_command(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
) -> Result<Option<ProductReleaseSnapshot>> {
    let request = digest(&(input, actor, session))?;
    let row=conn.query_row("SELECT request_digest,response_json FROM product_release_command_receipts WHERE project_id=?1 AND command_id=?2",params![input.project_id.as_str(),input.command_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
    row.map(|(prior, response)| {
        if prior != request {
            return Err(Error::CommandConflict {
                command_id: input.command_id.clone(),
            });
        }
        Ok(serde_json::from_str(&response)?)
    })
    .transpose()
}

pub fn apply_release_command_collected(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    git_proof: Option<
        &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
    >,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_collected_guarded(
        conn,
        input,
        actor,
        session,
        now,
        git_proof,
        &|_| Ok(()),
    )
}

pub fn apply_release_command_collected_guarded(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    git_proof: Option<
        &legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof,
    >,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    apply_release_command_route(
        conn,
        input,
        actor,
        session,
        now,
        ReleaseApplyRoute {
            git_proof,
            native_local: false,
        },
        guard,
    )
}

pub fn apply_local_target_command_guarded(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    if !matches!(
        input.action,
        ProductReleaseAction::StartDelivery { .. }
            | ProductReleaseAction::RecordDeliveryOutcome { .. }
    ) {
        return Err(invalid(
            "Native local target route only starts or reconciles its exact operation",
        ));
    }
    apply_release_command_route(
        conn,
        input,
        actor,
        session,
        now,
        ReleaseApplyRoute {
            git_proof: None,
            native_local: true,
        },
        guard,
    )
}

pub(super) fn apply_release_command_route(
    conn: &Connection,
    input: &ProductReleaseCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    route: ReleaseApplyRoute<'_>,
    guard: &dyn Fn(&Connection) -> Result<()>,
) -> Result<ProductReleaseSnapshot> {
    let git_proof = route.git_proof;
    for s in [&input.command_id, actor, session, now] {
        text(s)?;
    }
    let request = digest(&(input, actor, session))?;
    let project = input.project_id.as_str();
    let tx = WriteTx::begin(conn)?;
    if let Some(replayed) = replay_release_command(conn, input, actor, session)? {
        return Ok(replayed);
    }
    guard(conn)?;
    let revision = get_release_revision(conn, project)?;
    if revision != input.expected_revision {
        return Err(Error::RevisionConflict {
            expected_revision: input.expected_revision,
            actual_revision: revision,
        });
    }
    let baseline = baseline(conn, project)?;
    if baseline != input.expected_baseline_id {
        return Err(Error::BaselineConflict {
            expected_baseline_id: input.expected_baseline_id.clone(),
            actual_baseline_id: baseline,
        });
    }
    let baseline_id = baseline.ok_or_else(|| invalid("accepted product baseline required"))?;
    git_integration::validate_collected(conn, input, git_proof)?;
    match &input.action {
        ProductReleaseAction::CreateCandidate { content } => {
            let target = get_accepted_product_baseline(conn, project, &baseline_id)?
                .ok_or_else(|| invalid("accepted baseline unavailable"))?;
            validate_content(conn, project, content, &target.target)?;
            delivery::supersede(conn, project)?;
            let id = format!("release-{}", Uuid::new_v4().simple());
            let digest_value = digest(&(&baseline_id, &target.digest, content))?;
            conn.execute("INSERT INTO product_release_candidates(project_id,candidate_id,digest,baseline_id,baseline_digest,content_json,approved_by,approved_at,managed_delivery_required) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1)",params![project,id,digest_value,baseline_id,target.digest,serde_json::to_string(content)?,actor,now])?;
            conn.execute("INSERT INTO product_release_state(project_id,revision,current_candidate_id) VALUES(?1,?2,?3) ON CONFLICT(project_id) DO UPDATE SET revision=excluded.revision,current_candidate_id=excluded.current_candidate_id",params![project,revision+1,id])?;
        }
        ProductReleaseAction::RecordObservation {
            candidate_id,
            candidate_digest,
            observation,
        } => {
            let snapshot = read(conn, project)?;
            let candidate = snapshot
                .current_candidate
                .ok_or_else(|| invalid("no current candidate"))?;
            if candidate.candidate_id != *candidate_id
                || candidate.digest != *candidate_digest
                || !candidate.baseline_current
            {
                return Err(invalid("candidate identity or baseline is stale"));
            }
            if observation.kind == ProductReleaseObservationKind::Integration {
                for receipt in &candidate.content.accepted_change_receipt_ids {
                    if !receipt_current(conn, project, receipt)? {
                        return Err(invalid(
                            "integration requires current accepted change receipts",
                        ));
                    }
                }
            }
            if observation.kind == ProductReleaseObservationKind::Delivery
                && managed_delivery_required(conn, project, candidate_id)?
            {
                return Err(invalid(
                    "this candidate requires an authorized managed manual delivery operation",
                ));
            }
            native_check::validate_observation(conn, project, &candidate, observation)?;
            validate_observation(&candidate, observation)?;
            ongoing::validate_observation(conn, project, &candidate, observation, now)?;
            let record = ProductReleaseObservation {
                git_integration_proof: git_proof.cloned(),
                observation_id: format!("observation-{}", Uuid::new_v4().simple()),
                input: observation.clone(),
                observed_by: actor.into(),
                observed_at: now.into(),
            };
            conn.execute("INSERT INTO product_release_observations(project_id,candidate_id,sequence,observation_json) VALUES(?1,?2,?3,?4)",params![project,candidate_id,revision+1,serde_json::to_string(&record)?])?;
            conn.execute(
                "UPDATE product_release_state SET revision=revision+1 WHERE project_id=?1",
                [project],
            )?;
        }
        action @ (ProductReleaseAction::AuthorizeException { .. }
        | ProductReleaseAction::RevokeException { .. }) => {
            exceptions::apply(conn, project, action, actor, session, now, revision)?;
        }
        action => {
            delivery::require_local_route(conn, project, action, route.native_local)?;
            delivery::apply(conn, project, action, actor, session, now, revision)?;
        }
    }
    let result = read(conn, project)?;
    conn.execute("INSERT INTO product_release_command_receipts(project_id,command_id,request_digest,response_json) VALUES(?1,?2,?3,?4)",params![project,input.command_id,request,serde_json::to_string(&result)?])?;
    tx.commit()?;
    Ok(result)
}

pub(super) fn validate_observation(
    candidate: &ProductReleaseCandidate,
    o: &ProductReleaseObservationInput,
) -> Result<()> {
    if o.kind != ProductReleaseObservationKind::Verification
        && matches!(
            o.result,
            ProductReleaseObservationResult::Error | ProductReleaseObservationResult::Inconclusive
        )
    {
        return Err(invalid(
            "procedure error and inconclusive are verification-only results",
        ));
    }
    if candidate.observations.len() >= 100 {
        return Err(invalid(
            "candidate observation limit reached; create a new candidate",
        ));
    }
    for s in [
        &o.artifact_identity,
        &o.source_identity,
        &o.destination,
        &o.procedure,
        &o.observation_summary,
        &o.limitations,
    ] {
        text(s)?;
    }
    if serde_json::to_vec(o)?.len() > 16_384 {
        return Err(invalid("observation exceeds bound"));
    }
    if o.artifact_identity != candidate.content.artifact_identity
        || o.source_identity != candidate.content.source_identity
        || o.destination != candidate.content.destination
    {
        return Err(invalid(
            "observed artifact/source/destination differs from candidate",
        ));
    }
    if o.kind != ProductReleaseObservationKind::Integration && !o.integrated_receipt_ids.is_empty()
    {
        return Err(invalid(
            "only integration observations declare included receipts",
        ));
    }
    match o.kind {
        ProductReleaseObservationKind::AccessValidation => {
            access::validate_observation(candidate, o)?;
        }
        ProductReleaseObservationKind::Integration => {
            if o.criterion_id.is_some() {
                return Err(invalid(
                    "integration observation cannot satisfy a criterion",
                ));
            }
            let actual: BTreeSet<_> = o.integrated_receipt_ids.iter().collect();
            let expected: BTreeSet<_> = candidate
                .content
                .accepted_change_receipt_ids
                .iter()
                .collect();
            if actual.len() != o.integrated_receipt_ids.len() || actual != expected {
                return Err(invalid(
                    "integration must observe the exact candidate receipt set",
                ));
            }
        }
        ProductReleaseObservationKind::Delivery => {
            if o.criterion_id.is_some() {
                return Err(invalid("delivery fact cannot satisfy a criterion"));
            }
        }
        ProductReleaseObservationKind::Verification => {
            let criterion = candidate
                .content
                .criteria
                .iter()
                .find(|x| Some(&x.id) == o.criterion_id.as_ref())
                .ok_or_else(|| invalid("unknown criterion"))?;
            if o.procedure != criterion.procedure {
                return Err(invalid(
                    "verification procedure differs from the approved criterion",
                ));
            }
            if criterion.access_setup.is_some() && !access::validated(candidate, criterion) {
                return Err(invalid(
                    "verification requires a real passing access validation",
                ));
            }
            if criterion.phase == ProductReleasePhase::PostDelivery && !candidate.delivery_observed
            {
                return Err(invalid(
                    "post-delivery verification requires observed delivery",
                ));
            }
        }
    }
    Ok(())
}
