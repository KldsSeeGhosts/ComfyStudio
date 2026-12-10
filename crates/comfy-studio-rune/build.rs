fn main() {
    const BUILD_NUMBER: &str = "COMFY_STUDIO_BUILD_NUMBER";
    println!("cargo:rerun-if-env-changed={BUILD_NUMBER}");
    let build = match std::env::var(BUILD_NUMBER) {
        Ok(value) => value
            .parse::<std::num::NonZeroU32>()
            .unwrap_or_else(|_| panic!("{BUILD_NUMBER} must be a positive 32-bit integer"))
            .get(),
        Err(std::env::VarError::NotPresent) => 0,
        Err(error) => panic!("Could not read {BUILD_NUMBER}: {error}"),
    };
    println!("cargo:rustc-env={BUILD_NUMBER}={build}");

    // The public GitHub repository whose releases feed desktop updates.
    const UPDATE_REPO: &str = "COMFY_STUDIO_UPDATE_REPO";
    println!("cargo:rerun-if-env-changed={UPDATE_REPO}");
    let repo = std::env::var(UPDATE_REPO).unwrap_or_else(|_| "KldsSeeGhosts/ComfyStudio".into());
    let valid_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    match repo.split_once('/') {
        Some((owner, name)) if valid_part(owner) && valid_part(name) => {}
        _ => panic!("{UPDATE_REPO} must look like owner/name"),
    }
    println!("cargo:rustc-env={UPDATE_REPO}={repo}");

    // Base64 of the raw 32-byte Ed25519 key that signs release manifests. A build without
    // one cannot use the GitHub update source.
    const UPDATE_KEY: &str = "COMFY_STUDIO_UPDATE_PUBLIC_KEY";
    println!("cargo:rerun-if-env-changed={UPDATE_KEY}");
    let key = std::env::var(UPDATE_KEY).unwrap_or_default();
    let key = key.trim();
    if !key.is_empty()
        && (key.len() != 44
            || !key.ends_with('=')
            || !key[..43]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/'))
    {
        panic!("{UPDATE_KEY} must be the base64 of a 32-byte Ed25519 public key");
    }
    println!("cargo:rustc-env={UPDATE_KEY}={key}");

    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icons/icon.ico");
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
