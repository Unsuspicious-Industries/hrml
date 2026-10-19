# XRML

`xrml` is the Rust CLI for HRML sites: HTML-first templates, server-side
rendering and filesystem endpoint templates. HRML names the templating language; XRML names
the executable. The CLI reads `xrml.toml`.

## Run from Nix

```sh
nix run github:Unsuspicious-Industries/hrml -- --help
nix run github:Unsuspicious-Industries/hrml -- new myapp
cd myapp
nix run github:Unsuspicious-Industries/hrml -- dev
```

The flake's default app and `packages.x86_64-linux.xrml` select the same
`bin/xrml`. The current flake supports `x86_64-linux` only. Pin a Git revision
when selecting the source for an experiment or deployment.

From a source checkout, `cargo build --release` produces
`target/release/xrml`, not `target/release/hrml`.

## Commands

| Command | Purpose |
|---|---|
| `xrml new NAME` | Create a project |
| `xrml dev [PATH]` | Develop with source reloads |
| `xrml serve [PATH]` | Serve the project's source |
| `xrml build [PATH]` | Export a static site into `dist` |
| `xrml check [PATH]` | Diagnose template and configuration errors |
| `nix run .#pics` | Build the project and capture page screenshots |
| `xrml version` | Report the executable's version |
| `xrml help` | Show options and usage |

Path commands use the current directory when PATH is omitted. `--palette FILE`
resolves palette tokens; `serve` also accepts `--host ADDRESS` and `--port PORT`.
Use `--debug` for render diagnostics or `--log-ast` for an AST log.
Named SQLite queries read a published public extract at runtime; see the
[query contract](spec.md#sqlite-queries). Static builds require explicit
`--query-fixtures` when queries are declared.

## Project contract

```text
myapp/
├── xrml.toml
├── templates/
│   ├── layouts/base.hrml
│   ├── components/
│   └── pages/index.hrml
├── endpoints/api/
└── static/
```

[spec.md](spec.md) is the authoritative description of configuration,
templates, routing and rendering behavior. Endpoints render HRML templates or
return file content; they do not execute Python. Keep those contracts there
rather than repeating them in installation instructions.

`nix run .#pics` builds the project and captures each static page route at 1440px
and 390px into `dist-pics/`. The directory contains PNGs, `manifest.json`, and
an `index.html` contact sheet. Use `--project DIR`, `--out DIR`, `--widths 1280,640`,
`--routes /,/about`, and `--strict` to adjust it. `--strict` fails on non-200
responses or horizontal overflow. Dynamic routes are skipped, and component
isolation is not supported because component props are not inferable.

For development, run `xrml dev` from the project directory. For source serving,
run `xrml serve`; for static hosting, publish the output of `xrml build`.
Source serving reloads after 500 ms without a relevant change. This trailing
edge prevents a reset burst's first event from being the only reload. Reload
failures retain the current project; index-render validation does not establish
validity of every route or an atomic Git snapshot.
On a NixOS host, declare the package and service rather than copying a binary
into `/usr/local/bin`.

## License

MIT; see [LICENSE](LICENSE).
