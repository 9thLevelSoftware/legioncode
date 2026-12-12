use super::{decode, prompt_context, validation};
use serde_json::{Value, json};

fn task(id: &str, card: &str) -> Value {
    json!({"kind":"task","id":id,"cardId":card})
}

fn graph() -> Value {
    json!({
        "nodes":[task("1","A"),task("2","A"),task("1","B"),{"kind":"feature","id":"A"},{"kind":"feature","id":"B"},{"kind":"requirement","id":"R"}],
        "edges":[{"kind":"depends","source":task("1","A"),"target":task("2","A")}],
        "isolated":[task("1","B")]
    })
}

#[test]
fn enforces_relationship_direction_and_card_scope() {
    for (a, b) in [
        (task("2", "A"), task("1", "A")),
        (task("1", "A"), task("2", "A")),
        (task("1", "B"), task("2", "A")),
        (task("z", "A"), task("2", "A")),
    ] {
        let proposal = json!({"summary":"Check dependency","operations":[{"op":"connect","source":a,"target":b,"relation":"depends","reason":"prerequisite"}]});
        assert!(validation::check(&proposal, &graph(), &task("1", "B")).is_err());
    }
}

#[test]
fn permits_cross_stage_authorship_without_executing_or_granting_authority() {
    let mut proposal = json!({"summary":"Draft","operations":[
        {"op":"create","target":{"kind":"artifact","id":"D"},"fields":{"title":"Diagram","kind":"document","content":"Design","requirementIds":[],"sourceRefs":[]},"reason":"Link design"},
        {"op":"connect","source":{"kind":"requirement","id":"R"},"target":{"kind":"artifact","id":"D"},"relation":"design","reason":"Trace requirement"},
        {"op":"edit","target":task("1","B"),"fields":{"title":"Isolated task"},"reason":"Clarify"}
    ]});
    let owners =
        validation::check(&proposal, &graph(), &task("1", "B")).expect("supported proposal");
    assert_eq!(owners.cards, ["B"]);
    assert!(owners.design);
    for (key, value) in [
        ("status", json!("completed")),
        ("verificationCommands", json!([["run"]])),
        ("filesAllowed", json!(["../unsafe"])),
    ] {
        proposal["operations"][2]["fields"] = json!({key:value});
        assert!(validation::check(&proposal, &graph(), &task("1", "B")).is_err());
    }
    proposal["operations"][2]["op"] = json!("approvePlan");
    assert!(validation::check(&proposal, &graph(), &task("1", "B")).is_err());
}

#[test]
fn restricts_edits_to_the_selection_and_omits_null_optional_properties() {
    let proposal = decode(r#"{"summary":"Title","operations":[{"op":"edit","source":null,"relation":null,"target":{"kind":"feature","id":"A","cardId":null},"fields":{"title":"Selected"},"reason":"Clarify"}]}"#).expect("decoded");
    assert!(proposal["operations"][0].get("source").is_none());
    assert!(proposal["operations"][0]["target"].get("cardId").is_none());
    assert!(validation::check(&proposal, &graph(), &json!({"kind":"feature","id":"A"})).is_ok());
    assert!(validation::check(&proposal, &graph(), &json!({"kind":"feature","id":"B"})).is_err());
}

#[test]
fn large_architecture_does_not_evict_disconnected_work() {
    let mut snapshot = graph();
    snapshot["architecture"] = json!({"nodes":[{"id":"file","kind":"file","path":"a.ts"}],"other":"x".repeat(super::MAX_PROMPT)});
    let mut limits = vec![];
    let result =
        prompt_context(&snapshot, &json!({"tile":task("1","B")}), &mut limits).expect("inventory");
    assert_ne!(limits, [] as [serde_json::Value; 0]);
    assert_eq!(result["nodes"], snapshot["nodes"]);
    assert_eq!(result["isolated"], snapshot["isolated"]);
    assert_eq!(result["architecture"]["files"], json!(["a.ts"]));
    assert!(decode("I made changes").is_err());
    assert!(decode("```json\n{\"operations\":[]}\n```").is_ok());
}
