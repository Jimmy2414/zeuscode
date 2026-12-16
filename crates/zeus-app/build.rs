//! Embeds the ZeusCode icon (resource id 1) in the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=zeuscode.rc");
    println!("cargo:rerun-if-changed=../../assets/zeuscode.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for("zeuscode.rc", ["zeuscode"], embed_resource::NONE)
            .manifest_optional()
            .expect("could not embed the ZeusCode icon");
    }
}
