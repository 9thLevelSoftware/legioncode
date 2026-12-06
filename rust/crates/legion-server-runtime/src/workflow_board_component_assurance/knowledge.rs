use super::{ComponentInput, KnowledgeObservation, codec};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub(super) fn project(
    input: &ComponentInput,
) -> Result<(Vec<Value>, Vec<KnowledgeObservation>), String> {
    let Some(unit) = &input.knowledge else {
        return Ok((vec![], vec![]));
    };
    let file = input
        .files
        .iter()
        .find(|file| file.path == unit.source.path)
        .ok_or("Knowledge source must be an exact supplied raw file")?;
    let (encoding, content) = match std::str::from_utf8(&file.bytes) {
        Ok(text) => ("utf8", text.to_owned()),
        Err(_) => ("base64", STANDARD.encode(&file.bytes)),
    };
    let projection = std::collections::BTreeMap::from([
        ("content", content),
        ("encoding", encoding.into()),
        ("format", "legion-knowledge-bytes/v1".into()),
    ]);
    let canonical =
        serde_json::to_vec(&projection).map_err(|_| "Knowledge projection encoding failed")?;
    let mut material = b"legion-knowledge-projection/v1\0".to_vec();
    material.extend(canonical);
    let digest = codec::hash(&material);
    let observed = KnowledgeObservation {
        unit_id: unit.id.clone(),
        path: file.path.clone(),
        mode: file.mode.clone(),
        observed_file_digest: codec::hash(&file.bytes),
        syntax_digest: digest.clone(),
        projection_format: "legion-knowledge-bytes/v1".into(),
        parser_version: None,
    };
    Ok((
        vec![
            json!({"unitId":unit.id,"path":file.path,"syntaxDigest":digest,"syntaxProjection":projection}),
        ],
        vec![observed],
    ))
}
