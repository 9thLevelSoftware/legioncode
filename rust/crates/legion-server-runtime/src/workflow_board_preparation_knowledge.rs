use std::collections::BTreeMap;
#[path = "workflow_board_preparation_wiki_scalars.rs"]
mod scalars;

pub(crate) fn is_wiki(path: &str) -> bool {
    path.to_ascii_lowercase().starts_with(".legion-cli/wiki/")
}
fn proof_key(path: &str) -> String {
    format!("\0reviewed-wiki:{path}")
}
pub(crate) fn reviewed(
    observed: &BTreeMap<String, Option<String>>,
    path: &str,
    digest: &str,
) -> bool {
    observed.get(&proof_key(path)).and_then(Option::as_deref) == Some(digest)
}
pub(crate) fn retain_prevalidated(
    observed: &mut BTreeMap<String, Option<String>>,
    path: &str,
    digest: &str,
) {
    observed.insert(proof_key(path), Some(digest.into()));
}
pub(crate) fn observations(captured: &[(String, Vec<u8>)]) -> BTreeMap<String, Option<String>> {
    let mut observed = BTreeMap::new();
    for (path, bytes) in captured {
        let digest = legion_workflows::sha256_prefixed(bytes);
        let current = observed
            .entry(path.clone())
            .or_insert_with(|| Some(digest.clone()));
        if current.as_ref() != Some(&digest) {
            *current = None;
            observed.remove(&proof_key(path));
        } else if is_wiki(path) && validate_reviewed(bytes).is_ok() {
            retain_prevalidated(&mut observed, path, &digest);
        }
    }
    observed
}
pub(crate) fn validate_reviewed(bytes: &[u8]) -> Result<(), String> {
    let raw = std::str::from_utf8(bytes).map_err(|_| "Wiki knowledge is not UTF8".to_owned())?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let (opening, after) = raw
        .split_once('\n')
        .ok_or("Wiki knowledge needs YAML frontmatter")?;
    if !fence(opening.strip_suffix('\r').unwrap_or(opening)) {
        return Err("Wiki knowledge opening fence is unsupported".into());
    }
    let mut offset = 0;
    for line in after.split_inclusive('\n') {
        let clean = line
            .strip_suffix('\n')
            .map_or(line, |line| line.strip_suffix('\r').unwrap_or(line));
        if fence(clean) {
            if offset > 64 * 1024 {
                return Err("Wiki knowledge metadata exceeds64KiB".into());
            }
            validate_subset(&after[..offset])?;
            let value =
                crate::workflow_board_cli_yaml::parse_yaml_str(&after[..offset], "wiki knowledge")?;
            return validate_metadata(&value);
        }
        offset += line.len();
    }
    Err("Wiki knowledge closing fence is unavailable".into())
}
fn validate_subset(header: &str) -> Result<(), String> {
    let mut keys = std::collections::BTreeSet::new();
    let mut sequence = false;
    let mut sequence_strings = false;
    for line in header.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(item) = line.strip_prefix("  - ") {
            scalars::validate_scalar(item, sequence_strings)?;
            let parsed = crate::workflow_board_cli_yaml_flow::parse_scalar_or_flow(
                item,
                1,
                "wiki knowledge",
            )?;
            if sequence
                && !item.trim().starts_with(['&', '*', '!', '|', '>'])
                && !parsed.is_object()
                && !parsed.is_array()
                && crate::workflow_board_cli_yaml_flow::find_mapping_colon(item).is_none()
            {
                continue;
            }
            return Err("Wiki knowledge YAML sequence shape is unsupported".into());
        }
        if line.starts_with(char::is_whitespace) {
            return Err("Wiki knowledge YAML indentation shape is unsupported".into());
        }
        let colon = crate::workflow_board_cli_yaml_flow::find_mapping_colon(line)
            .ok_or("Wiki knowledge YAML mapping shape is unsupported")?;
        scalars::validate_scalar(&line[..colon], true)?;
        let key =
            crate::workflow_board_cli_yaml_flow::unquote_key(&line[..colon], 1, "wiki knowledge")?;
        let value = crate::workflow_board_cli_yaml_flow::strip_unquoted_comment(&line[colon + 1..]);
        let known = matches!(
            key.as_str(),
            "schemaVersion" | "title" | "aliases" | "tags" | "trust" | "updated" | "source"
        );
        if !value.trim().is_empty() {
            scalars::validate_value(value, known)?;
        }
        if !keys.insert(key.clone()) || value.trim_start().starts_with(['&', '*', '!', '|', '>']) {
            return Err("Wiki knowledge YAML keys or value shape are unsupported".into());
        }
        if !value.trim().is_empty() {
            let parsed = crate::workflow_board_cli_yaml_flow::parse_scalar_or_flow(
                value,
                1,
                "wiki knowledge",
            )?;
            if parsed.is_object()
                || parsed.as_array().is_some_and(|items| {
                    items.iter().any(|item| item.is_object() || item.is_array())
                })
            {
                return Err("Wiki knowledge nested metadata shape is unsupported".into());
            }
        }
        sequence = value.trim().is_empty();
        sequence_strings = known;
    }
    Ok(())
}
fn fence(line: &str) -> bool {
    line.strip_prefix("---")
        .is_some_and(|rest| rest.bytes().all(|byte| matches!(byte, b' ' | b'\t')))
}
fn validate_metadata(value: &serde_json::Value) -> Result<(), String> {
    let string = |key: &str| value[key].as_str().is_some_and(|text| !text.is_empty());
    let title = value["title"].as_str().is_some_and(|text| {
        text.chars()
            .any(|c| !c.is_control() && !c.is_whitespace() && c != '\u{feff}')
    });
    let arrays = ["aliases", "tags"].iter().all(|key| {
        value.get(*key).is_none_or(|value| {
            value
                .as_array()
                .is_some_and(|items| items.iter().all(serde_json::Value::is_string))
        })
    });
    if value["schemaVersion"] != "legion-cli-wiki-page/v1"
        || !title
        || !arrays
        || !string("updated")
        || value.get("source").is_some_and(|_| !string("source"))
        || value["trust"] != "reviewed"
    {
        return Err("Wiki knowledge needs valid reviewed WikiPage provenance".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wiki_plain_scalars_follow_reference_yaml_core_types_and_syntax() {
        let base = "schemaVersion: legion-cli-wiki-page/v1\ntitle: Reviewed rules\ntrust: reviewed\nupdated: original-time\n";
        for scalar in [
            "True",
            "TRUE",
            "False",
            "FALSE",
            "Null",
            "NULL",
            "0x10",
            "0o10",
            "1e3",
            "1E+3",
            "-1e3",
            ".inf",
            "+.Inf",
            "-.INF",
            ".nan",
            ".NaN",
            ".NAN",
            "9223372036854775808",
            "-9223372036854775809",
            "1.0e309",
        ] {
            for header in [
                base.replace("updated: original-time", &format!("updated: {scalar}")),
                format!("{base}aliases: [{scalar}]\n"),
                format!("{base}tags:\n  - {scalar}\n"),
            ] {
                assert!(
                    validate_reviewed(format!("---\n{header}---\n").as_bytes()).is_err(),
                    "unquoted {scalar}"
                );
            }
            let quoted = base.replace("updated: original-time", &format!("updated: '{scalar}'"));
            assert!(
                validate_reviewed(format!("---\n{quoted}aliases: ['{scalar}']\n---\n").as_bytes())
                    .is_ok(),
                "quoted {scalar}"
            );
        }
        for scalar in [
            "0X10",
            "0O10",
            "0b10",
            "1_000",
            "1:20",
            "yes",
            "on",
            "2026-11-29",
            "-0x10",
            "+0o10",
        ] {
            let header = base.replace("updated: original-time", &format!("updated: {scalar}"));
            assert!(
                validate_reviewed(format!("---\n{header}---\n").as_bytes()).is_ok(),
                "source string {scalar}"
            );
        }
        for header in [
            base.replace("updated: original-time", "updated: date: now"),
            format!("{base}extra: @value\n"),
            format!("{base}extra: `value\n"),
            base.replace("updated: original-time", "updated: 'don't'"),
            base.replace("updated: original-time", "updated: 'a'b'"),
            format!("{base}extra: 'a'b'\n"),
            format!("{base}aliases: ['a'b']\n"),
        ] {
            assert!(
                validate_reviewed(format!("---\n{header}---\n").as_bytes()).is_err(),
                "invalid plain syntax"
            );
        }
        assert!(
            validate_reviewed(
                format!("---\n{base}extra: TRUE\nextraQuoted: '@value'\n---\n").as_bytes()
            )
            .is_ok()
        );
        let quoted = base.replace("updated: original-time", "updated: 'a''b'");
        assert!(validate_reviewed(format!("---\n{quoted}aliases: ['a''b', '&literal', '*literal', '!literal']\nextra: 'a''b'\n---\n").as_bytes()).is_ok());
    }
    #[test]
    fn wiki_metadata_preserves_reference_types_and_fences() {
        let valid = "schemaVersion: legion-cli-wiki-page/v1\ntitle: Reviewed rules\ntrust: reviewed\nupdated: original-time\n";
        for bytes in [
            format!("---\n{valid}---"),
            format!(
                "---\n{valid}extraFlag: true\nextraList: [one, two]\nextraLabel: 'kept opaque'\n---\n"
            ),
            format!("---\n{valid}aliases:\n  - first\n  - 'second'\n---\n"),
            format!(
                "\u{feff}--- \t\r\n{}---\t\r\n[[unfollowed]]",
                valid.replace('\n', "\r\n")
            ),
        ] {
            assert!(validate_reviewed(bytes.as_bytes()).is_ok());
        }
        for header in [
            valid.replace("trust: reviewed\n", ""),
            valid.replace("trust: reviewed", "trust: untrusted"),
            valid.replace("title: Reviewed rules", "title: '   '"),
            valid.replace("updated: original-time", "updated: 1"),
            format!("{valid}aliases: [1]\n"),
            format!("{valid}tags: nope\n"),
            format!("{valid}source: ''\n"),
            valid.replace(
                "schemaVersion: legion-cli-wiki-page/v1",
                "schemaVersion: wrong",
            ),
            format!("{valid}trust: reviewed\n"),
            format!("{valid}'trust': reviewed\n"),
            format!("{valid}extra: {{trust: untrusted, trust: reviewed}}\n"),
            format!("{valid}aliases: [&name first]\n"),
        ] {
            assert!(validate_reviewed(format!("---\n{header}---\n").as_bytes()).is_err());
        }
        for bytes in [
            format!(" ---\n{valid}---\n"),
            format!("---\n{valid} ---\n"),
            format!("---\n{valid}---\r"),
            format!("\u{feff}\u{feff}---\n{valid}---\n"),
        ] {
            assert!(validate_reviewed(bytes.as_bytes()).is_err());
        }
        assert!(validate_reviewed(b"\xff---\n").is_err());
    }
}
