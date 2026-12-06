use super::{
    ComponentInput, ExpectedComponentHost, ObservationStatus, ValidatorOutput, ValidatorStatus,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{
    Deserialize,
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeSet, fmt};

pub(super) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn path(value: &str) -> bool {
    if !value.is_ascii()
        || value.len() > 4096
        || !(value == "package.json"
            || ["src/", "data/", "config/", "test/", "fixtures/"]
                .iter()
                .any(|root| value.starts_with(root)))
    {
        return false;
    }
    !value
        .bytes()
        .any(|b| b.is_ascii_control() || b"\\:*?[]".contains(&b))
        && value.split('/').all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !matches!(
                    part.to_ascii_lowercase().as_str(),
                    "." | ".." | ".git" | ".legion" | ".legion-cli" | ".legioncode" | ".t3"
                )
                && !part.contains('~')
        })
}
pub(super) fn bounded(value: &Value, depth: usize, budget: &mut usize) -> bool {
    if depth > 16 {
        return false;
    }
    let bytes = match value {
        Value::String(s) => s.len(),
        Value::Object(map) => map.keys().map(String::len).sum(),
        _ => 8,
    };
    let Some(next) = budget.checked_sub(bytes) else {
        return false;
    };
    *budget = next;
    match value {
        Value::Array(a) => a.iter().all(|v| bounded(v, depth + 1, budget)),
        Value::Object(o) => o.values().all(|v| bounded(v, depth + 1, budget)),
        _ => true,
    }
}
pub(super) fn packet(mut input: ComponentInput) -> Result<Vec<u8>, String> {
    let (units, _) = super::knowledge::project(&input)?;
    let unit_ids: Vec<_> = units.iter().map(|unit| unit["unitId"].clone()).collect();
    if !id(&input.project_check_id)
        || input.files.is_empty()
        || input.files.len() > 8
        || input.acceptance_ids.len() > 256
        || !input.configuration.is_object()
        || !bounded(&input.configuration, 0, &mut (16 * 1024))
    {
        return Err("Unsupported bounded component input or configuration".into());
    }
    input
        .acceptance_ids
        .sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    if input.acceptance_ids.windows(2).any(|ids| ids[0] == ids[1])
        || input.acceptance_ids.iter().any(|id| {
            id.is_empty() || id.encode_utf16().count() > 256 || id.chars().any(char::is_control)
        })
    {
        return Err("Invalid exact acceptance identities".into());
    }
    input.files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let mut files = vec![];
    for file in input.files {
        total += file.bytes.len();
        let mode = matches!(file.mode.as_str(), "100644" | "100755")
            || file.mode.strip_prefix("native:").is_some_and(|mode| {
                (3..=6).contains(&mode.len()) && mode.bytes().all(|b| (b'0'..=b'7').contains(&b))
            });
        if total > 128 * 1024
            || !path(&file.path)
            || !seen.insert(file.path.to_ascii_lowercase())
            || !mode
        {
            return Err("Declared files exceed the bounded path, mode or byte contract".into());
        }
        files.push(json!({"path":file.path,"kind":"file","mode":file.mode,"sha256":hash(&file.bytes),"encoding":"base64","content":STANDARD.encode(&file.bytes)}));
    }
    let packet = json!({"abi":"legion-validator/v1","projectCheckId":input.project_check_id,"extensionCheckId":"json-contract","acceptanceIds":input.acceptance_ids,"unitIds":unit_ids,"configuration":input.configuration,"files":files,"units":units});
    let bytes = serde_json::to_vec(&packet).map_err(|_| "Component packet encoding failed")?;
    if bytes.len() > 256 * 1024 {
        return Err("Component packet exceeds the native adapter's 256 KiB bound".into());
    }
    Ok(bytes)
}
pub(super) fn frame(module: &[u8], packet: &[u8]) -> Result<Vec<u8>, String> {
    let header=serde_json::to_vec(&json!({"schemaVersion":"legion-cli-component-request/v1","abi":"legion-validator/v1","moduleSha256":hash(module),"inputSha256":hash(packet),"componentBytes":module.len(),"inputBytes":packet.len(),"limits":{"fuel":20_000_000,"wasmStackBytes":1_048_576,"instances":32,"memories":4,"memoryBytes":67_108_864,"tables":16,"tableElements":100_000,"deadlineMs":20_000,"outputBytes":1_048_576,"nativeBudgetBytes":2_147_483_648_u64}})).map_err(|_|"Component header encoding failed")?;
    if header.len() > 16 * 1024 {
        return Err("Component header exceeds its bound".into());
    }
    let length = u32::try_from(header.len()).map_err(|_| "Component header length overflow")?;
    let mut framed = Vec::with_capacity(4 + header.len() + module.len() + packet.len());
    framed.extend(length.to_be_bytes());
    framed.extend(header);
    framed.extend(module);
    framed.extend(packet);
    Ok(framed)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Probe {
    version: String,
    abi: String,
    target: String,
    settings_digest: String,
    guard: super::NativeGuard,
    guard_verified: bool,
}
pub(super) fn probe(bytes: &[u8], expected: &ExpectedComponentHost) -> Result<(), String> {
    if bytes.len() > 16 * 1024 {
        return Err("Native host probe exceeds its bound".into());
    }
    let probe: Probe =
        serde_json::from_value(strict(bytes)?).map_err(|_| "Native host probe schema mismatch")?;
    if probe.version != expected.version
        || probe.abi != expected.abi
        || probe.target != expected.target
        || probe.settings_digest != expected.settings_digest
        || probe.guard != expected.guard
        || !probe.guard_verified
    {
        return Err("Native host probe differs from the explicitly expected identity".into());
    }
    Ok(())
}
pub(super) fn output(bytes: &[u8]) -> Result<ValidatorOutput, String> {
    let output: ValidatorOutput =
        serde_json::from_value(strict(bytes)?).map_err(|_| "Validator output schema mismatch")?;
    if output.schema_version != "legion-cli-validator-output/v1"
        || output.check_id != "json-contract"
        || output.observations.len() > 256
        || output.recommendations.len() > 32
    {
        return Err("Validator output identity or count mismatch".into());
    }
    let mut seen = BTreeSet::new();
    for observation in &output.observations {
        if !id(&observation.id)
            || !id(&observation.code)
            || !seen.insert(&observation.id)
            || observation.detail.as_ref().is_some_and(|s| s.len() > 4096)
            || (output.status == ValidatorStatus::Passed
                && observation.status != ObservationStatus::Passed)
        {
            return Err("Invalid validator observation or false passing aggregate".into());
        }
    }
    for recommendation in &output.recommendations {
        if recommendation.title.is_empty()
            || recommendation.title.encode_utf16().count() > 256
            || recommendation
                .detail
                .as_ref()
                .is_some_and(|s| s.len() > 4096)
            || recommendation
                .priority
                .as_ref()
                .is_some_and(|s| !matches!(s.as_str(), "P0" | "P1" | "P2"))
            || recommendation
                .kind
                .as_ref()
                .is_some_and(|s| !matches!(s.as_str(), "feature" | "fix" | "bug"))
        {
            return Err("Invalid validator recommendation data".into());
        }
    }
    Ok(output)
}
pub(super) fn strict(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > 1_048_576 {
        return Err("Component response exceeds 1 MiB".into());
    }
    let mut parser = serde_json::Deserializer::from_slice(bytes);
    let value = Seed(0)
        .deserialize(&mut parser)
        .map_err(|_| "Component response has invalid, duplicate-key or deep JSON")?;
    parser
        .end()
        .map_err(|_| "Trailing component response data")?;
    Ok(value)
}
struct Seed(usize);
impl<'de> DeserializeSeed<'de> for Seed {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(self, parser: D) -> Result<Value, D::Error> {
        if self.0 > 32 {
            return Err(de::Error::custom("JSON depth exceeded"));
        }
        parser.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Seed {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded strict JSON")
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("Nonfinite JSON"))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.into()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut values = vec![];
        while let Some(value) = seq.next_element_seed(Seed(self.0 + 1))? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(de::Error::custom("Duplicate JSON key"));
            }
            values.insert(key, map.next_value_seed(Seed(self.0 + 1))?);
        }
        Ok(Value::Object(values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_output_rejects_duplicate_unknown_null_and_false_pass() {
        let valid = json!({"schemaVersion":"legion-cli-validator-output/v1","checkId":"json-contract","status":"passed","observations":[{"id":"price-positive","status":"passed","code":"assertion-passed"}]});
        assert!(output(&serde_json::to_vec(&valid).expect("fixture JSON")).is_ok());
        let decoded =
            output(&serde_json::to_vec(&valid).expect("fixture JSON")).expect("structured result");
        assert!(
            output(&serde_json::to_vec(&decoded).expect("persistable structured result")).is_ok()
        );
        for mutate in ["null", "failed", "unknown"] {
            let mut value = valid.clone();
            match mutate {
                "null" => value["observations"][0]["detail"] = Value::Null,
                "failed" => value["observations"][0]["status"] = json!("failed"),
                _ => value["invented"] = json!(true),
            }
            assert!(output(&serde_json::to_vec(&value).expect("fixture JSON")).is_err());
        }
        assert!(output(br#"{"schemaVersion":"legion-cli-validator-output/v1","checkId":"json-contract","status":"passed","status":"failed","observations":[]}"#).is_err());
    }
}
