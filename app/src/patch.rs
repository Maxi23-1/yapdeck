//! Partial updates sent by the window as plain objects.

use crate::error::Result;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};

pub type Patch = Map<String, Value>;

/// A copy of `value` with the patched fields replaced. Fields outside `allowed` are ignored.
pub fn patched<T>(value: &T, patch: &Patch, allowed: &[&str]) -> Result<T>
where
    T: Serialize + DeserializeOwned,
{
    let mut json = serde_json::to_value(value)?;
    if let Value::Object(fields) = &mut json {
        for (name, new) in patch {
            if allowed.contains(&name.as_str()) {
                fields.insert(name.clone(), new.clone());
            }
        }
    }
    Ok(serde_json::from_value(json)?)
}
