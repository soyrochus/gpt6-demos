mod app;
mod scene;
mod workspace;
use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use constellation_formats as formats;
use std::path::{Path, PathBuf};
#[derive(Parser)]
#[command(version, about = "Constellation · native graph workbench")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Measure a fresh process to its second native frame.
    BenchStartup {
        path: Option<PathBuf>,
    },
    /// Measure 300 software-rendered pan or orbit frame intervals.
    BenchView {
        path: PathBuf,
        #[arg(long)]
        spatial: bool,
    },
    New,
    Open {
        path: Option<PathBuf>,
        #[arg(long)]
        read_only: bool,
        /// Open an existing graph, workspace or database for editing.
        #[arg(long, conflicts_with = "read_only", requires = "path")]
        writable: bool,
    },
    Validate {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    Convert {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, value_enum, default_value = "extended")]
        graphml_mode: XmlMode,
        #[arg(long)]
        force: bool,
    },
}
#[derive(Clone, Copy, ValueEnum)]
enum XmlMode {
    Extended,
    Portable,
}
fn output_format(path: &Path, portable: bool) -> Result<formats::Format> {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("graphml") => Ok(if portable {
            formats::Format::Portable
        } else {
            formats::Format::Extended
        }),
        Some("json" | "graphjson") => Ok(formats::Format::Native),
        _ => bail!("choose a .graphjson or .graphml destination"),
    }
}
fn run() -> Result<()> {
    let started = iced::time::Instant::now();
    let mut startup = false;
    let cli = Cli::parse();
    let mut bench = None;
    let (path, new, writable) = match cli.command {
        Some(Command::BenchStartup { path }) => {
            startup = true;
            (path, false, false)
        }
        Some(Command::BenchView { path, spatial }) => {
            formats::decode(&formats::read(&path)?)?;
            bench = Some(spatial);
            (Some(path), false, false)
        }
        Some(Command::Validate { path, json }) => {
            let result = formats::read(&path).and_then(|b| formats::decode(&b));
            let (g, f) = match result {
                Ok(g) => g,
                Err(e) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::json!({"valid":false,"error":format!("{e:#}")})
                        );
                    }
                    return Err(e);
                }
            };
            let report = serde_json::json!({"valid":true,"version":if f==formats::Format::Native || f==formats::Format::Extended {Some(1)}else{None},"format":format!("{f:?}"),"nodes":g.nodes.len(),"edges":g.edges.len()});
            if json {
                println!("{report}")
            } else {
                println!(
                    "{f:?}{} · {} nodes, {} edges",
                    if report["version"] == 1 { " v1" } else { "" },
                    g.nodes.len(),
                    g.edges.len()
                )
            }
            return Ok(());
        }
        Some(Command::Convert {
            input,
            output,
            graphml_mode,
            force,
        }) => {
            let (g, _) = formats::decode(&formats::read(&input)?)?;
            let b = formats::encode(
                &g,
                output_format(&output, matches!(graphml_mode, XmlMode::Portable))?,
            )?;
            let old = if force && output.try_exists()? {
                Some(formats::hash(&formats::read(&output)?))
            } else {
                None
            };
            formats::save(&output, &b, old)?;
            return Ok(());
        }
        Some(Command::Open { path, writable, .. }) => (path, false, writable),
        Some(Command::New) => (None, true, false),
        None => (None, false, false),
    };
    iced::daemon(
        move || {
            let mut app = app::App::boot(new);
            if let Some(p) = &path {
                app.open_at_startup(p, writable);
            }
            if bench.is_none() && !startup {
                app.load_preferences();
            }
            if startup {
                app.startup = Some((started, false));
            }
            if let Some(spatial) = bench {
                app.benchmark(spatial);
            }
            app::desktop::Desktop::boot(
                app,
                if bench.is_some() {
                    iced::Size::new(1440., 900.)
                } else {
                    iced::Size::new(1280., 820.)
                },
            )
        },
        app::desktop::Desktop::update,
        app::desktop::Desktop::view,
    )
    .title(app::desktop::Desktop::title)
    .theme(app::desktop::Desktop::theme)
    .subscription(app::desktop::Desktop::subscription)
    .run()
    .context("native window")?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(if e.downcast_ref::<std::io::Error>().is_some() {
            3
        } else if e.is::<iced::Error>() {
            4
        } else {
            2
        })
    }
}
