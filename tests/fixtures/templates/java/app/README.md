# {{name}}

A Java command-line app, built with the plain JDK and univenv (no Maven, no Gradle).
The logic lives in `Greeter`; `Main` only reads the command line.

## Run it

    univenv run World

## Test it

    univenv test

## Libraries

`jars.toml` lists them; `univenv add group:artifact:version` adds one (`--test` for
test-only libraries). `lib/` and `jars.lock` are written by univenv.

Decisions and the reasons for them are in `DECISIONS.md`.

Author: {{author}}, {{year}}
