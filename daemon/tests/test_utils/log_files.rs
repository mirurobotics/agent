// standard crates
use std::{fs, path::Path};

pub fn read_logs(dir: &Path) -> String {
    let entries = fs::read_dir(dir).into_iter().flatten();
    entries
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}
