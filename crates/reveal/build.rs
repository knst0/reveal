fn main() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rustc-env=REVEAL_COMMIT={}", git_commit());
    embed_windows_icon();
}

fn embed_windows_icon() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=reveal.rc");
        println!("cargo:rerun-if-changed=../../assets/icons/app/reveal.ico");
        if let Err(error) = embed_resource::compile("reveal.rc", embed_resource::NONE).manifest_optional() {
            println!("cargo:warning=icon embedding failed: {error}");
        }
    }
}

fn git_commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|text| text.trim().to_owned())
        .unwrap_or_default()
}
