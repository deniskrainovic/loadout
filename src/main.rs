#![forbid(unsafe_code)]
use agent_workspace::{APP_NAME, Harness, Kind, Locations, Status, scan};
use anyhow::{Context, Result};
use std::path::PathBuf;

mod ui;

fn report_summary(sources: usize, definitions: usize) -> String {
    let source = if sources == 1 { "source" } else { "sources" };
    let definition = if definitions == 1 { "definition" } else { "definitions" };
    format!("{sources} checked {source} · {definitions} {definition}")
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut folder = None;
    let mut report = false;
    let mut demo = false;
    let mut rune_args = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--workspace") | Some("-w") => {
                folder = Some(PathBuf::from(args.next().context("--workspace needs a folder")?))
            }
            Some("--global") => folder = None,
            Some("--report") => report = true,
            Some("--demo") => demo = true,
            Some("--version" | "-V") => {
                println!("{APP_NAME} {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                let command = env!("CARGO_BIN_NAME");
                println!(
                    "{APP_NAME}\n\n\
                     {command} [--global | --workspace FOLDER] [--report]\n\
                     {command} --demo\n\
                     {command} --version\n\n\
                     Opens a native window, or prints a read-only summary with --report."
                );
                return Ok(());
            }
            _ if rune_args.is_empty() && folder.is_none() && PathBuf::from(&arg).is_dir() => {
                folder = Some(PathBuf::from(arg))
            }
            _ => rune_args.push(arg.to_string_lossy().to_string()),
        }
    }
    let (paths, demo) = if demo {
        let (temp, locations, dir) = ui::demo::create()?;
        folder = Some(dir);
        (locations, Some(temp))
    } else {
        (Locations::discover()?, None)
    };
    if report {
        let inventory = scan(&paths, folder.as_deref())?;
        println!("{}", report_summary(inventory.locations.len(), inventory.items.len()));
        for harness in Harness::ALL {
            println!("\n{}", harness.label());
            for kind in Kind::ALL {
                let items = inventory
                    .items
                    .iter()
                    .filter(|s| s.harness == *harness && s.kind == *kind)
                    .collect::<Vec<_>>();
                let counts = Status::ALL
                    .iter()
                    .filter_map(|status| {
                        let count = items.iter().filter(|s| s.status == *status).count();
                        (count > 0).then(|| format!("{} {}", count, status.label()))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                if !items.is_empty() {
                    println!("  {:<17} {:>4}   {}", kind.label(), items.len(), counts);
                }
            }
        }
        for warning in &inventory.warnings {
            eprintln!("Warning: {warning}");
        }
        return Ok(());
    }
    ui::run(paths, folder, demo, rune_args)
}

#[test]
fn report_counts_sources_and_definitions_independently() {
    assert_eq!(report_summary(1, 0), "1 checked source · 0 definitions");
    assert_eq!(report_summary(37, 1), "37 checked sources · 1 definition");
    assert_eq!(report_summary(66, 52), "66 checked sources · 52 definitions");
}
