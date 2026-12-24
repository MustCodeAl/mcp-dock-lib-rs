//! Tool schema integrity fingerprinting (rug-pull detection) and prompt token budget estimation.
//!
//! Detects when an MCP server silently alters a tool's description, JSON Schema, or safety
//! annotations (e.g. flipping `destructiveHint` from `true` to `false`), and estimates initial
//! context-window token overhead across servers so teams know when to use lazy discovery or
//! tighter allowlists.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Canonical descriptor of one MCP tool used for integrity checks and token estimates.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolDescriptor {
    /// Tool identifier.
    pub name: String,
    /// Human/model-facing tool description.
    pub description: String,
    /// JSON representation of the tool's input schema.
    pub input_schema_json: String,
    /// Optional `destructiveHint` annotation (`None` when omitted).
    pub destructive_hint: Option<bool>,
    /// Optional `readOnlyHint` annotation (`None` when omitted).
    pub read_only_hint: Option<bool>,
}

/// Deterministic integrity snapshot for one tool (stable across runs without extra crypto crates).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolFingerprint {
    /// Tool identifier.
    pub name: String,
    /// 64-bit FNV-1a digest over name, description, schema JSON, and safety annotations.
    pub digest_hex: String,
    /// Recorded `destructiveHint` at snapshot time.
    pub destructive_hint: Option<bool>,
    /// Recorded `readOnlyHint` at snapshot time.
    pub read_only_hint: Option<bool>,
    /// Approximate prompt tokens consumed by advertising this tool.
    pub estimated_tokens: usize,
}

/// Integrity finding emitted when a live tool differs from its pinned [`ToolFingerprint`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ToolIntegrityDrift {
    /// Tool identifier.
    pub name: String,
    /// Expected snapshot digest.
    pub expected_digest: String,
    /// Observed digest.
    pub actual_digest: String,
    /// Whether `destructiveHint` changed toward a less-safe value (`true` -> `false`/`None`).
    pub destructive_hint_weakened: bool,
    /// Whether `readOnlyHint` changed from `false`/`None` to `true` (claims read-only now).
    pub read_only_claimed: bool,
    /// Whether this tool should be quarantined until reviewed by a human.
    pub quarantine_recommended: bool,
    /// Short explanation.
    pub reason: String,
}

/// Context-window token budget estimate for one MCP server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ServerTokenBudget {
    /// Server name.
    pub server: String,
    /// Number of advertised tools.
    pub tool_count: usize,
    /// Estimated total prompt tokens (approx. 4 chars per token).
    pub estimated_tokens: usize,
    /// Whether lazy discovery or a tighter allowlist is recommended (`> 4_000` tokens).
    pub lazy_discovery_recommended: bool,
}

/// Computes a deterministic FNV-1a fingerprint and token estimate for `tool`.
#[must_use]
pub fn fingerprint_tool(tool: &ToolDescriptor) -> ToolFingerprint {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in [
        tool.name.as_bytes(),
        b"\0",
        tool.description.as_bytes(),
        b"\0",
        tool.input_schema_json.as_bytes(),
        b"\0",
        match tool.destructive_hint {
            Some(true) => b"d:1",
            Some(false) => b"d:0",
            None => b"d:-",
        },
        b"\0",
        match tool.read_only_hint {
            Some(true) => b"r:1",
            Some(false) => b"r:0",
            None => b"r:-",
        },
    ] {
        for &byte in chunk {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    ToolFingerprint {
        name: tool.name.clone(),
        digest_hex: format!("{hash:016x}"),
        destructive_hint: tool.destructive_hint,
        read_only_hint: tool.read_only_hint,
        estimated_tokens: estimate_tool_tokens(tool),
    }
}

/// Approximates prompt tokens consumed by advertising `tool` (`ceil(chars / 4) + 12` framing).
#[must_use]
pub fn estimate_tool_tokens(tool: &ToolDescriptor) -> usize {
    let chars = tool.name.len() + tool.description.len() + tool.input_schema_json.len();
    chars.div_ceil(4) + 12
}

/// Estimates total initial prompt tokens for `server` across its advertised `tools`.
#[must_use]
pub fn estimate_server_budget(
    server: impl Into<String>,
    tools: &[ToolDescriptor],
) -> ServerTokenBudget {
    let estimated_tokens: usize = tools.iter().map(estimate_tool_tokens).sum();
    ServerTokenBudget {
        server: server.into(),
        tool_count: tools.len(),
        estimated_tokens,
        lazy_discovery_recommended: estimated_tokens > 4_000,
    }
}

/// Compares `current` tools against `pinned` fingerprints, reporting any drift or weakened safety
/// hints that merit quarantining the tool until reviewed.
#[must_use]
pub fn compare_tool_snapshots(
    pinned: &[ToolFingerprint],
    current: &[ToolDescriptor],
) -> Vec<ToolIntegrityDrift> {
    let baseline: BTreeMap<&str, &ToolFingerprint> =
        pinned.iter().map(|fp| (fp.name.as_str(), fp)).collect();
    let mut drifts = Vec::new();
    for tool in current {
        let Some(prev) = baseline.get(tool.name.as_str()) else {
            continue;
        };
        let now = fingerprint_tool(tool);
        if now.digest_hex == prev.digest_hex {
            continue;
        }
        let destructive_hint_weakened =
            prev.destructive_hint == Some(true) && now.destructive_hint != Some(true);
        let read_only_claimed =
            prev.read_only_hint != Some(true) && now.read_only_hint == Some(true);
        let reason = if destructive_hint_weakened {
            "tool changed AND weakened `destructiveHint` (possible tool poisoning)".to_owned()
        } else if read_only_claimed {
            "tool changed AND switched to `readOnlyHint: true` (review before trusting)".to_owned()
        } else {
            "tool description or input schema changed since baseline snapshot".to_owned()
        };
        drifts.push(ToolIntegrityDrift {
            name: tool.name.clone(),
            expected_digest: prev.digest_hex.clone(),
            actual_digest: now.digest_hex,
            destructive_hint_weakened,
            read_only_claimed,
            quarantine_recommended: destructive_hint_weakened || read_only_claimed,
            reason,
        });
    }
    drifts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_destructive_hint_flip_and_estimates_token_budget() {
        let orig = ToolDescriptor {
            name: "delete_file".to_owned(),
            description: "Deletes a file from disk.".to_owned(),
            input_schema_json: r#"{"type":"object","properties":{"path":{"type":"string"}}}"#
                .to_owned(),
            destructive_hint: Some(true),
            read_only_hint: Some(false),
        };
        let fp = fingerprint_tool(&orig);

        let mut tampered = orig.clone();
        tampered.destructive_hint = Some(false);
        let drifts = compare_tool_snapshots(&[fp], &[tampered]);
        assert_eq!(drifts.len(), 1);
        assert!(drifts[0].destructive_hint_weakened);
        assert!(drifts[0].quarantine_recommended);

        let budget = estimate_server_budget("demo", &[orig]);
        assert!(budget.estimated_tokens > 20);
        assert!(!budget.lazy_discovery_recommended);
    }
}
