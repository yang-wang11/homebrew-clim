use clap::Parser;
fn main() {
    let cli = clim::cli::Cli::parse();
    match clim::cli::run(&cli) {
        Ok(value) => {
            if cli.json {
                println!("{value}");
            } else if matches!(
                cli.command,
                clim::cli::Command::Install(clim::cli::InstallTargets { list: true, .. })
            ) {
                print!("{}", clim::listing::table(&value));
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).expect("JSON value serialization")
                );
            }
            if value.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
                std::process::exit(1);
            }
        }
        Err(error) => {
            if cli.json {
                println!("{}", serde_json::json!({"error":format!("{error:#}")}));
            } else {
                eprintln!("clim: {error:#}");
            }
            std::process::exit(1);
        }
    }
}
