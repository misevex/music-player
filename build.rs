fn main() {
    println!("cargo:rerun-if-changed=assets/brand/music-player.rc");
    println!("cargo:rerun-if-changed=assets/brand/music-player.ico");
    let version = env!("CARGO_PKG_VERSION");
    let numeric = version.replace('.', ",") + ",0";
    let defines = [
        format!("APP_VERSION={version}"),
        format!("APP_VERSION_NUM={numeric}"),
    ];
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        // GNU windres re-quotes its implicit include paths before starting GCC.
        // This resource has no includes, so compile it without passing OUT_DIR as one.
        let output =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output directory"))
                .join("music-player.res.o");
        let status = std::process::Command::new("windres")
            .args(defines.iter().map(|define| format!("-D{define}")))
            .args(["-i", "assets/brand/music-player.rc", "-O", "coff", "-o"])
            .arg(&output)
            .status()
            .expect("run windres");
        assert!(
            status.success(),
            "compile Music Player icon and version resources"
        );
        println!("cargo:rustc-link-arg-bin=luma-player={}", output.display());
        return;
    }
    embed_resource::compile("assets/brand/music-player.rc", defines)
        .manifest_required()
        .expect("compile Music Player icon and version resources");
}
