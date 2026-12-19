#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod brand;
mod ui;

use codex_sessions_view::{
    prices::{self, Prices},
    scan,
    summary::{Filter, Summary},
};
use std::{path::PathBuf, process::ExitCode};

fn start() -> Result<(), String> {
    let mut sessions = scan::default_root();
    let mut config = prices::default_path();
    let mut export = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!(
                "codex-sessions-view [--sessions DIR|FILE.jsonl] [--config prices.json] [--export FILE.csv]"
            );
            return Ok(());
        }
        let path = args
            .next()
            .map(PathBuf::from)
            .ok_or_else(|| format!("缺少路径 · {}", arg.to_string_lossy()))?;
        if arg == "--sessions" {
            sessions = scan::expand(&path);
        } else if arg == "--config" {
            config = scan::expand(&path);
        } else if arg == "--export" {
            export = Some(path);
        } else {
            return Err(format!("未知参数 · {}", arg.to_string_lossy()));
        }
    }
    if let Some(output) = export {
        let prices = Prices::load(&config)?;
        let report = scan::scan(&sessions, || false, |_, _| {}).map_err(|e| e.to_string())?;
        let summary = Summary::new(&report.sessions, &prices, &Filter::default());
        summary
            .export(&report.sessions, &prices.currency, &output)
            .map_err(|e| e.to_string())?;
        println!("{}", report.description());
        return Ok(());
    }
    let options = cpui::Options::new("Codex Session Ledger")
        .size(1340, 840)
        .min_size(820, 550)
        .centered()
        .locale(cpui::Locale::zh_cn())
        .appearance(cpui::Appearance::Light)
        .theme(ui::theme())
        .icon(ui::logo());
    cpui::run(options, ui::Ledger::new(sessions, config)).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
