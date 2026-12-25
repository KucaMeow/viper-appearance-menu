use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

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
    pack_languages(&manifest_dir.join("src").join("lang"), &out_dir);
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

/// Packs the translations: the English texts once, and for each language its own texts in the same order, a
/// line each. The tables stay plain text in the repository; in the DLL they would take over 1 MB.
fn pack_languages(dir: &Path, out_dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut tables = Vec::new();
    for entry in fs::read_dir(dir).expect("src/lang") {
        let path = entry.expect("src/lang").path();
        if path.extension().is_some_and(|e| e == "txt") {
            println!("cargo:rerun-if-changed={}", path.display());
            let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            tables.push((path.file_stem().unwrap().to_string_lossy().into_owned(), text));
        }
    }
    tables.sort();
    let lines = |text: &str| -> Vec<(String, String)> {
        let cut = text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t'));
        cut.map(|(en, to)| (en.to_owned(), to.to_owned())).collect()
    };
    // Every English text, in the order of the tables. One that a table lacks gets an empty line there.
    let mut english: Vec<String> = Vec::new();
    let mut known = HashSet::new();
    for (_, text) in &tables {
        english.extend(lines(text).into_iter().map(|l| l.0).filter(|en| known.insert(en.clone())));
    }
    let pack = |name: &str, lines: &[String]| {
        let packed = miniz_oxide::deflate::compress_to_vec(lines.join("\n").as_bytes(), 10);
        fs::write(out_dir.join(format!("lang_{name}.z")), packed).expect("write a packed language");
    };
    pack("english", &english);
    let mut code = String::from("static ENGLISH: &[u8] = include_bytes!(\"lang_english.z\");\nstatic PACKED: &[(&str, &[u8])] = &[\n");
    for (name, text) in &tables {
        let of: HashMap<String, String> = lines(text).into_iter().collect();
        pack(name, &english.iter().map(|en| of.get(en).cloned().unwrap_or_default()).collect::<Vec<_>>());
        code += &format!("    ({name:?}, include_bytes!(\"lang_{name}.z\")),\n");
    }
    fs::write(out_dir.join("lang_data.rs"), code + "];\n").expect("write lang_data.rs");
}
