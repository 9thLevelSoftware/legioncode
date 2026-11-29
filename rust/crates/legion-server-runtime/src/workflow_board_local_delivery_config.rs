use super::{
    Input, LocalDeliveryTarget, ProjectWorkflowBoardService, Result, denied, human,
    require_target_scope,
};
use crate::workflow_board_component_assurance::factory;
use legion_contracts::workflow_board::release::WorkflowBoardLocalDeliveryResult as Response;
use serde::Deserialize;
use std::path::PathBuf;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    schema_version: u32,
    project_id: String,
    target_root: PathBuf,
    artifact_path: PathBuf,
}
fn read_config(service: &ProjectWorkflowBoardService) -> Result<Option<Config>> {
    let Some(path) = service.local_delivery_config_path() else {
        return Ok(None);
    };
    if !path.is_absolute() {
        return Err(denied(
            "Operator local target config must use an absolute host path",
        ));
    }
    let root = factory::physical_root(
        path.parent()
            .ok_or_else(|| denied("Operator config directory unavailable"))?,
    )
    .map_err(denied)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| denied("Operator config filename unavailable"))?;
    let packet = factory::capture_regular_file(&root, name, 16384).map_err(denied)?;
    let config: Config = serde_json::from_slice(&packet.bytes)
        .map_err(|_| denied("Operator local target configuration is malformed"))?;
    if config.schema_version != 1
        || !config.target_root.is_absolute()
        || !config.artifact_path.is_absolute()
    {
        return Err(denied(
            "Operator local target requires schema1 and absolute host paths",
        ));
    }
    Ok(Some(config))
}
fn configured(
    service: &ProjectWorkflowBoardService,
    input: &Input,
    run: bool,
) -> Result<LocalDeliveryTarget> {
    let config = read_config(service)?.ok_or_else(|| {
        denied("This environment has no operator-configured local delivery target")
    })?;
    if config.project_id != input.project_id.as_str() {
        return Err(denied(
            "Operator local target is not configured for this exact project",
        ));
    }
    if run {
        LocalDeliveryTarget::open(&config.target_root, &config.artifact_path)
    } else {
        LocalDeliveryTarget::query_only(&config.target_root)
    }
    .map_err(denied)
}

impl ProjectWorkflowBoardService {
    pub fn get_local_delivery_target(
        &self,
        project: &legion_contracts::ids::ProjectId,
    ) -> Result<
        Option<
            legion_contracts::workflow_board::release::WorkflowBoardLocalDeliveryTargetDescriptor,
        >,
    > {
        let Some(config) = read_config(self)? else {
            return Ok(None);
        };
        if config.project_id != project.as_str() {
            return Ok(None);
        }
        let target = LocalDeliveryTarget::query_only(&config.target_root).map_err(denied)?;
        require_target_scope(self, project, &target)?;
        Ok(Some(
            legion_contracts::workflow_board::release::WorkflowBoardLocalDeliveryTargetDescriptor {
                operation: target.operation(),
                procedure: target.procedure().into(),
            },
        ))
    }
    pub fn run_configured_local_delivery(
        &self,
        actor: &str,
        session: &str,
        input: &Input,
    ) -> Result<Response> {
        human(self, actor, session)?;
        let target = configured(self, input, true)?;
        self.begin_local_delivery(actor, session, input, &target)?
            .perform(self, actor, session)?;
        let (observation, release) =
            self.reconcile_local_delivery(actor, session, input, &target)?;
        Ok(Response {
            observation,
            release,
        })
    }
    pub fn reconcile_configured_local_delivery(
        &self,
        actor: &str,
        session: &str,
        input: &Input,
    ) -> Result<Response> {
        human(self, actor, session)?;
        let target = configured(self, input, false)?;
        let (observation, release) =
            self.reconcile_local_delivery(actor, session, input, &target)?;
        Ok(Response {
            observation,
            release,
        })
    }
}
