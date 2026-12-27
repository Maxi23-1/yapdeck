//! Command-line access to the setup steps, for development and support.
//!
//! `yapdeck-mic-setup attach <library> <endpoint>`, `force <library> <endpoint> <place>`,
//! `uninstall`, `restart-audio`, `probe <endpoint>` or `status`.

#[cfg(windows)]
fn main() {
    use yapdeck_mic_setup as setup;

    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = setup::run_from_args(&args) {
        std::process::exit(code);
    }
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if rest.is_empty() || rest == ["status"] {
        println!("library: {:?}", setup::installed_library());
        println!("devices: {:?}", setup::list_attached());
        return;
    }
    if let ["probe", endpoint] = rest[..] {
        println!("{:?}", setup::probe(endpoint));
        return;
    }
    match setup::run_elevated(&rest) {
        Ok(outcome) => println!("{outcome:?}"),
        Err(error) => println!("{error}"),
    }
}

#[cfg(not(windows))]
fn main() {}
