//! Linux: a virtual microphone called "Yapdeck Mic", made of two modules of the sound server.
//! Works with PulseAudio and with PipeWire's replacement for it.

const SINK: &str = "yapdeck_mix";
const SOURCE: &str = "yapdeck_mic";

/// Numbers of our modules in the output of `pactl list short modules`, newest first, because the
/// microphone depends on the sink.
fn ours(modules: &str) -> Vec<&str> {
    let named = |line: &str| {
        line.split_whitespace().any(|word| {
            word == format!("sink_name={SINK}") || word == format!("source_name={SOURCE}")
        })
    };
    let mut found: Vec<&str> = modules
        .lines()
        .filter(|line| named(line))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    found.reverse();
    found
}

#[cfg(target_os = "linux")]
mod server {
    use super::*;
    use std::{io, process::Command};

    fn pactl(arguments: &[&str]) -> io::Result<String> {
        let output = Command::new("pactl")
            .args(arguments)
            .env("LC_ALL", "C")
            .output()?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ))
        }
    }

    /// Also clears what a crash left behind.
    pub fn create() -> io::Result<()> {
        remove()?;
        pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={SINK}"),
            "sink_properties=device.description=Yapdeck",
        ])?;
        pactl(&[
            "load-module",
            "module-remap-source",
            &format!("master={SINK}.monitor"),
            &format!("source_name={SOURCE}"),
            "source_properties=device.description=\"Yapdeck\\ Mic\"",
        ])?;
        Ok(())
    }

    pub fn remove() -> io::Result<()> {
        for module in ours(&pactl(&["list", "short", "modules"])?) {
            pactl(&["unload-module", module])?;
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub use server::{create, remove};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_our_modules() {
        let modules = "1\tmodule-device-restore\t\n\
            24\tmodule-null-sink\tsink_name=other sink_properties=x\n\
            25\tmodule-null-sink\tsink_name=yapdeck_mix sink_properties=device.description=Yapdeck\n\
            26\tmodule-remap-source\tmaster=yapdeck_mix.monitor source_name=yapdeck_mic\n";
        assert_eq!(ours(modules), ["26", "25"]);
        assert!(ours("").is_empty());
    }
}
