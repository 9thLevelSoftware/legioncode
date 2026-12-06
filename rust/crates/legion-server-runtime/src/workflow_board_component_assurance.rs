//! Collects component facts only; callers establish human authority and current checkout scope.
#[path = "workflow_board_component_assurance/assets.rs"]
mod assets;
#[path = "workflow_board_component_assurance/codec.rs"]
mod codec;
#[path = "workflow_board_component_assurance/knowledge.rs"]
mod knowledge;
#[path = "workflow_board_component_assurance/process.rs"]
mod process;
#[path = "workflow_board_component_assurance/types.rs"]
mod types;
use std::time::{Duration, Instant};
pub use types::*;
#[path = "workflow_board_component_assurance/factory.rs"]
pub mod factory;
#[path = "workflow_board_component_assurance/source.rs"]
pub mod source;

pub const JSON_CONTRACT_SHA256: &str =
    "32b51a1486ea078d8ec3941a52b0d6f7f2b8e6b095c702af60ce1c809ba58e87";
pub const SETTINGS_SHA256: &str =
    "d8515c70dc754ac83a380f6a782302e0cc5b1cb3de30b4a7c4ff5e5d978431ff";
pub const LIMITATIONS: &str = "Fresh pinned native host and import-free component executed on owned supplied input bytes. The host verifies its native memory boundary; the parent bounds child time and output. This collector does not establish human authorization, filesystem snapshot freshness, current checkout identity, whole-toolchain immutability or universal information-flow enforcement. No shell, PATH host lookup, downloads or imported evidence reuse.";

pub fn verify_component_assets(assets: &TrustedComponentAssets) -> Result<(), String> {
    assets::validate_identity(&assets.identity)?;
    if assets.component_sha256 != JSON_CONTRACT_SHA256 {
        return Err("Only the pinned json-contract component is supported".into());
    }
    assets::read_asset(
        &assets.host_path,
        64 * 1024 * 1024,
        &assets.identity.host_sha256,
        Some(assets.identity.host_bytes),
    )?;
    assets::read_asset(
        &assets.component_path,
        16 * 1024 * 1024,
        &assets.component_sha256,
        None,
    )?;
    Ok(())
}

pub fn collect_component(
    assets: Option<&TrustedComponentAssets>,
    input: ComponentInput,
) -> ComponentCollection {
    let mut result =
        ComponentCollection::unavailable("Trusted component assets are not configured");
    let Some(assets) = assets else {
        return result;
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    let outcome = collect(assets, input, deadline, &mut result);
    if let Err(reason) = outcome {
        result.reason = Some(reason);
        result.status = ComponentStatus::Unavailable;
        result.output = None;
        result.output_digest = None;
    }
    result
}
fn collect(
    assets: &TrustedComponentAssets,
    input: ComponentInput,
    deadline: Instant,
    result: &mut ComponentCollection,
) -> Result<(), String> {
    assets::validate_identity(&assets.identity)?;
    if assets.component_sha256 != JSON_CONTRACT_SHA256 {
        return Err("Only the pinned json-contract component is supported".into());
    }
    let (_, observations) = knowledge::project(&input)?;
    let packet = codec::packet(input)?;
    result.knowledge_inputs = observations;
    result.packet_digest = Some(codec::hash(&packet));
    let module = assets::read_asset(
        &assets.component_path,
        16 * 1024 * 1024,
        &assets.component_sha256,
        None,
    )?;
    result.module_sha256 = Some(assets.component_sha256.clone());
    let image = assets::private_host(assets)?;
    let outcome = invoke(assets, &image.path, &packet, &module, deadline, result);
    image
        .directory
        .close()
        .map_err(|_| "Verified private host image cleanup failed")?;
    outcome
}
fn invoke(
    assets: &TrustedComponentAssets,
    image: &std::path::Path,
    packet: &[u8],
    module: &[u8],
    deadline: Instant,
    result: &mut ComponentCollection,
) -> Result<(), String> {
    let probe = process::run(image, true, vec![], deadline, result)?;
    codec::probe(&probe, &assets.identity)?;
    result.runtime = Some(assets.identity.clone());
    assets::read_asset(
        image,
        64 * 1024 * 1024,
        &assets.identity.host_sha256,
        Some(assets.identity.host_bytes),
    )?;
    let framed = codec::frame(module, packet)?;
    let output = process::run(image, false, framed, deadline, result)?;
    let parsed = codec::output(&output)?;
    result.output_digest = Some(codec::hash(&output));
    result.status = if parsed.status == ValidatorStatus::Passed {
        ComponentStatus::Passed
    } else {
        ComponentStatus::Failed
    };
    result.output = Some(parsed);
    result.reason = None;
    assets::read_asset(
        image,
        64 * 1024 * 1024,
        &assets.identity.host_sha256,
        Some(assets.identity.host_bytes),
    )?;
    Ok(())
}
