//! Build script: guarantee the `frontend/dist` directory exists.
//!
//! `include_dir!` panics when the directory it captures is missing. The SPA
//! build output is generated and never committed, so a backend-focused source
//! checkout would not compile. This script creates an empty `frontend/dist`
//! when absent; `web_assets::embedded_index` then serves its deliberate
//! fallback page instead of a UI that was never built.

#[cfg(feature = "embedded-frontend")]
use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=migrations");
    #[cfg(feature = "embedded-frontend")]
    ensure_dist();
}

#[cfg(feature = "embedded-frontend")]
fn ensure_dist() {
    let dist = Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("frontend/dist");
    std::fs::create_dir_all(&dist)
        .unwrap_or_else(|error| panic!("failed to create {}: {error}", dist.display()));
    let mut entries = dist.read_dir().expect("read frontend/dist");
    if entries.next().is_none() {
        let marker = dist.join(".rebuild-on-vite-clean");
        match std::fs::File::create_new(&marker) {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => panic!("failed to create {}: {error}", marker.display()),
        }
    }
}
