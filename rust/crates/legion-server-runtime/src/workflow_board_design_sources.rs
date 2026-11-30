use legion_contracts::{
    ids::{ProjectId, WorkflowCardId},
    workflow_board::{
        design::{ProductDesignContent, ProductDesignSourceInput},
        is_valid_input_path,
        product::{ProductTargetErrorCode, ProductTargetRequestError},
    },
};
use legion_persistence::product_target_repo::ProductTargetError as Error;
use rusqlite::Connection;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(super) fn workspace_root(
    conn: &Connection,
    project: &ProjectId,
) -> Result<PathBuf, ProductTargetRequestError> {
    super::super::product::require_project(conn, project)?;
    conn.query_row("SELECT workspace_root FROM projection_projects WHERE project_id = ?1 AND deleted_at IS NULL", [project.as_str()], |row| row.get::<_, String>(0))
        .map(PathBuf::from).map_err(|_| super::super::product::internal_error())
}

pub(super) fn card_workspace_root(
    conn: &Connection,
    project: &ProjectId,
    card_id: &WorkflowCardId,
) -> Result<PathBuf, ProductTargetRequestError> {
    super::super::product::require_project(conn, project)?;
    let unavailable = || {
        ProductTargetRequestError::new(
            ProductTargetErrorCode::InvalidInput,
            "Preparation source inspection requires a card in the selected project.",
        )
    };
    let card = legion_persistence::workflow_board_repo::get_card_detail(conn, card_id.as_str())
        .map_err(|_| unavailable())?
        .card;
    if card.project_id != project.as_str() {
        return Err(unavailable());
    }
    crate::workflow_board_fs::resolve_card_workspace_root(conn, &card).map_err(|_| unavailable())
}

pub(super) fn inspect_preparation(
    root: &Path,
    paths: &[String],
) -> Result<Vec<ProductDesignSourceInput>, Error> {
    if paths.is_empty() || paths.len() > 20 {
        return Err(Error::InvalidInput(
            "Inspect 1–20 distinct preparation source paths".to_owned(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut remaining = 8 * 1024 * 1024;
    paths
        .iter()
        .map(|path| {
            if !crate::workflow_board_cli_preparation::safe_path(path) || !seen.insert(path) {
                return Err(Error::InvalidInput(format!(
                    "Invalid or duplicate preparation source path `{path}`"
                )));
            }
            let digest = crate::workflow_board_cli_preparation::read_observed(
                root,
                path,
                &mut remaining,
                &mut Vec::new(),
            )
            .map_err(|error| {
                Error::InvalidInput(format!(
                    "Preparation source `{path}` could not be inspected: {error}"
                ))
            })?;
            Ok(ProductDesignSourceInput {
                path: path.clone(),
                digest: format!("sha256:{digest}"),
            })
        })
        .collect()
}

fn capture(root: &Path, path: &str, bytes: &mut usize) -> Result<ProductDesignSourceInput, Error> {
    if path.trim() != path || !is_valid_input_path(path) {
        return Err(Error::InvalidInput(format!(
            "Invalid workspace-relative design source path `{path}`"
        )));
    }
    let (content, digest) = crate::workflow_board_fs::read_confined_input_file(root, path)
        .map_err(|error| {
            Error::InvalidInput(format!(
                "Design source `{path}` could not be inspected: {error}"
            ))
        })?;
    *bytes += content.len();
    if *bytes > 2 * 1024 * 1024 {
        return Err(Error::InvalidInput(
            "Design source inputs exceed the 2 MiB aggregate capture budget".to_owned(),
        ));
    }
    Ok(ProductDesignSourceInput {
        path: path.to_owned(),
        digest,
    })
}

pub(super) fn inspect(
    root: &Path,
    paths: &[String],
) -> Result<Vec<ProductDesignSourceInput>, Error> {
    if paths.is_empty() || paths.len() > 20 {
        return Err(Error::InvalidInput(
            "Inspect 1–20 distinct design source paths".to_owned(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut bytes = 0;
    paths
        .iter()
        .map(|path| {
            if !seen.insert(path) {
                return Err(Error::InvalidInput(format!(
                    "Duplicate design source path `{path}`"
                )));
            }
            capture(root, path, &mut bytes)
        })
        .collect()
}

pub(super) fn verify(root: &Path, content: &ProductDesignContent) -> Result<(), Error> {
    let mut captured = BTreeMap::new();
    let mut bytes = 0;
    for source in content
        .artifacts
        .iter()
        .flat_map(|artifact| &artifact.source_inputs)
    {
        if !captured.contains_key(&source.path) {
            if captured.len() == 100 {
                return Err(Error::InvalidInput(
                    "At most 100 distinct design source inputs".to_owned(),
                ));
            }
            captured.insert(
                source.path.clone(),
                capture(root, &source.path, &mut bytes)?.digest,
            );
        }
        if captured.get(&source.path) != Some(&source.digest) {
            return Err(Error::InvalidInput(format!(
                "Design source `{}` changed. Inspect the current source and explicitly save and review a revised design binding.",
                source.path
            )));
        }
    }
    Ok(())
}
