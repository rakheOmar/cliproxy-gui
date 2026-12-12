//! Generates the i18n catalog from `locales/` at build time.

use std::path::{Path, PathBuf};

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    rune_i18n::codegen::generate(Path::new("locales"), &out).expect("generate the i18n catalog");
}
