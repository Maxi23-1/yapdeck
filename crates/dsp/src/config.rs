use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One effect in a chain. Parameters that are not listed use their default.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EffectConfig {
    pub kind: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub params: BTreeMap<String, f32>,
}

fn yes() -> bool {
    true
}
