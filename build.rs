use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=VIPER_BBC_BUNDLE");
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let default_bundle = manifest_dir.join("bbc_bundle").join("am_sfw_v2.vbbc");
    println!("cargo:rerun-if-changed={}", default_bundle.display());

    let bundle_path = env::var("VIPER_BBC_BUNDLE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or(default_bundle);

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_rs = out_dir.join("bbc_bundle_data.rs");

    if bundle_path.is_file() {
        println!("cargo:rerun-if-changed={}", bundle_path.display());
        let abs = fs::canonicalize(&bundle_path).unwrap_or(bundle_path);
        let code = format!(
            "pub static EMBEDDED_BBC_BUNDLE: &[u8] = include_bytes!({:?});\n",
            abs.to_string_lossy()
        );
        fs::write(&out_rs, code).expect("write bbc_bundle_data.rs");
    } else {
        fs::write(
            &out_rs,
            "pub static EMBEDDED_BBC_BUNDLE: &[u8] = &[];\n",
        )
        .expect("write empty bbc_bundle_data.rs");
    }
}
