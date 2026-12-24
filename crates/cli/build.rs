use std::path::PathBuf;
use std::process::Command;

fn main() {
    for path in git_metadata_paths() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-env-changed=GRAT_BUILD_HASH");

    let build_hash = std::env::var("GRAT_BUILD_HASH")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(git_hash);

    println!("cargo:rustc-env=GRAT_BUILD_HASH={build_hash}");
}

fn git_metadata_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Some(git_dir) = git_output(&["rev-parse", "--git-dir"]) else {
        paths.push(PathBuf::from("../../.git/HEAD"));
        return paths;
    };
    let git_dir = PathBuf::from(git_dir);
    let git_dir = git_dir.canonicalize().unwrap_or(git_dir);

    paths.push(git_dir.join("HEAD"));

    if let Some(reference) = git_output(&["symbolic-ref", "-q", "HEAD"]) {
        paths.push(git_dir.join(reference));
    }

    paths.push(git_dir.join("packed-refs"));
    paths
}

fn git_output(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn git_hash() -> String {
    git_output(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "unknown".to_owned())
}
