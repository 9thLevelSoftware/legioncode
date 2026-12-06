pub(super) fn validate_value(raw: &str, strings: bool) -> Result<(), String> {
    let raw = crate::workflow_board_cli_yaml_flow::strip_unquoted_comment(raw).trim();
    if let Some(inner) = raw.strip_prefix('[') {
        let inner = inner
            .strip_suffix(']')
            .ok_or("Wiki YAML flow sequence is incomplete")?;
        if inner.trim().is_empty() {
            return Ok(());
        }
        for item in
            crate::workflow_board_cli_yaml_flow::split_flow_items(inner, 1, "wiki knowledge")?
        {
            validate_scalar(item, strings)?;
        }
        Ok(())
    } else {
        validate_scalar(raw, strings)
    }
}
pub(super) fn validate_scalar(raw: &str, string_required: bool) -> Result<(), String> {
    let raw = crate::workflow_board_cli_yaml_flow::strip_unquoted_comment(raw).trim();
    if raw.chars().any(|c| c.is_control() && c != '\t') {
        return Err("Wiki YAML control character is unsupported".into());
    }
    if raw.starts_with('"') {
        return serde_json::from_str::<String>(raw)
            .map(|_| ())
            .map_err(|_| "Wiki YAML quoted string is unsupported".into());
    }
    if let Some(body) = raw.strip_prefix('\'') {
        let body = body
            .strip_suffix('\'')
            .ok_or("Wiki YAML single quoted string is incomplete")?;
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            if c == '\'' && chars.next() != Some('\'') {
                return Err("Wiki YAML single quotes must be doubled".into());
            }
        }
        return Ok(());
    }
    if raw.starts_with([
        '@', '`', '%', '&', '*', '!', '|', '>', '[', ']', '{', '}', ',',
    ]) || raw.as_bytes().first().is_some_and(|first| {
        matches!(first, b'-' | b'?' | b':')
            && (raw.len() == 1 || raw.as_bytes()[1].is_ascii_whitespace())
    }) || crate::workflow_board_cli_yaml_flow::find_mapping_colon(raw).is_some()
    {
        return Err("Wiki YAML plain scalar syntax is invalid or unsupported".into());
    }
    if string_required && non_string_core(raw) {
        return Err("Wiki YAML Core scalar is not a string".into());
    }
    Ok(())
}
fn digits(raw: &str) -> bool {
    !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit())
}
fn unsigned(raw: &str) -> &str {
    raw.strip_prefix(['+', '-']).unwrap_or(raw)
}
fn mantissa(raw: &str, integer: bool) -> bool {
    if let Some((left, right)) = raw.split_once('.') {
        (left.is_empty() || digits(left))
            && (right.is_empty() || digits(right))
            && !(left.is_empty() && right.is_empty())
    } else {
        integer && digits(raw)
    }
}
fn non_string_core(raw: &str) -> bool {
    if matches!(
        raw,
        "" | "~"
            | "null"
            | "Null"
            | "NULL"
            | "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
            | ".nan"
            | ".NaN"
            | ".NAN"
    ) || matches!(unsigned(raw), ".inf" | ".Inf" | ".INF")
    {
        return true;
    }
    if raw
        .strip_prefix("0x")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_hexdigit()))
        || raw.strip_prefix("0o").is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|byte| matches!(byte, b'0'..=b'7'))
        })
    {
        return true;
    }
    let raw = unsigned(raw);
    if digits(raw) {
        return true;
    }
    if let Some((base, exponent)) = raw.split_once(['e', 'E']) {
        mantissa(base, true) && digits(unsigned(exponent))
    } else {
        mantissa(raw, false)
    }
}
