//! Changing a file that a later version of the app may have written.
//!
//! Such a file can say more than this version knows. Only what has changed
//! is written into it, and the rest stays as it is; a file that cannot be
//! read is not written at all.

use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::write_atomic;

/// Makes the JSON file at `path` say `after`, in one step. `depth`: down to
/// where its parts are compared one by one. With 1 every field is written
/// as a whole, or not at all when it is as before.
pub(crate) fn rewrite<T>(path: &Path, after: &T, depth: usize) -> io::Result<()>
where
    T: Serialize + DeserializeOwned,
{
    let own = value(after)?;
    let whole = match fs::read(path) {
        Ok(bytes) => {
            let there: Value = serde_json::from_slice(&bytes).map_err(|e| unread(path, &e))?;
            let before = T::deserialize(&there).map_err(|e| unread(path, &e))?;
            let before = value(&before)?;
            if before == own {
                return Ok(());
            }
            merged(&there, &before, &own, depth)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => own.clone(),
        Err(e) => return Err(e),
    };
    // Nothing in it is unknown: in the order of the fields, for a reader.
    let json = match whole == own {
        true => serde_json::to_vec_pretty(after),
        false => serde_json::to_vec_pretty(&whole),
    };
    let mut json = json.map_err(io::Error::other)?;
    json.push(b'\n');
    write_atomic(path, &json)
}

/// The error for a file that does not hold what it should.
pub(crate) fn unread(path: &Path, error: &serde_json::Error) -> io::Error {
    let text = format!("{}: {error}", path.display());
    io::Error::new(io::ErrorKind::InvalidData, text)
}

fn value<T: Serialize>(own: &T) -> io::Result<Value> {
    serde_json::to_value(own).map_err(io::Error::other)
}

/// `there` with everything that is not in `after` as it was in `before`.
fn merged(there: &Value, before: &Value, after: &Value, depth: usize) -> Value {
    if before == after {
        return there.clone();
    }
    let (Value::Object(there), Value::Object(before), Value::Object(after)) =
        (there, before, after)
    else {
        return after.clone();
    };
    if depth == 0 {
        return Value::Object(after.clone());
    }
    let mut whole = there.clone();
    whole.retain(|key, _| after.contains_key(key) || !before.contains_key(key));
    for (key, new) in after {
        let own = match (there.get(key), before.get(key)) {
            (Some(there), Some(before)) => merged(there, before, new, depth - 1),
            _ => new.clone(),
        };
        whole.insert(key.clone(), own);
    }
    Value::Object(whole)
}
