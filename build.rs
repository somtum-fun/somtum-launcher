// Windows: the launcher's icon and version in the exe (assets/launcher.rc).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/launcher.rc");
        embed_resource::compile("assets/launcher.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
