fn main() {
    // Recording what the Mac plays uses functions that macOS 13 does not have: linked weakly, the
    // app still starts there (`capture::macos` checks the version before it calls them).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,CoreAudio");
    }
    tauri_build::build()
}
