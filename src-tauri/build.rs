fn main() {
    // Migrations are embedded at compile time by `sqlx::migrate!`.
    println!("cargo:rerun-if-changed=migrations");
    // screencapturekit is a Swift bridge. Its build script's rpath only
    // applies to its own targets, so ours (app, tests, examples) need the
    // Swift runtime location too; macOS serves it from the dyld cache.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
    tauri_build::build()
}
