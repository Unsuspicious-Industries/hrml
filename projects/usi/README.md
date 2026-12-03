# Unsuspicious Industries — Website

The [unsuspicious.org](https://unsuspicious.org) website, built with [XRML](https://github.com/Unsuspicious-Industries/xrml).

## Prerequisites

Install the `xrml` build tool:

```bash
cargo install xrml
```

Or from source:

```bash
git clone https://github.com/Unsuspicious-Industries/xrml
cd xrml
cargo install --path .
```

## Development

```bash
xrml dev
```

Opens a dev server at `http://localhost:8080` with auto-reload.

## Build

```bash
xrml build
```

Static output goes to `dist/`.

## Project Structure

```
usi/
├── xrml.toml                 # Project config
├── templates/
│   ├── layouts/base.xrml     # Master layout
│   ├── components/            # Reusable components (auto-registered)
│   └── pages/                 # Page templates → routes
├── data/
│   ├── posts/                 # Blog MDX posts
│   ├── jobs/                  # Job listing JSON
│   ├── notes/                 # Research notes MDX
│   └── resources/             # Reference resources TOML
└── static/
    ├── css/                   # Global styles
    ├── images/                # Images
    ├── fonts/                 # Web fonts
    └── icons/                 # SVG icons
```

## Adding Pages

1. Create a `.xrml` file in `templates/pages/`
2. Add a nav link in `templates/components/nav.xrml`
3. Rebuild

## License

MIT
