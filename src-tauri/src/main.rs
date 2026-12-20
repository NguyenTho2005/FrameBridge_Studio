#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use framebridge_rust_studio_lib::{NAME as APP_NAME, VERSION as APP_VERSION};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(output) = cli_response(&args) {
        println!("{output}");
        return;
    }
    framebridge_rust_studio_lib::run()
}

fn cli_response(args: &[String]) -> Option<String> {
    match args {
        [flag] if flag == "--version" || flag == "-V" => {
            Some(format!("{APP_NAME} {APP_VERSION}"))
        }
        [flag] if flag == "--help" || flag == "-h" => Some(format!(
            "{APP_NAME} {APP_VERSION}\n\nUsage: {APP_NAME} [--version] [--help]\n\nLaunch FrameBridge Studio. Existing data and settings stay in the framebridge-rust-studio XDG directories."
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::cli_response;

    #[test]
    fn cli_version_and_help_reflect_package_version() {
        let version = cli_response(&["--version".into()]).expect("version output");
        assert_eq!(
            version,
            format!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
        );
        let help = cli_response(&["--help".into()]).expect("help output");
        assert!(help.contains("--version"));
        assert!(cli_response(&[]).is_none());
        assert!(cli_response(&["/tmp/project".into()]).is_none());
    }
}

