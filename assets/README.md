# Assets (new artwork, pending)

All artwork for Islet / 栖屿 is newly created and must not reuse files from the original
prototype directory. See `docs/spec/06-assets-and-copy.md` for the full manifest, art
briefs, dimensions and anchors.

Required files (tracked in `provenance.json`):

- `brand/app-icon.png`, `brand/tray-16.png`, `brand/tray-32.png`, `brand/tray-48.png`
- `greenfield/boy-stand.png`, `greenfield/boy-run.png`, `greenfield/cat.png`
- `thumbs/sunrise.png`, `thumbs/greenfield.png`

For every file add an entry to `provenance.json` with `author`, `source`, `license`,
`created` and the lowercase SHA-256 hash. Validate with:

```bash
cargo test -p islet-assets
```

No binary artwork has been committed yet; `cargo test` uses isolated temporary fixtures.
