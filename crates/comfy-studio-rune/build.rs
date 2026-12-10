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

    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icons/icon.ico");
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
