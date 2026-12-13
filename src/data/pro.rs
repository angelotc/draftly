//! Loading the pro (GRID) aggregate that `scripts/pro_aggregate.py` writes.

use std::path::Path;

use serde_json::Value;

use crate::domain::champions::Champions;
use crate::domain::comp_builds::{CompBuilds, item_ids_by_name, parse as parse_comp};
use crate::domain::ddragon::Assets;
use crate::domain::pro::ProData;

pub fn load(path: &Path, champs: &Champions) -> Result<ProData, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    ProData::from_json(&value, champs).map_err(|e| format!("{}: {e}", path.display()))
}

/// The competitive builds (`builds.json`) the same script writes next to the aggregate.
pub fn load_comp_builds(path: &Path, champs: &Champions, assets: &Assets) -> Result<CompBuilds, String> {
    let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_comp(&body, champs, &item_ids_by_name(assets)).map_err(|e| format!("{}: {e}", path.display()))
}
