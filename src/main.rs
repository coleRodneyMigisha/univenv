//! the `univenv` command line
//! each subcommand is a thin layer over the library


use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use univenv::{human_bytes, names};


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
    Scan { path: PathBuf}
}


fn main() -> Result<()> {
    let cli = Cli::parse();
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
    }
    Ok(())
}