//! On Windows, embeds the app icon in reliure.exe (assets/icon/reliure.rc).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/reliure.rc");
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/icon/reliure.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
