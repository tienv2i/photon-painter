fn main() {
    // The root workspace already builds a different `photon-remove-background` binary into
    // this plugin's `target` (the dev-profile link shares it). Without `OUT_DIR`, Cargo
    // places test binaries there and they shadow each other between the release build,
    // the workspace build and the test build, so tests silently ran stale code.
    println!("cargo:rustc-env=PHOTON_PLUGIN_BUILD=1");
}
