#![forbid(unsafe_code)]
//! `hermes-workflows` YAML importer, validator, and runnable [`WorkflowDefinition`] compiler.

use std::path::{Component, Path};
use std::sync::Arc;

use legion_contracts::ids::ProjectId;
use legion_contracts::workbench::{
    HermesYamlImportInput, HermesYamlImportResult, HermesYamlNodeSummary,
    is_valid_workbench_relative_path,
};

use crate::definitions::WorkflowDefinitionsManager;
use crate::engine::WorkflowDefinition;
use crate::hermes_yaml_ast::lower_hermes_yaml;
use crate::hermes_yaml_exec::HermesYamlDriver;
use crate::hermes_yaml_parser::parse_yaml_value;
use crate::types::{WorkflowDefinitionProblem, WorkflowError};

/// Compiled `hermes-workflows` YAML output pairing a runnable [`WorkflowDefinition`] with summary metadata.
#[derive(Clone)]
pub struct CompiledHermesWorkflow {
    /// Runnable workflow definition ready for registration in [`WorkflowEngine`](crate::engine::WorkflowEngine).
    pub definition: WorkflowDefinition,
    /// Resolved workflow registration name.
    pub workflow_name: String,
    /// Resolved positive workflow version (`>= 1`).
    pub version: u64,
    /// Total count of DAG nodes.
    pub node_count: usize,
    /// Ordered node summaries matching `@legioncode/contracts`.
    pub nodes: Vec<HermesYamlNodeSummary>,
    /// Human-readable trigger descriptions.
    pub triggers: Vec<String>,
    /// Node IDs configured with `goal_mode: true`.
    pub goal_mode_nodes: Vec<String>,
    /// Non-fatal compatibility warnings.
    pub warnings: Vec<String>,
}

impl CompiledHermesWorkflow {
    /// Converts compiled metadata into a wire-ready [`HermesYamlImportResult`] alongside its [`WorkflowDefinition`].
    #[must_use]
    pub fn into_import_result(
        self,
        project_id: ProjectId,
        file_name: String,
        saved: bool,
    ) -> (WorkflowDefinition, HermesYamlImportResult) {
        let result = HermesYamlImportResult {
            project_id,
            file_name,
            workflow_name: self.workflow_name,
            version: self.version,
            triggers: self.triggers,
            nodes: self.nodes,
            saved,
            warnings: self.warnings,
        };
        (self.definition, result)
    }
}

/// Parses, validates, and compiles raw `hermes-workflows` YAML source into a [`CompiledHermesWorkflow`].
pub fn compile_hermes_yaml(
    yaml_source: &str,
) -> Result<CompiledHermesWorkflow, WorkflowDefinitionProblem> {
    compile_hermes_yaml_named(yaml_source, None)
}

/// Same as [`compile_hermes_yaml`], attaching `file_name` to any returned [`WorkflowDefinitionProblem`].
pub fn compile_hermes_yaml_named(
    yaml_source: &str,
    file_name: Option<&str>,
) -> Result<CompiledHermesWorkflow, WorkflowDefinitionProblem> {
    let doc = parse_yaml_value(yaml_source).map_err(|err| WorkflowDefinitionProblem {
        message: err.message,
        file: file_name.map(str::to_owned),
        line: i64::try_from(err.line).ok(),
    })?;
    let ir = lower_hermes_yaml(&doc).map_err(|message| WorkflowDefinitionProblem {
        message,
        file: file_name.map(str::to_owned),
        line: None,
    })?;
    let version_i64 = i64::try_from(ir.version).map_err(|_| WorkflowDefinitionProblem {
        message: format!("Workflow version `{}` exceeds i64::MAX.", ir.version),
        file: file_name.map(str::to_owned),
        line: None,
    })?;
    let workflow_name = ir.workflow_name.clone();
    let version = ir.version;
    let node_count = ir.nodes.len();
    let nodes = ir.node_summaries.clone();
    let triggers = ir.trigger_summaries.clone();
    let goal_mode_nodes = ir.goal_mode_nodes.clone();
    let warnings = ir.warnings.clone();
    let payload_schema = ir.payload_schema.clone();
    let returns_schema = ir.returns_schema.clone();
    let trigger_defs = ir.triggers.clone();
    let driver = Arc::new(HermesYamlDriver { ir: Arc::new(ir) });

    let definition = WorkflowDefinition {
        name: workflow_name.clone(),
        version: version_i64,
        payload_schema,
        returns_schema,
        resume_after_ms: vec![300_000, 1_200_000],
        triggers: trigger_defs,
        has_on_end: false,
        driver,
    };

    Ok(CompiledHermesWorkflow {
        definition,
        workflow_name,
        version,
        node_count,
        nodes,
        triggers,
        goal_mode_nodes,
        warnings,
    })
}

