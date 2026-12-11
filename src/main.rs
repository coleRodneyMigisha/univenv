//! the `univenv` command line
//! each subcommand is a thin layer over the library


use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use univenv::{human_bytes, names};
use univenv::home::{Home, unix_now};
use univenv::pod;


#[derive(Parser)]
#[command(name = "univenv", version, about = "One shared store of Python packages for every project")]
struct Cli {
    /// run as if started in this folder (like `git -C`)
    #[arg(short = 'C', long = "chdir", global = true, default_value = ".")]
    chdir: PathBuf, 
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    // list the packages installed in venv (or a site-packages folder)
    Scan { path: PathBuf},
    // create ~/univenv (store, archive, usage)
    Init,
    // show this project's pods, or with --pods every pod in store
    Ls {
        #[arg(long)]
        pods: bool
    }
}


fn main() -> Result<()> {
    let cli = Cli::parse();
    let home = Home::locate();
    let here = cli.chdir.canonicalize().with_context(|| format!("{} does not exist", cli.chdir.display()))?;

    match cli.command {
        Cmd::Scan { path } => {
            let path = here.join(path);
            let site = if path.join("pyvenv.cfg").exists() { univenv::venv::venv_site(&path)? } else { path };
            let python = site.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().replace("python", "")).unwrap_or_default();
            let (dists, problems) = univenv::distinfo::scan_site(&site)?;
            println!("{:<28} {:<14} {:<8} {:>9} modules", "packages", "version", "tag", "size");
            let mut total = 0;
            for d in &dists {
                let tag = if d.editable { "editable".to_string() } else { names::pod_tag(&d.tags, &python) };
                println!("{:<28} {:<14} {:<8} {:>9} {}", d.name, d.version, tag, human_bytes(d.size()), d.top_level_modules().join(" "));
                total += d.size();
            }
            for p in problems {
                println!("problem: {p}");
            }
            println!("{} packages, {}", dists.len(), human_bytes(total));
        }
        Cmd::Init => {
            home.init()?;
            println!("univenv home ready at {}", home.root.display());
        }
        Cmd::Ls { pods } => {
            let _ = pods; // the per project view arrives on Day 3, with projects
            let cfg = home.config()?;
            let now = unix_now();
            println!("{:<42} {:>9} {:>6}", "pod", "size", "idle");
            for m in pod::list(&home)? {
                let idle = (now - pod::last_used(&home, &m)) / 86_400;
                let flag = if idle >= cfg.warn_days as i64 { " <- archived soon" } else { "" };
                println!("{:<42} {:>9} {:>5}d{flag}", m.key().to_string(), human_bytes(m.size), 
                idle);
            }
        }
    }
    Ok(())
}