//! Settings a mod's host or its own files give it. The process is the host's:
//! its environment cannot be written while its threads read it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::OnceLock;

static GIVEN: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Sets the values, once, before the first is read.
pub fn set(values: HashMap<String, String>) {
    let _ = GIVEN.set(values);
}

/// `name` from the environment, else the value given.
pub fn var_os(name: &str) -> Option<OsString> {
    std::env::var_os(name).or_else(|| GIVEN.get()?.get(name).map(OsString::from))
}

/// As [`var_os`]; none if it is not text.
pub fn var(name: &str) -> Option<String> {
    var_os(name)?.into_string().ok()
}
