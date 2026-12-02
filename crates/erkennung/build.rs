//! Auf dem Mac: baut die Swift-Brücke um PhononCoreML (`phonon-bruecke/`) und
//! linkt sie. Überall sonst: nichts — dort rechnet sherpa-onnx.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let paket = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("phonon-bruecke");
    println!(
        "cargo:rerun-if-changed={}",
        paket.join("Package.swift").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        paket.join("Sources/PhononBruecke/Bruecke.swift").display()
    );

    let status = Command::new("swift")
        .args(["build", "-c", "release", "--package-path"])
        .arg(&paket)
        .status()
        .expect("swift nicht gefunden — Xcode oder die Command Line Tools installieren");
    assert!(status.success(), "Swift-Brücke ließ sich nicht bauen");

    let ausgabe = paket.join(".build/release");
    println!("cargo:rustc-link-search=native={}", ausgabe.display());
    println!("cargo:rustc-link-lib=dylib=PhononBruecke");
    // Entwicklung: Bibliothek und Framework direkt aus dem Build-Ordner finden.
    // Im App-Bündel liegen beide unter Contents/Frameworks (Scripts/bundle-macos.sh).
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", ausgabe.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
    // Für Bündel-Skripte: wo die fertige Brücke liegt.
    println!("cargo:bruecke={}", ausgabe.display());
}
