# univenv

One shared store for every project on this computer.

- **Python**: packages live once in `~/univenv/store` as versioned pods; each project's `.venv` only
  links to them. uv resolves versions. Pods nobody imports for 30 days are archived (warning at 25).
- **JavaScript**: pnpm with univenv's store (`~/univenv/pnpm-store`): every package version once on
  disk, hard-linked into each project. Idle pnpm projects lose `node_modules` after 30 days;
  `univenv restore` brings it back offline.
- **Java**: `jars.toml` lists a project's libraries; Coursier resolves the versions, every jar is kept
  once in `~/univenv/jars`, and `lib/` holds hard links to it (so `javac -cp "lib/*"` just works).
  `jars.lock` records each jar's sha256. `univenv run` / `univenv test` compile with every warning an
  error and run the program or its JUnit tests; idle projects lose `out/` after 30 days.
- **R**: renv does the resolving and keeps each package version once; univenv points its cache at
  `~/univenv/renv-cache` (`RENV_PATHS_CACHE`, written to a new project's `.Renviron`), so `renv/library` only holds links. Idle projects lose
  the packages in `renv/library` after 30 days (renv itself stays); `univenv restore` runs
  `renv::restore()`, offline, from the cache.
- **Rust**: idle projects get `cargo clean` after 30 days (crates stay shared in `~/.cargo/registry`).
- **Templates**: `univenv start` asks what you are starting and builds the skeleton from
  `~/univenv/templates/<group>/<kind>/`; `univenv template save` turns a project into a template.

```zsh
univenv start                         # new project here, from a template (menu)
univenv new . | univenv add rich      # Python; `--lang javascript new .` for JavaScript
univenv --lang r new .                # R: renv.lock + .Renviron; then Rscript -e 'renv::init()'
univenv --lang java new .             # Java: jars.toml; then univenv add org.tomlj:tomlj:2.2.0 [--test]
univenv run [ARGS] | univenv test     # Java: compile, then run main (from jars.toml) or the tests
univenv adopt .venv                   # convert a normal venv; `adopt .` tracks a JS/Rust project
univenv adopt . --convert --online    # npm project -> pnpm + univenv's store (rolls back on failure); pnpm-lock.yaml stays out of git so npm still works elsewhere
univenv ls [--pods | --tracked | --pins]
univenv gc [--dry-run]                # warn / archive / clean what is idle
univenv pin .  | univenv unpin .      # never clean this project
univenv restore                       # bring back what gc archived or cleaned (offline)
univenv template list | show ID | save ID [--name NAME] [--description TEXT]
univenv stats | univenv doctor
```

pnpm never runs packages' install scripts unless you approve them (`pnpm approve-builds` in the
project). Python packages offline: add `--find-links` folders to `uv_args` in `~/univenv/config.toml`.
Java libraries offline: whatever is in `~/univenv/coursier-cache`; `--online` lets Coursier download.

## Tests

`scripts/check.sh` runs the unit tests and every integration check in `tests/`, with the small fixtures they
need in `tests/fixtures` (fake wheels, fake npm packages, the sample templates). It also needs `uv`, pnpm in
`~/univenv/pnpm` and Coursier in `~/univenv/coursier`. `cargo test --lib` alone needs nothing.
