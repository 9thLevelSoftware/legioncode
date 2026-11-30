#![forbid(unsafe_code)]
use legion_contracts::workflow_board::{preparation_input_fingerprint, reference_collation_cmp};
use serde_json::Value;
use std::cmp::Ordering;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn vectors() -> Result<Value, serde_json::Error> {
    // Generated from legion-cli 86c115ce by the realignment evidence script fingerprint-vectors/gen.mjs.
    serde_json::from_str(include_str!(
        "fixtures/preparation_fingerprint_vectors.json"
    ))
}

#[test]
fn reference_fingerprints_match_cli_vectors() -> TestResult {
    let vectors = vectors()?;
    for case in vectors["fingerprints"].as_array().ok_or("fingerprints")? {
        let inputs = case["inputs"].as_array().ok_or("inputs")?;
        let pairs = inputs
            .iter()
            .map(|input| {
                Ok((
                    input["path"].as_str().ok_or("path")?,
                    input["digest"].as_str().ok_or("digest")?,
                ))
            })
            .collect::<Result<Vec<_>, &str>>()?;
        assert_eq!(
            preparation_input_fingerprint(pairs)?,
            case["fingerprint"].as_str().ok_or("fingerprint")?,
            "{inputs:?}"
        );
    }
    Ok(())
}

#[test]
fn ascii_collation_matches_icu_root_vectors() -> TestResult {
    let vectors = vectors()?;
    let order: Vec<String> = vectors["asciiOrder"]
        .as_str()
        .ok_or("asciiOrder")?
        .chars()
        .map(String::from)
        .collect();
    assert_eq!(order.len(), 95);
    for pair in order.windows(2) {
        assert_eq!(
            reference_collation_cmp(&pair[0], &pair[1]),
            Some(Ordering::Less),
            "{pair:?}"
        );
    }
    for pair in vectors["collation"].as_array().ok_or("collation")? {
        let (left, right) = (
            pair[0].as_str().ok_or("left")?,
            pair[1].as_str().ok_or("right")?,
        );
        let expected = match pair[2].as_i64().ok_or("sign")? {
            -1 => Ordering::Less,
            0 => Ordering::Equal,
            _ => Ordering::Greater,
        };
        assert_eq!(
            reference_collation_cmp(left, right),
            Some(expected),
            "{left:?} vs {right:?}"
        );
    }
    Ok(())
}

#[test]
fn unpinned_collation_is_refused_only_when_order_matters() {
    let digest = "a".repeat(64);
    assert!(preparation_input_fingerprint([("caf\u{e9}.md", digest.as_str())]).is_ok());
    let refused = preparation_input_fingerprint([
        ("caf\u{e9}.md", digest.as_str()),
        ("cafe.md", digest.as_str()),
    ])
    .expect_err("non-ASCII order is not pinned");
    assert_eq!(refused.path, "caf\u{e9}.md");
    assert!(
        preparation_input_fingerprint([
            ("tab\there.md", digest.as_str()),
            ("a.md", digest.as_str())
        ])
        .is_err()
    );
}
