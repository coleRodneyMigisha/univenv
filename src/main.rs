//! The `univenv` command line. Each subcommand is a thin layer over the library.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use univenv::home::{Home, unix_now};
use univenv::pod;
use univenv::project::{self, Project, ProjectFile};
use univenv::{human_bytes, names};

#[derive(Parser)]
#[command(name = "univenv", version, about = "One shared store of Python packages for every project")]
struct Cli {
    /// Run as if started in this folder (like `git -C`).
    #[arg(short = 'C', long = "chdir", global = true, default_value = ".")]
    chdir: PathBuf,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the packages installed in a venv (or a site-packages folder).
    Scan { path: PathBuf },
    /// Create ~/univenv (store, archive, usage). Safe to run again.
    Init,
    /// Make a new project: univenv.toml plus an empty, thin .venv.
    New {
        dir: PathBuf,
        #[arg(long, default_value = "3.14")]
        python: String,
    },
    /// Add requirements (e.g. `requests>=2.30 rich`) and sync.
    Add {
        #[arg(required = true)]
        specs: Vec<String>,
        /// Allow uv to download (otherwise only uv's cache is used).
        #[arg(long)]
        online: bool,
    },
    /// Remove a requirement and sync (the pod stays in the store until it is dormant).
    Remove {
        name: String,
        #[arg(long)]
        online: bool,
    },
    /// Make the venv match univenv.toml.
    Sync {
        #[arg(long)]
        online: bool,
    },
    /// Show this project's pods, or with --pods every pod in the store.
    Ls {
        #[arg(long)]
        pods: bool,
    },
    /// Which projects use which versions of a package?
    Why { name: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let home = Home::locate();
    let here = cli.chdir.canonicalize().with_context(|| format!("{} does not exist", cli.chdir.display()))?;

    match cli.command {
        Cmd::Scan { path } => {
            let path = here.join(path);
            let site = if path.join("pyvenv.cfg").exists() { univenv::venv::venv_site(&path)? } else { path };
            let python = site.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().replace("python", ""))
                .unwrap_or_default();
            let (dists, problems) = univenv::distinfo::scan_site(&site)?;
            println!("{:<28} {:<14} {:<8} {:>9}  modules", "package", "version", "tag", "size");
            let mut total = 0;
            for d in &dists {
                let tag = if d.editable { "editable".to_string() } else { names::pod_tag(&d.tags, &python) };
                println!("{:<28} {:<14} {:<8} {:>9}  {}", d.name, d.version, tag, human_bytes(d.size()), d.top_level_modules().join(" "));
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
        Cmd::New { dir, python } => {
            let dir = here.join(dir);
            std::fs::create_dir_all(&dir)?;
            if dir.join(project::PROJECT_FILE).exists() {
                bail!("{} already has a {}", dir.display(), project::PROJECT_FILE);
            }
            let p = Project { dir: dir.canonicalize()?, file: ProjectFile { python, venv: ".venv".into(), requirements: vec![] } };
            p.save()?;
            project::sync(&home, &p, false)?;
            println!("new project {} (Python {}); next: univenv add <package>", p.dir.display(), p.file.python);
        }
        Cmd::Add { specs, online } => {
            let mut p = Project::find(&here)?;
            let old = p.file.clone();
            p.add_requirements(&specs);
            p.save()?;
            match project::sync(&home, &p, online) {
                Ok(r) => print_sync(&r),
                Err(e) => {
                    p.file = old; // put univenv.toml back as it was: a failed add changes nothing
                    p.save()?;
                    return Err(e);
                }
            }
        }
        Cmd::Remove { name, online } => {
            let mut p = Project::find(&here)?;
            if !p.remove_requirement(&name) {
                bail!("{name} is not in {}", p.dir.join(project::PROJECT_FILE).display());
            }
            p.save()?;
            print_sync(&project::sync(&home, &p, online)?);
        }
        Cmd::Sync { online } => print_sync(&project::sync(&home, &Project::find(&here)?, online)?),
        Cmd::Ls { pods } => {
            let cfg = home.config()?;
            let now = unix_now();
            let project = if pods { None } else { Project::find(&here).ok() };
            let all = pod::list(&home)?;
            let shown: Vec<_> = match &project {
                Some(p) => {
                    let lock = p.lock()?.unwrap_or_default();
                    println!("project {} (Python {})", p.dir.display(), lock.python);
                    all.into_iter().filter(|m| lock.pod.contains(&m.key())).collect()
                }
                None => all,
            };
            println!("{:<42} {:>9} {:>6}", "pod", "size", "idle");
            for m in &shown {
                let idle = (now - pod::last_used(&home, m)) / 86_400;
                let flag = if idle >= cfg.warn_days as i64 { "  <- archived soon" } else { "" };
                println!("{:<42} {:>9} {:>5}d{flag}", m.key().to_string(), human_bytes(m.size), idle);
            }
            if let Some(p) = &project {
                for key in p.lock()?.unwrap_or_default().pod {
                    if !key.dir(&home).exists() {
                        println!("{:<42} {:>9}  ARCHIVED: run `univenv restore`", key.to_string(), "");
                    }
                }
            }
        }
        Cmd::Why { name } => {
            let name = names::normalize(&name);
            let mut found = false;
            for dir in home.projects()? {
                if let Ok(Some(lock)) = Project::load(&dir).and_then(|p| p.lock()) {
                    for key in lock.pod.iter().filter(|k| k.name == name) {
                        println!("{:<20} {:<8} {}", key.version, key.tag, dir.display());
                        found = true;
                    }
                }
            }
            if !found {
                println!("no project uses {name}");
            }
        }
    }
    Ok(())
}

fn print_sync(r: &project::SyncReport) {
    println!("{} pods linked ({} new, {} shared)", r.pods.len(), r.created.len(), r.pods.len() - r.created.len());
    for k in &r.created {
        println!("  new pod: {k}");
    }
}
