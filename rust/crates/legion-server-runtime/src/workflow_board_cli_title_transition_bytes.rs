use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker,
    WorkflowBoardCliTitleReconciliationReceipt as Receipt,
};
use legion_workflows::sha256_prefixed as hash;
pub(super) struct CapturedProof {
    pub(super) spec_digest: Option<String>,
    pub(super) source_digest: Option<String>,
    pub(super) part_count: usize,
    pub(super) synthetic_count: usize,
    pub(super) blockers: Vec<Blocker>,
}
fn blocker(code: &str, message: &str) -> Blocker {
    Blocker {
        field: "sourceCapture".into(),
        code: code.into(),
        message: message.into(),
    }
}
pub(super) fn observe(
    parts: &[(String, Vec<u8>)],
    receipt: &Receipt,
    original_spec: &str,
) -> CapturedProof {
    let mut result = CapturedProof {
        spec_digest: None,
        source_digest: None,
        part_count: parts.len(),
        synthetic_count: parts
            .iter()
            .filter(|(path, _)| {
                path.starts_with("preparation-observation:")
                    || path.ends_with("/.import-spec-manifest")
            })
            .count(),
        blockers: vec![],
    };
    if parts.len() > 4096
        || parts
            .iter()
            .map(|(_, bytes)| bytes.len())
            .try_fold(0usize, usize::checked_add)
            .is_none_or(|bytes| bytes > 32 * 1024 * 1024)
    {
        result.blockers.push(blocker(
            "captureProofLimit",
            "Captured source exceeds the bounded read-only title proof limit",
        ));
        return result;
    }
    if parts.iter().any(|(path, bytes)| {
        path.starts_with("preparation-observation:")
            && !bytes
                .strip_prefix(b"Ok(\"")
                .and_then(|value| value.strip_suffix(b"\")"))
                .is_some_and(|value| {
                    value.len() == 64
                        && value
                            .iter()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
                })
    }) {
        result.blockers.push(blocker("sourceObservationUnavailable", "An unavailable or unsupported preparation observation cannot establish complete source bytes"));
    }
    let subject = &receipt.subject;
    let Some((_, bytes)) = parts
        .iter()
        .find(|(path, _)| path == &subject.source_spec_path)
    else {
        result.blockers.push(blocker(
            "selectedSpecBytesUnavailable",
            "Exact selected Spec bytes are unavailable",
        ));
        return result;
    };
    let original = match reconstruct(bytes, &subject.original_title, &subject.proposed_title) {
        Ok(value) => value,
        Err(code) => {
            result.blockers.push(blocker(code,"Only one unambiguous plain single-line top-level title scalar can be reconstructed; no bytes were changed"));
            return result;
        }
    };
    let digest = hash(&original);
    result.spec_digest = Some(digest.clone());
    if digest != original_spec {
        result.blockers.push(blocker(
            "otherSpecBytesChanged",
            "Reconstructing only the title does not reproduce the original exact Spec file",
        ));
    }
    let source = crate::workflow_board_cli_scan::captured_source_digest(
        parts,
        Some((&subject.source_spec_path, &original)),
    );
    result.source_digest = Some(source.clone());
    if source != subject.imported_source_digest {
        let key = subject
            .source_spec_path
            .split('/')
            .map(|part| part.trim_end_matches(['.', ' ']).to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("/");
        let derived = parts
            .iter()
            .any(|(path, _)| path == &format!("preparation-observation:{key}"));
        result.blockers.push(if derived {blocker("derivedObservationChanged","The title file has a derived preparation observation; replacing only its raw title does not reconstruct the original complete capture")}
            else {blocker("aggregateCaptureMismatch","The original aggregate capture, including synthetic source inventory and observations, was not reconstructed")});
    }
    result
}
fn plain(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.trim() == value
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" ._/-".contains(&byte))
}
fn content(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

pub(super) fn reconstruct(
    bytes: &[u8],
    original: &str,
    proposed: &str,
) -> Result<Vec<u8>, &'static str> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("titleFileProofLimit");
    }
    if !plain(original) || !plain(proposed) || original == proposed {
        return Err("titleScalarEncodingUnsupported");
    }
    let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
    let first = lines.next().ok_or("titleScalarEncodingUnsupported")?;
    if content(first) != b"---" {
        return Err("titleScalarEncodingUnsupported");
    }
    let mut offset = first.len();
    let mut range = None;
    let mut closed = false;
    for line in lines {
        let value = content(line);
        if value == b"---" {
            closed = true;
            break;
        }
        let at_root = !value.first().is_some_and(u8::is_ascii_whitespace);
        if at_root
            && (value.starts_with(b"\"")
                || value.starts_with(b"'")
                || value.starts_with(b"?")
                || value.starts_with(b"<<:"))
        {
            return Err("titleScalarEncodingUnsupported");
        }
        if at_root
            && value
                .split(|byte| *byte == b':')
                .next()
                .is_some_and(|key| key.trim_ascii() == b"title")
        {
            if range.is_some() || value.strip_prefix(b"title: ") != Some(proposed.as_bytes()) {
                return Err("titleScalarEncodingUnsupported");
            }
            range = Some((offset + 7, offset + value.len()));
        }
        offset += line.len();
    }
    let (start, end) = range
        .filter(|_| closed)
        .ok_or("titleScalarEncodingUnsupported")?;
    let mut old = Vec::with_capacity(bytes.len() + original.len());
    old.extend_from_slice(&bytes[..start]);
    old.extend_from_slice(original.as_bytes());
    old.extend_from_slice(&bytes[end..]);
    Ok(old)
}
#[cfg(test)]
mod tests {
    use super::reconstruct;
    #[test]
    fn title_scalar_preserves_all_other_bytes_and_refuses_ambiguous_encodings() {
        for eol in ["\n", "\r\n"] {
            let current = format!(
                "---{eol}id: source{eol}title: Revised title{eol}---{eol}Body bytes.  {eol}"
            );
            let expected = current.replace("title: Revised title", "title: Original title");
            assert_eq!(
                reconstruct(current.as_bytes(), "Original title", "Revised title"),
                Ok(expected.into_bytes())
            );
        }
        for current in [
            "---\ntitle: \"Revised title\"\n---\n",
            "---\ntitle: Revised title # comment\n---\n",
            "---\ntitle: Revised title\ntitle: Revised title\n---\n",
            "---\ntitle: Revised title\n\"title\": Revised title\n---\n",
            "---\ntitle: |\n  Revised title\n---\n",
            "---\ntitle: Revised title\n",
        ] {
            assert_eq!(
                reconstruct(current.as_bytes(), "Original title", "Revised title"),
                Err("titleScalarEncodingUnsupported")
            );
        }
    }
    #[test]
    fn unavailable_observations_never_prove_complete_title_transition() {
        let path = ".legion-cli/specs/source/SPEC.md";
        let current = b"---\ntitle: Revised title\n---\nBody\n".to_vec();
        let original = b"---\ntitle: Original title\n---\nBody\n";
        let parts = vec![
            (path.to_owned(), current),
            (
                "preparation-observation:missing".into(),
                b"Err(\"unavailable\")".to_vec(),
            ),
        ];
        let original_digest =
            crate::workflow_board_cli_scan::captured_source_digest(&parts, Some((path, original)));
        let receipt:legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt=serde_json::from_value(serde_json::json!({"commandId":"test-title","revision":2,"specDigest":"native","acceptedBy":"human","acceptedAt":"2026-11-29T00:00:00Z",
            "subject":{"schemaVersion":1,"projectId":"project","cardId":"card","expectedRevision":1,"expectedSpecDigest":"old","importedSourceDigest":original_digest,"currentSourceDigest":"current","sourceSpecId":"source","sourceSpecPath":path,"sourceSpecDigest":"file","originalTitle":"Original title","currentNativeTitle":"Original title","proposedTitle":"Revised title","subjectDigest":"subject"}})).expect("pure observation fixture");
        let proof = super::observe(
            &parts,
            &receipt,
            &legion_workflows::sha256_prefixed(original),
        );
        assert_eq!(
            proof.source_digest.as_deref(),
            Some(receipt.subject.imported_source_digest.as_str())
        );
        assert!(
            proof
                .blockers
                .iter()
                .any(|blocker| blocker.code == "sourceObservationUnavailable")
        );
    }
}