/// Validates and imports a `hermes-workflows` YAML document (`workbench.importHermesYaml`),
/// optionally writing to a confined `workspace_root` relative path and hot-loading into `manager`.
pub fn import_hermes_yaml(
    input: &HermesYamlImportInput,
    workspace_root: Option<&Path>,
    manager: Option<&WorkflowDefinitionsManager>,
) -> Result<HermesYamlImportResult, WorkflowError> {
    if !is_valid_workbench_relative_path(&input.file_name) {
        return Err(WorkflowError::Input {
            problem: format!("Unsafe relative workflow path `{}`.", input.file_name),
        });
    }
    let compiled =
        compile_hermes_yaml_named(&input.yaml_source, Some(&input.file_name)).map_err(|prob| {
            WorkflowError::Input {
                problem: prob.message,
            }
        })?;

    let dry_run = input.dry_run.unwrap_or(false);
    let mut saved = false;
    if !dry_run {
        if let Some(root) = workspace_root {
            write_confined_yaml_file(root, &input.file_name, &input.yaml_source)?;
            saved = true;
        }
        if let Some(mgr) = manager {
            let flat_name = sanitize_manager_yaml_filename(&input.file_name);
            let res = mgr.save(&flat_name, &input.yaml_source)?;
            if let Some(prob) = res.problems.first() {
                return Err(WorkflowError::Input {
                    problem: prob.message.clone(),
                });
            }
            saved = true;
        }
    }
    let (_def, mut result) =
        compiled.into_import_result(input.project_id.clone(), input.file_name.clone(), saved);
    if dry_run {
        result.saved = false;
    }
    Ok(result)
}

fn sanitize_manager_yaml_filename(rel_path: &str) -> String {
    let base = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let has_yaml_ext = Path::new(&cleaned)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"));
    let with_ext = if has_yaml_ext {
        cleaned
    } else {
        format!("{cleaned}.yaml")
    };
    if with_ext
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        with_ext
    } else {
        format!("wf_{with_ext}")
    }
}

fn write_confined_yaml_file(
    workspace_root: &Path,
    rel_path: &str,
    yaml_source: &str,
) -> Result<(), WorkflowError> {
    let mut target = workspace_root.to_path_buf();
    for comp in Path::new(rel_path).components() {
        match comp {
            Component::Normal(seg) => {
                target.push(seg);
                if target.exists()
                    && std::fs::symlink_metadata(&target)
                        .map_err(|e| WorkflowError::Storage {
                            message: format!("Cannot inspect {}: {e}", target.display()),
                        })?
                        .file_type()
                        .is_symlink()
                {
                    return Err(WorkflowError::Input {
                        problem: format!("Refusing to traverse symlink at `{rel_path}`."),
                    });
                }
            }
            _ => {
                return Err(WorkflowError::Input {
                    problem: format!("Invalid path component in `{rel_path}`."),
                });
            }
        }
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| WorkflowError::Storage {
            message: format!("Cannot create parent folder {}: {e}", parent.display()),
        })?;
    }
    std::fs::write(&target, yaml_source).map_err(|e| WorkflowError::Storage {
        message: format!("Cannot write YAML workflow {}: {e}", target.display()),
    })
}
