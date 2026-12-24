//! The `univenv` command line. Each subcommand is a thin layer over the library.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use univenv::home::{Home, unix_now};
use univenv::pod::{self, PodKey};
use univenv::project::{self, Project, ProjectFile};
use univenv::lang::{self, Lang};
use univenv::template::{self, Vars};
use univenv::{adopt, doctor, dormant, gc, human_bytes, javaproj, jsproj, names, rproj, rustproj, start, tracked};

#[derive(Parser)]
#[command(name = "univenv", version, about = "One shared store for every project: Python, JavaScript, Java, R, Rust, and templates")]
struct Cli {
    /// Run as if started in this folder (like `git -C`).
    #[arg(short = 'C', long = "chdir", global = true, default_value = ".")]
    chdir: PathBuf,
    /// The project's language, when univenv should not guess it from the files (python, javascript, rust, java, r).
    #[arg(long, global = true)]
    lang: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the packages installed in a venv (or a site-packages folder).
    Scan { path: PathBuf },
    /// Create ~/univenv (store, archive, usage). Safe to run again.
    Init,
    /// Make a new project: Python (univenv.toml + a thin .venv) or JavaScript (package.json).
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
        /// Java: a library only the tests need (e.g. JUnit).
        #[arg(long)]
        test: bool,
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
    /// Python: convert a normal venv into a thin one. JavaScript/Rust: start tracking the project
    /// (--convert: move an npm project to pnpm and univenv's store, with automatic rollback).
    Adopt {
        path: PathBuf,
        /// Only show what would happen and how much space it would save.
        #[arg(long)]
        dry_run: bool,
        /// JavaScript: convert from npm to pnpm (needs --online unless the store has every package).
        #[arg(long)]
        convert: bool,
        #[arg(long)]
        online: bool,
    },
    /// Show this project's pods; --pods every pod; --tracked the JavaScript and Rust projects; --pins the pinned ones.
    Ls {
        #[arg(long)]
        pods: bool,
        #[arg(long)]
        tracked: bool,
        #[arg(long)]
        pins: bool,
    },
    /// Which projects use which versions of a package?
    Why { name: String },
    /// Warn about pods idle for 25 days, archive those idle for 30.
    Gc {
        #[arg(long)]
        dry_run: bool,
        /// No desktop notification (for scripts).
        #[arg(long)]
        quiet: bool,
    },
    /// Bring archived pods back: the given ones, or every one a project needs.
    Restore { keys: Vec<String> },
    /// Delete archives older than N days for good.
    Purge {
        #[arg(long, default_value_t = 90)]
        older_than_days: u64,
    },
    /// Check everything is consistent; --verify also checks every file's hash.
    Doctor {
        #[arg(long)]
        verify: bool,
    },
    /// Disk space: the store, the archives, and what separate venvs would need.
    Stats,
    /// Stop tracking a project folder (e.g. after deleting it).
    Forget { dir: PathBuf },
    /// Never clean this JavaScript/Rust project, however long it is idle.
    Pin {
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Undo `pin`.
    Unpin {
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Start a new project here from a template (asks which one).
    Start {
        /// Use this template (e.g. python/ml-train) instead of asking.
        #[arg(long)]
        template: Option<String>,
        /// Project name (default: the folder's name).
        #[arg(long)]
        name: Option<String>,
        /// Add the template around files already in the folder (never overwrites any).
        #[arg(long)]
        force: bool,
        #[arg(long, default_value = "3.14")]
        python: String,
        /// Allow downloading the template's packages.
        #[arg(long)]
        online: bool,
    },
    /// Java: compile (every warning an error) and run the `main` class from jars.toml.
    Run {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Java: compile the program and its tests, then run the tests with JUnit.
    Test {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// List, show or save project templates (~/univenv/templates).
    Template {
        #[command(subcommand)]
        action: TemplateCmd,
    },
}

#[derive(Subcommand)]
enum TemplateCmd {
    /// Every template, with its description.
    List,
    /// A template's settings and files.
    Show { id: String },
    /// Turn this project into a template called ID (e.g. python/my-ml).
    Save {
        id: String,
        #[arg(long, default_value = "my template")]
        description: String,
        /// Replace an existing template with that ID.
        #[arg(long)]
        force: bool,
        /// The project's name as used in its code, when it differs from the folder's name
        /// (e.g. --name otuuse): this name becomes {{name}}/{{module}}/{{package}}.
        #[arg(long)]
        name: Option<String>,
    },
}

/// The language of the project at `here` (from --lang, or the nearest marker file) and its folder.
fn project_lang(here: &std::path::Path, forced: Option<&str>) -> Result<Option<(PathBuf, Lang)>> {
    if let Some(l) = forced {
        let lang = Lang::parse(l).with_context(|| format!("unknown language {l:?} (python, javascript, rust, java, r)"))?;
        let dir = lang::find_project(here).map(|(d, _)| d).unwrap_or_else(|| here.to_path_buf());
        return Ok(Some((dir, lang)));
    }
    Ok(lang::find_project(here))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let home = Home::locate();
    let here = cli.chdir.canonicalize().with_context(|| format!("{} does not exist", cli.chdir.display()))?;

    // one univenv at a time changes things (`start` locks after its question, `run` and `test` while syncing)
    let changes = !matches!(cli.command, Cmd::Scan { .. } | Cmd::Ls { .. } | Cmd::Why { .. } | Cmd::Stats | Cmd::Doctor { .. }
        | Cmd::Run { .. } | Cmd::Test { .. } | Cmd::Start { .. } | Cmd::Gc { dry_run: true, .. } | Cmd::Adopt { dry_run: true, .. }
        | Cmd::Template { action: TemplateCmd::List | TemplateCmd::Show { .. } });
    let _lock = changes.then(|| home.lock()).transpose()?;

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
            let templates = template::root(&home);
            if !templates.exists() {
                std::fs::create_dir_all(&templates)?;
                let _ = std::process::Command::new("git").args(["init", "-q"]).current_dir(&templates).status();
            }
            println!("univenv home ready at {} (templates: {})", home.root.display(), templates.display());
        }
        Cmd::New { dir, .. } if cli.lang.as_deref().and_then(Lang::parse) == Some(Lang::Java) => {
            let dir = here.join(dir);
            std::fs::create_dir_all(&dir)?;
            let dir = dir.canonicalize()?;
            javaproj::new_project(&dir, None)?;
            tracked::track(&home, &dir, Lang::Java)?;
            println!("new Java project {}; next: univenv add group:artifact:version", dir.display());
        }
        Cmd::New { dir, .. } if cli.lang.as_deref().and_then(Lang::parse) == Some(Lang::R) => {
            let dir = here.join(dir);
            std::fs::create_dir_all(&dir)?;
            let dir = dir.canonicalize()?;
            rproj::new_project(&home, &dir)?;
            tracked::track(&home, &dir, Lang::R)?;
            println!("new R project {}; next: Rscript -e 'renv::init()' (packages are shared through {})",
                     dir.display(), rproj::cache_dir(&home).display());
        }
        Cmd::New { dir, .. } if cli.lang.as_deref().and_then(Lang::parse) == Some(Lang::Javascript) => {
            let dir = here.join(dir);
            std::fs::create_dir_all(&dir)?;
            let dir = dir.canonicalize()?;
            if dir.join("package.json").symlink_metadata().is_ok() {
                bail!("{} already has a package.json", dir.display());
            }
            let n = lang::names(&dir.file_name().unwrap_or_default().to_string_lossy());
            std::fs::write(dir.join("package.json"), jsproj::package_json(&n.package))?;
            tracked::track(&home, &dir, Lang::Javascript)?;
            println!("new JavaScript project {}; next: univenv add <package>", dir.display());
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
        Cmd::Add { specs, online, test } if java_dir(&here, cli.lang.as_deref())?.is_some() => {
            let dir = java_dir(&here, cli.lang.as_deref())?.unwrap_or_default();
            print_java_sync(&javaproj::add(&home, &dir, &specs, test, online)?);
            tracked::track(&home, &dir, Lang::Java)?;
        }
        Cmd::Add { test: true, .. } => bail!("--test is for Java projects (jars.toml)"),
        Cmd::Add { specs, online, .. } if !is_python(&here, cli.lang.as_deref())? => {
            let (dir, l) = other_project(&here, cli.lang.as_deref())?;
            let mut args = vec!["add"];
            args.extend(specs.iter().map(String::as_str));
            jsproj::pnpm(&home, &dir, &args, online)?;
            tracked::track(&home, &dir, l)?;
        }
        Cmd::Add { specs, online, .. } => {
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
        Cmd::Remove { name, online } if java_dir(&here, cli.lang.as_deref())?.is_some() => {
            let dir = java_dir(&here, cli.lang.as_deref())?.unwrap_or_default();
            if !javaproj::remove(&dir, &name)? {
                bail!("{name} is not in {}", dir.join(javaproj::FILE).display());
            }
            print_java_sync(&javaproj::sync(&home, &dir, online)?);
        }
        Cmd::Remove { name, online } if !is_python(&here, cli.lang.as_deref())? => {
            let (dir, _) = other_project(&here, cli.lang.as_deref())?;
            jsproj::pnpm(&home, &dir, &["remove", &name], online)?;
        }
        Cmd::Remove { name, online } => {
            let mut p = Project::find(&here)?;
            if !p.remove_requirement(&name) {
                bail!("{name} is not in {}", p.dir.join(project::PROJECT_FILE).display());
            }
            p.save()?;
            print_sync(&project::sync(&home, &p, online)?);
        }
        Cmd::Sync { online } if java_dir(&here, cli.lang.as_deref())?.is_some() => {
            let dir = java_dir(&here, cli.lang.as_deref())?.unwrap_or_default();
            print_java_sync(&javaproj::sync(&home, &dir, online)?);
            tracked::track(&home, &dir, Lang::Java)?;
        }
        Cmd::Sync { online } if !is_python(&here, cli.lang.as_deref())? => {
            let (dir, l) = other_project(&here, cli.lang.as_deref())?;
            jsproj::pnpm(&home, &dir, &["install"], online)?;
            tracked::track(&home, &dir, l)?;
        }
        Cmd::Sync { online } => print_sync(&project::sync(&home, &Project::find(&here)?, online)?),
        Cmd::Adopt { path, dry_run, convert, online } if !here.join(&path).join("pyvenv.cfg").exists() => {
            let dir = here.join(&path).canonicalize().with_context(|| format!("{} does not exist", path.display()))?;
            let l = match cli.lang.as_deref() {
                Some(s) => Lang::parse(s).with_context(|| format!("unknown language {s:?}"))?,
                None => lang::detect(&dir).with_context(|| format!("{} is not a venv, and has no package.json or Cargo.toml", dir.display()))?,
            };
            match l {
                Lang::Python => bail!("for Python, adopt the venv folder itself: univenv adopt {}/.venv", path.display()),
                Lang::Javascript if convert => {
                    if dry_run {
                        println!("would convert {} to pnpm (node_modules now {})", dir.display(), human_bytes(tracked::dir_size(&dir.join("node_modules"))));
                    } else {
                        let r = jsproj::convert(&home, &dir, online)?;
                        tracked::track(&home, &dir, l)?;
                        println!("converted {} to pnpm{}: the old node_modules ({}) is gone; packages now come from univenv's store",
                                 dir.display(), if r.imported_lockfile { " (versions kept from package-lock.json)" } else { "" },
                                 human_bytes(r.old_node_modules));
                    }
                }
                _ => {
                    if !dry_run {
                        tracked::track(&home, &dir, l)?;
                    }
                    let what = l.cleanable();
                    println!("{} {} ({l}): its {what} is cleaned after {} idle days",
                             if dry_run { "would track" } else { "tracking" }, dir.display(), home.config()?.archive_days);
                    if l == Lang::R && !dry_run && !rproj::use_cache(&home, &dir)? {
                        println!("  your .Renviron stays as it is; to share packages, add RENV_PATHS_CACHE=\"{}\" to it",
                                 rproj::cache_dir(&home).display());
                    }
                    if l == Lang::Javascript && !dormant::is_pnpm_managed(&dir) {
                        println!("  npm project: univenv will only warn; `univenv adopt --convert --online` lets it clean safely");
                    }
                }
            }
        }
        Cmd::Adopt { path, dry_run, .. } => {
            let r = adopt::adopt(&home, &here.join(path), dry_run)?;
            for (key, size, shared) in &r.pods {
                println!("  {:<45} {:>9}  {}", key.to_string(), human_bytes(*size), if *shared { "already in store" } else { "new pod" });
            }
            for s in &r.skipped {
                println!("  skipped: {s}");
            }
            let verb = if dry_run { "would free" } else { "freed" };
            println!("{verb} {} in the venv; the store grows by {}; net saving {}",
                     human_bytes(r.freed), human_bytes(r.stored), human_bytes(r.freed - r.stored));
        }
        Cmd::Ls { tracked: show_tracked, pins, .. } if show_tracked || pins => {
            let cfg = home.config()?;
            let now = unix_now();
            println!("{:<52} {:<10} {:>9} {:>6}", "project", "language", "size", "idle");
            for t in tracked::list(&home)?.into_iter().filter(|t| !pins || t.pinned) {
                let folder = t.lang.cleanable();
                let size = if t.lang == Lang::R { rproj::library_size(&t.path) } else { tracked::dir_size(&t.path.join(folder)) };
                let idle = (now - tracked::last_used(&t)) / 86_400;
                let flag = if t.pinned { "  pinned" } else if idle >= cfg.warn_days as i64 && size > 0 { "  <- cleaned soon" } else { "" };
                println!("{:<52} {:<10} {:>9} {:>5}d{flag}", t.path.display(), t.lang.to_string(), human_bytes(size), idle);
            }
        }
        Cmd::Ls { pods, .. } => {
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
        Cmd::Gc { dry_run, quiet } => {
            let cfg = home.config()?;
            let plan = gc::plan(&home, &cfg, unix_now())?;
            for a in &plan.warn {
                println!("warn: {} idle {} days, archived in {} days",
                         a.manifest.key(), a.idle_days, cfg.archive_days as i64 - a.idle_days);
            }
            let mut saved = 0;
            let mut failed = 0; // one pod or project that cannot be cleaned must not stop the others
            for a in &plan.archive {
                let key = a.manifest.key();
                if dry_run {
                    println!("would archive: {key} (idle {} days, {})", a.idle_days, human_bytes(a.manifest.size));
                } else {
                    let compressed = match gc::archive_pod(&home, &key) {
                        Ok(n) => n,
                        Err(e) => {
                            println!("could not archive {key}: {e:#}");
                            failed += 1;
                            continue;
                        }
                    };
                    saved += a.manifest.size.saturating_sub(compressed);
                    println!("archived: {key} ({} -> {})", human_bytes(a.manifest.size), human_bytes(compressed));
                }
            }
            if !dry_run && !quiet && (!plan.warn.is_empty() || !plan.archive.is_empty()) {
                let body = format!("{} package(s) archived (saved {}), {} more will be archived within {} days. `univenv ls --pods` for details.",
                                   plan.archive.len(), human_bytes(saved), plan.warn.len(), cfg.archive_days - cfg.warn_days);
                let _ = std::process::Command::new("notify-send").args(["--app-name=univenv", "univenv", &body]).status();
            }
            let mut others = 0;
            for t in tracked::list(&home)? {
                if !t.path.is_dir() {
                    println!("missing: {} (gone? `univenv forget` it)", t.path.display());
                    continue;
                }
                let folder = t.lang.cleanable();
                let facts = dormant::Facts {
                    idle_days: (unix_now() - tracked::last_used(&t)) / 86_400,
                    removable: if t.lang == Lang::R { rproj::library_size(&t.path) } else { tracked::dir_size(&t.path.join(folder)) },
                    pnpm_managed: dormant::is_pnpm_managed(&t.path),
                };
                match dormant::decide(&t, &facts, cfg.warn_days, cfg.archive_days) {
                    None => {}
                    Some(dormant::Action::Warn { days_left }) => {
                        others += 1;
                        println!("warn: {} idle {} days, its {folder} ({}) is cleaned in {days_left} days",
                                 t.path.display(), facts.idle_days, human_bytes(facts.removable));
                    }
                    Some(dormant::Action::WarnOnly(why)) => {
                        others += 1;
                        println!("idle {} days, not cleaned: {} ({why})", facts.idle_days, t.path.display());
                    }
                    Some(dormant::Action::Clean) if dry_run => {
                        others += 1;
                        println!("would clean: {} ({folder}, {})", t.path.display(), human_bytes(facts.removable));
                    }
                    Some(dormant::Action::Clean) => {
                        others += 1;
                        let result = match t.lang {
                            Lang::Rust => rustproj::clean(&t.path),
                            Lang::R => rproj::clean(&t.path),
                            _ => std::fs::remove_dir_all(t.path.join(folder)).map(|()| facts.removable).map_err(Into::into),
                        };
                        match result {
                            Ok(freed) => println!("cleaned: {} ({folder}, {} freed; `univenv restore` there brings it back)", t.path.display(), human_bytes(freed)),
                            Err(e) => {
                                println!("could not clean {} ({folder}): {e:#}", t.path.display());
                                failed += 1;
                            }
                        }
                    }
                }
            }
            if plan.warn.is_empty() && plan.archive.is_empty() && others == 0 {
                println!("nothing dormant");
            }
            if failed > 0 {
                bail!("{failed} could not be cleaned (see above)");
            }
        }
        Cmd::Restore { keys } if keys.is_empty() && !is_python(&here, cli.lang.as_deref()).unwrap_or(true) => {
            let (dir, l) = project_lang(&here, cli.lang.as_deref())?.context("no project here")?;
            if l == Lang::Java {
                print_java_sync(&javaproj::sync(&home, &dir, false)?);
                println!("restored {}/lib from univenv's jar store; out/ is rebuilt by the next `univenv run` or `univenv test`", dir.display());
            } else if l == Lang::R {
                rproj::restore(&home, &dir)?;
                println!("restored {}/renv/library from univenv's renv cache", dir.display());
            } else if l == Lang::Rust {
                println!("Rust: `cargo build` in {} rebuilds target/ (offline: the crates are in ~/.cargo/registry)", dir.display());
            } else {
                jsproj::pnpm(&home, &dir, &["install"], false)?;
                println!("restored {}/node_modules from univenv's pnpm store", dir.display());
            }
        }
        Cmd::Restore { keys } => {
            let wanted: Vec<PodKey> = if keys.is_empty() {
                let mut all = Vec::new();
                for dir in home.projects()? {
                    if let Ok(Some(lock)) = Project::load(&dir).and_then(|p| p.lock()) {
                        all.extend(lock.pod.into_iter().filter(|k| !k.dir(&home).exists()));
                    }
                }
                all.sort();
                all.dedup();
                all
            } else {
                keys.iter().map(|k| PodKey::parse(k).with_context(|| format!("{k:?} is not name==version==tag"))).collect::<Result<_>>()?
            };
            if wanted.is_empty() {
                println!("nothing to restore");
            }
            for key in wanted {
                gc::restore_pod(&home, &key)?;
                println!("restored {key}");
            }
            if keys.is_empty() {
                // rebuild each venv's links from its lock (no network): this also builds package folders shared by several pods
                for dir in home.projects()? {
                    if let Ok(project) = Project::load(&dir)
                        && let Ok(Some(lock)) = project.lock()
                        && lock.pod.iter().all(|k| k.dir(&home).exists())
                        && project.venv().exists()
                    {
                        univenv::project::link(&home, &project.venv(), &lock.pod)?;
                    }
                }
            }
        }
        Cmd::Purge { older_than_days } => {
            let gone = gc::purge(&home, older_than_days, unix_now())?;
            let total: u64 = gone.iter().map(|g| g.1).sum();
            for (key, size) in &gone {
                println!("deleted archive {key} ({})", human_bytes(*size));
            }
            println!("purged {} archive(s), {}", gone.len(), human_bytes(total));
        }
        Cmd::Doctor { verify } => {
            let mut problems = doctor::doctor(&home, verify)?;
            let tracked_all = tracked::list(&home)?;
            for t in &tracked_all {
                if !t.path.is_dir() {
                    problems.push(format!("tracked project {} no longer exists: `univenv forget {}`", t.path.display(), t.path.display()));
                }
            }
            if tracked_all.iter().any(|t| t.lang == Lang::Javascript)
                && std::process::Command::new(jsproj::pnpm_program(&home)).arg("--version").output().map(|o| !o.status.success()).unwrap_or(true)
            {
                problems.push(format!("pnpm not found ({}); night 3 installs it into ~/univenv/pnpm", jsproj::pnpm_program(&home).display()));
            }
            if tracked_all.iter().any(|t| t.lang == Lang::Java) {
                for (tool, arg) in [("java", "-version"), ("javac", "-version")] {
                    if std::process::Command::new(tool).arg(arg).output().map(|o| !o.status.success()).unwrap_or(true) {
                        problems.push(format!("{tool} not found: Java projects need a JDK (sudo apt install openjdk-25-jdk)"));
                    }
                }
                let cs = javaproj::cs_program(&home);
                if std::process::Command::new(&cs).arg("version").output().map(|o| !o.status.success()).unwrap_or(true) {
                    problems.push(format!("Coursier not found ({}); part 3's night 1 installs it into ~/univenv/coursier", cs.display()));
                }
                for t in tracked_all.iter().filter(|t| t.lang == Lang::Java && t.path.is_dir()) {
                    match javaproj::load_lock(&t.path) {
                        Ok(Some(lock)) => {
                            for j in &lock.jar {
                                let c = javaproj::Coord::parse(&j.coord)?;
                                let stored = javaproj::store_path(&home, &c, &j.file);
                                if !stored.exists() {
                                    problems.push(format!("{}: {} is missing from the jar store (`univenv sync` there)", t.path.display(), j.coord));
                                } else if verify && javaproj::file_sha256(&stored)? != j.sha256 {
                                    problems.push(format!("{} does not match its sha256 in {}", stored.display(), t.path.join(javaproj::LOCK).display()));
                                }
                            }
                        }
                        Ok(None) => problems.push(format!("{} has no {} yet: `univenv sync` there", t.path.display(), javaproj::LOCK)),
                        Err(e) => problems.push(format!("{}: {e}", t.path.display())),
                    }
                }
            }
            for bad in template::list(&home)?.1 {
                problems.push(format!("template {bad}"));
            }
            if problems.is_empty() {
                println!("all good");
            }
            for p in &problems {
                println!("- {p}");
            }
            if !problems.is_empty() {
                std::process::exit(1);
            }
        }
        Cmd::Stats => {
            let s = doctor::stats(&home)?;
            println!("store      {} pods, {}", s.pods, human_bytes(s.store_bytes));
            println!("archive    {} archives, {}", s.archives, human_bytes(s.archive_bytes));
            println!("projects   {} using the store", s.projects);
            println!("without univenv, those projects would need {}", human_bytes(s.without_univenv));
            if s.without_univenv > s.store_bytes {
                println!("saving     {}", human_bytes(s.without_univenv - s.store_bytes));
            }
            let all = tracked::list(&home)?;
            let js: Vec<_> = all.iter().filter(|t| t.lang == Lang::Javascript).collect();
            let rs: Vec<_> = all.iter().filter(|t| t.lang == Lang::Rust).collect();
            if !js.is_empty() {
                let nm: u64 = js.iter().map(|t| tracked::dir_size(&t.path.join("node_modules"))).sum();
                println!("javascript {}; pnpm store {}; their node_modules would be {} as separate copies",
                         plural(js.len(), "project"), human_bytes(tracked::dir_size(&jsproj::store_dir(&home))), human_bytes(nm));
            }
            let jv: Vec<_> = all.iter().filter(|t| t.lang == Lang::Java).collect();
            if !jv.is_empty() {
                let (jars, bytes) = javaproj::store_stats(&home);
                let separate: u64 = jv.iter().map(|t| tracked::dir_size(&t.path.join("lib"))).sum();
                println!("java       {}; jar store {jars} jars, {}; their lib/ folders would be {} as separate copies",
                         plural(jv.len(), "project"), human_bytes(bytes), human_bytes(separate));
            }
            let rr: Vec<_> = all.iter().filter(|t| t.lang == Lang::R).collect();
            if !rr.is_empty() {
                let separate: u64 = rr.iter().map(|t| rproj::library_size(&t.path)).sum();
                println!("r          {}; renv cache {}; their renv/library folders take {}",
                         plural(rr.len(), "project"), human_bytes(tracked::dir_size(&rproj::cache_dir(&home))), human_bytes(separate));
            }
            if !rs.is_empty() {
                let tg: u64 = rs.iter().map(|t| tracked::dir_size(&t.path.join("target"))).sum();
                println!("rust       {}; target/ folders {}", plural(rs.len(), "project"), human_bytes(tg));
            }
        }
        Cmd::Forget { dir } => {
            let dir = here.join(dir);
            let dir = dir.canonicalize().unwrap_or(dir);
            home.register(&dir, false)?;
            tracked::untrack(&home, &dir)?;
            println!("forgot {}", dir.display());
        }
        Cmd::Pin { dir } => pin(&home, &here.join(dir), true)?,
        Cmd::Unpin { dir } => pin(&home, &here.join(dir), false)?,
        Cmd::Start { template: chosen, name, force, python, online } => {
            run_start(&home, &here, cli.lang.as_deref(), chosen, name, force, &python, online)?
        }
        Cmd::Template { action } => run_template(&home, &here, action)?,
        Cmd::Run { args } => {
            let dir = java_dir(&here, cli.lang.as_deref())?.context("`univenv run` is for Java projects: no jars.toml here or above")?;
            std::process::exit(javaproj::run(&home, &dir, &args)?);
        }
        Cmd::Test { args } => {
            let dir = java_dir(&here, cli.lang.as_deref())?.context("`univenv test` is for Java projects: no jars.toml here or above")?;
            std::process::exit(javaproj::test(&home, &dir, &args)?);
        }
    }
    Ok(())
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// The Java project at or above `here`, if that is what this is.
fn java_dir(here: &std::path::Path, forced: Option<&str>) -> Result<Option<PathBuf>> {
    Ok(match project_lang(here, forced)? {
        Some((dir, Lang::Java)) => Some(dir),
        _ => None,
    })
}

fn print_java_sync(r: &javaproj::SyncReport) {
    if r.resolved {
        println!("resolved jars.toml with Coursier; wrote {}", javaproj::LOCK);
    }
    for c in &r.fetched {
        println!("  put back in the store: {c}");
    }
    println!("lib/: {} linked from the jar store", plural(r.linked, "jar"));
}

fn is_python(here: &std::path::Path, forced: Option<&str>) -> Result<bool> {
    Ok(matches!(project_lang(here, forced)?, None | Some((_, Lang::Python))))
}

/// The JavaScript project at `here` (Rust has no packages for univenv to add).
fn other_project(here: &std::path::Path, forced: Option<&str>) -> Result<(PathBuf, Lang)> {
    match project_lang(here, forced)? {
        Some((dir, Lang::Javascript)) => Ok((dir, Lang::Javascript)),
        Some((dir, Lang::R)) => bail!("{} is an R project: use renv::install() or renv::remove() in R; univenv shares renv's cache and cleans renv/library when idle", dir.display()),
        Some((dir, Lang::Rust)) => bail!("{} is a Rust project: use `cargo add`; univenv only cleans its target/ when idle", dir.display()),
        _ => bail!("no JavaScript project here"),
    }
}

fn pin(home: &Home, dir: &std::path::Path, on: bool) -> Result<()> {
    let dir = dir.canonicalize().with_context(|| format!("{} does not exist", dir.display()))?;
    if !tracked::set_pinned(home, &dir, on)? {
        bail!("{} is not tracked (pins are for JavaScript and Rust projects: `univenv adopt {}` first)", dir.display(), dir.display());
    }
    println!("{} {}", if on { "pinned" } else { "unpinned" }, dir.display());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_start(home: &Home, here: &std::path::Path, lang_arg: Option<&str>, chosen: Option<String>, name: Option<String>,
             force: bool, python: &str, online: bool) -> Result<()> {
    start::check_empty(here, force)?;
    let (all, bad) = template::list(home)?;
    for b in bad {
        eprintln!("skipping broken template {b}");
    }
    let t = match chosen {
        Some(id) => all.iter().find(|t| t.id == id).with_context(|| format!("no template {id:?} (see `univenv template list`)"))?,
        None => {
            let lang = lang_arg.map(|l| Lang::parse(l).with_context(|| format!("unknown language {l:?}"))).transpose()?;
            start::choose(&start::offer(&all, lang), &mut std::io::stdin().lock(), &mut std::io::stdout())?
        }
    };
    let _lock = home.lock()?;
    let display = name.unwrap_or_else(|| here.file_name().unwrap_or_default().to_string_lossy().to_string());
    let vars = Vars { names: lang::names(&display), year: start::year_of(unix_now()).to_string(), author: start::author() };
    let (written, skipped) = template::instantiate(t, here, &vars)?;
    println!("{}: {} files from {}{}", here.display(), written.len(), t.id,
             if skipped.is_empty() { String::new() } else { format!(" ({} kept as they were)", skipped.len()) });
    let mut later = Vec::new();
    for part in &t.file.parts {
        let dir = here.join(&part.dir);
        std::fs::create_dir_all(&dir)?;
        let dir = dir.canonicalize()?;
        match part.language {
            Lang::Python => {
                let mut p = Project { dir: dir.clone(), file: ProjectFile { python: python.into(), venv: ".venv".into(), requirements: vec![] } };
                p.save()?;
                project::sync(home, &p, false)?; // the empty venv first: that never needs the internet
                // One package at a time: offline, an ML template's torch may be missing, and that
                // must not stop pytest (and the smoke test) from being installed.
                let mut missing = Vec::new();
                for pkg in &part.packages {
                    let before = p.file.clone();
                    p.add_requirements(std::slice::from_ref(pkg));
                    p.save()?;
                    if project::sync(home, &p, online).is_err() {
                        p.file = before;
                        p.save()?;
                        missing.push(pkg.clone());
                    }
                }
                let have = part.packages.len() - missing.len();
                if !part.packages.is_empty() {
                    println!("  {} (python): {have} of {} packages installed", part.dir, part.packages.len());
                }
                if !missing.is_empty() {
                    // Listed in univenv.toml anyway, so `univenv sync --online` finishes the job.
                    p.add_requirements(&missing);
                    p.save()?;
                    later.push(format!("cd {} && univenv sync --online    (not available offline: {})", dir.display(), missing.join(" ")));
                }
            }
            Lang::Javascript => {
                if dir.join("package.json").symlink_metadata().is_err() {
                    std::fs::write(dir.join("package.json"), jsproj::package_json(&vars.names.package))?;
                }
                tracked::track(home, &dir, Lang::Javascript)?;
                let listed = std::fs::read_to_string(dir.join("package.json")).unwrap_or_default();
                if listed.contains("\"dependencies\"") || listed.contains("\"devDependencies\"") {
                    // A saved template: package.json already says which versions; install exactly those.
                    match jsproj::pnpm(home, &dir, &["install"], online) {
                        Ok(()) => println!("  {} (javascript): packages from package.json installed", part.dir),
                        Err(_) => later.push(format!("cd {} && univenv sync --online", dir.display())),
                    }
                } else if !part.packages.is_empty() {
                    let mut args = vec!["add"];
                    args.extend(part.packages.iter().map(String::as_str));
                    // All at once (fast); if that fails, one at a time, so what is in the store still arrives.
                    let missing: Vec<&String> = if jsproj::pnpm(home, &dir, &args, online).is_ok() {
                        vec![]
                    } else {
                        part.packages.iter().filter(|pk| jsproj::pnpm(home, &dir, &["add", pk.as_str()], online).is_err()).collect()
                    };
                    println!("  {} (javascript): {} of {} packages installed", part.dir, part.packages.len() - missing.len(), part.packages.len());
                    if !missing.is_empty() {
                        let m: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
                        later.push(format!("cd {} && univenv add {} --online", dir.display(), m.join(" ")));
                    }
                }
            }
            Lang::Rust => tracked::track(home, &dir, Lang::Rust)?,
            Lang::R => {
                rproj::use_cache(home, &dir)?;
                tracked::track(home, &dir, Lang::R)?;
            }
            Lang::Java => {
                if !dir.join(javaproj::FILE).exists() {
                    javaproj::new_project(&dir, None)?;
                }
                tracked::track(home, &dir, Lang::Java)?;
                let result = if part.packages.is_empty() {
                    javaproj::sync(home, &dir, online)
                } else {
                    javaproj::add(home, &dir, &part.packages, false, online)
                };
                match result {
                    Ok(r) => println!("  {} (java): {} in lib/", part.dir, plural(r.linked, "jar")),
                    Err(_) => later.push(format!("cd {} && univenv sync --online", dir.display())),
                }
            }
        }
    }
    if !here.join(".git").exists() {
        std::process::Command::new("git").args(["init", "-q"]).current_dir(here).status().context("cannot run git")?;
    }
    if !later.is_empty() {
        println!("\nnot available offline yet; when you are online, run:");
        for l in &later {
            println!("  {l}");
        }
    }
    if !t.file.next_steps.trim().is_empty() {
        println!("\nnext:\n{}", template::render(t.file.next_steps.trim_end(), &vars));
    }
    println!("\ngit is set up; your first commit is yours: git add -A && git commit -m \"Start {}\"", vars.names.name);
    Ok(())
}

fn run_template(home: &Home, here: &std::path::Path, action: TemplateCmd) -> Result<()> {
    match action {
        TemplateCmd::List => {
            let (all, bad) = template::list(home)?;
            println!("templates in {}", template::root(home).display());
            for t in &all {
                let langs: Vec<String> = t.file.parts.iter().map(|p| p.language.to_string()).collect();
                println!("  {:<22} {:<20} {}", t.id, langs.join("+"), t.file.description);
            }
            for b in bad {
                println!("  BROKEN {b}");
            }
            if all.is_empty() {
                println!("  (none yet: night 6 adds the samples)");
            }
        }
        TemplateCmd::Show { id } => {
            let dir = template::root(home).join(&id);
            let t = template::load(&dir, &id)?;
            println!("{}\n{}\n", t.id, std::fs::read_to_string(dir.join(template::TEMPLATE_FILE))?);
            for e in walkdir::WalkDir::new(&dir).min_depth(1).sort_by_file_name().into_iter().flatten() {
                let rel = e.path().strip_prefix(&dir)?;
                if e.file_type().is_file() && rel != std::path::Path::new(template::TEMPLATE_FILE) {
                    println!("  {}", rel.display());
                }
            }
        }
        TemplateCmd::Save { id, description, force, name } => {
            if id.split('/').count() != 2 || id.split('/').any(|s| s.is_empty() || s.starts_with('.')) {
                bail!("a template id is GROUP/KIND, e.g. python/my-ml");
            }
            let dest = template::root(home).join(&id);
            if !force && dest.exists() {
                bail!("{} already exists (use --force to replace it)", dest.display());
            }
            let src = lang::find_project(here).map(|(d, _)| d).unwrap_or_else(|| here.to_path_buf());
            let src = if template::guess_parts(here).len() > 1 { here.to_path_buf() } else { src };
            let n = lang::names(&name.unwrap_or_else(|| src.file_name().unwrap_or_default().to_string_lossy().to_string()));
            // build the new one beside the old: only a finished template replaces it (and `src` may BE the old one)
            let fresh = dest.with_file_name(format!(".saving-{}", std::process::id()));
            let r = template::save(&src, &fresh, &n, &description).inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&fresh);
            })?;
            if dest.exists() {
                std::fs::remove_dir_all(&dest)?;
            }
            std::fs::rename(&fresh, &dest)?;
            println!("saved {} as template {id} ({} files):", src.display(), r.kept.len());
            for k in &r.kept {
                println!("  kept      {}", k.display());
            }
            for (p, why) in &r.left_out {
                println!("  left out  {}  ({why})", p.display());
            }
            for (p, n) in &r.replaced {
                println!("  renamed   {} ({n} place(s) now use placeholders)", p.display());
            }
            println!("check it, edit {}/template.toml, then: git -C {} add -A && git -C {} commit -m \"Template {id}\"",
                     dest.display(), template::root(home).display(), template::root(home).display());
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
