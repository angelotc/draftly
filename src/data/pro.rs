//! Loading the pro (GRID) aggregate that `scripts/pro_aggregate.py` writes.

use std::path::Path;

use serde_json::Value;

use crate::domain::champions::Champions;
use crate::domain::pro::ProData;

pub fn load(path: &Path, champs: &Champions) -> Result<ProData, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    ProData::from_json(&value, champs).map_err(|e| format!("{}: {e}", path.display()))
}
