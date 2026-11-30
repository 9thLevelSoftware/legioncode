use std::{fs, path::Path};

pub fn prepare_native_supported_cli_task_fixture(
    cli: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    // Successful native-import fixtures omit the CLI-only Git-content obligation; raw source refusal is tested separately.
    for entry in fs::read_dir(cli.join("tasks"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "md") {
            let source = fs::read_to_string(&path)?;
            fs::write(path, source.replace("    - .git/**\n", ""))?;
        }
    }
    Ok(())
}
