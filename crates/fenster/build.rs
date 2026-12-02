//! macOS: die App muss die Swift-Brücke um Phonon zur Laufzeit finden — im
//! Build-Ordner (Entwicklung) und im Bündel unter Contents/Frameworks.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    if let Ok(ordner) = std::env::var("DEP_PHONONBRUECKE_BRUECKE") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{ordner}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
}
