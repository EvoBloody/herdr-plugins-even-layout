//! herdr-even-layout — column-model equalization and pane pop-out for Herdr.

use anyhow::{Context, Result, bail};
use herdr_even_layout::{client, pop};
use std::path::PathBuf;
use std::process::ExitCode;

const MODES: [&str; 9] = [
    "even",
    "horizontal",
    "vertical",
    "pop-left",
    "pop-right",
    "move-left",
    "move-right",
    "move-up",
    "move-down",
];
const USAGE: &str = "usage: herdr-even-layout \
even|horizontal|vertical|pop-left|pop-right|move-left|move-right|move-up|move-down \
[--tab TAB_ID] [--pane PANE_ID]";

struct Options {
    mode: Option<String>,
    tab: Option<String>,
    pane: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Options> {
    let mut options = Options {
        mode: None,
        tab: None,
        pane: None,
    };
    let mut index = 0;
    if index < args.len() && MODES.contains(&args[index].as_str()) {
        options.mode = Some(args[index].clone());
        index += 1;
    }
    while index + 1 < args.len() {
        match args[index].as_str() {
            "--tab" => {
                options.tab = Some(args[index + 1].clone());
                index += 2;
            }
            "--pane" => {
                options.pane = Some(args[index + 1].clone());
                index += 2;
            }
            _ => bail!("{USAGE}"),
        }
    }
    if index != args.len() {
        bail!("{USAGE}");
    }
    Ok(options)
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = parse_args(&args)?;
    let Some(mode) = options.mode else {
        bail!("{USAGE}");
    };
    let path = std::env::var_os("HERDR_SOCKET_PATH")
        .map(PathBuf::from)
        .map_or_else(client::default_socket_path, Ok)?;
    let mut api = client::Client::new(path);
    let tab = match options.tab {
        Some(tab) => tab,
        None => pop::resolve_tab_id(&mut api).context("could not resolve the invoking tab")?,
    };
    match mode.as_str() {
        "even" | "horizontal" | "vertical" => pop::equalize(&mut api, &tab, &mode),
        "pop-right" => pop::pop_right(&mut api, &tab, options.pane.as_deref()),
        "pop-left" => pop::pop_left(&mut api, &tab, options.pane.as_deref()),
        "move-left" => pop::move_left(&mut api, &tab, options.pane.as_deref()),
        "move-right" => pop::move_right(&mut api, &tab, options.pane.as_deref()),
        "move-up" => pop::move_up(&mut api, &tab, options.pane.as_deref()),
        "move-down" => pop::move_down(&mut api, &tab, options.pane.as_deref()),
        _ => unreachable!("mode was validated against MODES"),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("even-layout: {error:#}");
            ExitCode::FAILURE
        }
    }
}
