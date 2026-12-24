// Fingerprint the kernel and the public protocol compiled into the extension.
// tests/test_required_rust_engine.py calculates the same FNV-1a (CR dropped).
use std::fs;

fn sources(directory: &str, files: &mut Vec<String>) {
    println!("cargo:rerun-if-changed={directory}");
    for file in fs::read_dir(directory).unwrap() {
        let entry = file.unwrap();
        let path = format!("{directory}/{}", entry.file_name().to_string_lossy());
        if entry.file_type().unwrap().is_dir() {
            sources(&path, files);
        } else if path.ends_with(".rs") {
            files.push(path);
        }
    }
}

fn main() {
    // Native hosts use the rlib. Without the Python entry point MinGW tries
    // to export every internal symbol in the unused cdylib and can overflow
    // the PE ordinal table on debug builds. Do not alter the Python module.
    if std::env::var_os("CARGO_FEATURE_PYTHON").is_none()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        println!("cargo:rustc-link-arg-cdylib=-Wl,--exclude-all-symbols");
    }

    let mut files = vec![
        "Cargo.toml".to_string(),
        "Cargo.lock".to_string(),
        "src/model/builtin.pat".to_string(),
        "../formo_api/Cargo.toml".to_string(),
        "../THIRD_PARTY.txt".to_string(),
        "../../LICENSE".to_string(),
    ];
    sources("src", &mut files);
    sources("../formo_api/src", &mut files);
    files.sort();
    let mut hash = 0xcbf29ce484222325u64;
    for file in files {
        println!("cargo:rerun-if-changed={file}");
        let bytes = fs::read(&file).unwrap();
        for &b in file.as_bytes().iter().chain([0u8].iter()).chain(&bytes) {
            if b != b'\r' {
                hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
            }
        }
    }
    println!("cargo:rustc-env=INGETRAZO_SOURCE_HASH={hash:016x}");
}
