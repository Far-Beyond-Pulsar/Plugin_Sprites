# Sprites

Make 2D games with sprites and tilemaps in 2D levels.

## Getting started

1. In **Files**, right-click and create a **Pulsar 2D Level**.
2. Add a **2D World Sprite** or a **Tilemap** from the **Create** menu.
3. For a tilemap, create a **Tile Set** in Files, then use **Paint Tiles** in the level toolbar.

A 3D level does not draw tilemaps or 2D world sprites.

## What you need

Pulsar. The plugin comes with the engine and is on by default, so there is nothing to install. A project can turn it off in its `Pulsar.toml`:

```toml
[plugins]
"pulsar.sprites" = false
```

## For developers

`pulsar.sprites` ("Sprites") is a plugin of
[Pulsar-Native](https://github.com/Far-Beyond-Pulsar/Pulsar-Native), the engine and editor that renders with
[Helio](https://github.com/Far-Beyond-Pulsar/Helio). Pulsar-Native vendors this repository as a git submodule
at `plugins/vendor/sprites`.

### What it owns

Every object kind is a plugin. A plugin owns its SceneDB components (their
data and scriptable methods; the editor calls the same methods scripts do),
the contracts other kinds read (its `api` crate: graph keys, row ABIs, WGSL
snippets), the Helio feature that renders it (passes, scene derivations,
settings), its file formats and its editor UI. Helio knows no object kind,
and other kinds meet this one only through frame contracts, extension points,
draw phases and api crates.

| Crate | Path | What |
|---|---|---|
| `sprites_api` | `api/` | What other plugins use of a sprite every frame, without this plugin's crates: its picture, how the picture is divided and the frame that shows (`Sprite`) |
| `sprites_component` | `component/` | 2D sprites (pulsar.sprites): the sprite component, its rows, image binding and scene rows, and the plugin's Helio feature set |
| `sprites_plugin` | `.` | Sprites (`pulsar.sprites`): the plugin's root crate, the one place it registers everything it contributes (runtime registrations always, the editor's with `editor`) |
| `sprites_editor` | `editor/` | Sprites (pulsar.sprites): the editor crate -- the level editor's sprite quick-add, over the plugin's component crate |
| `sprites-examples` | `examples/` | The sprites plugin's standalone hosts on Helio: 2D sprite demos |
| `helio-pass-sprite-batch` | `feature/batch/` | Helio 2D pass: GPU-instanced sprite batcher with texture atlasing |
| `helio-pass-sprite-cull` | `feature/cull/` | Helio 2D pass: GPU compute culling + radix sort for a growable instance pool (paired with helio-pass-sprite-batch, no crate dependency on it) |
| `helio-pass-sprite-simulate` | `feature/simulate/` | Helio 2D pass: GPU compute bounce-physics simulation writing directly into a sprite instance pool (paired with helio-pass-sprite-batch/-cull) |

The root crate (`sprites_plugin`, this directory's package) is the one place
the plugin registers what it contributes: its component classes, every
registration that names an origin (`pulsar_plugins::origin!()`) and the
descriptor. The other crates hold the code and register nothing but their
types' own attachments, so `src/runtime.rs` (and `src/editor.rs`, with
the `editor` feature) lists everything the plugin brings. The plugin's
integration tests (`tests/`) link the root, as a game does.

- **Runtime module** (what a game built for a project links): `sprites_plugin`.
- **Editor module** (what the editor links in addition): `sprites_plugin` with its
  `editor` feature (`sprites_editor`).
- **Requires**: nothing. A project enables or disables the plugin in its
  `Pulsar.toml` (`[plugins]`); disabled, the kind is absent and the frame
  draws without it.
- **Reads other kinds through**: `helio-mats` (materials).
- **Its standalone hosts also compose**: `helio-pass-gi` (gi); `helio-light-host` (lights); `helio-mesh-host` (meshes); `helio-pass-sky` (sky) (demos and GPU tests
  draw a whole scene; the plugin itself does not depend on these).

### Building and testing

Like [Plugin_Physics](https://github.com/Far-Beyond-Pulsar/Plugin_Physics), this plugin's crates are members
of Pulsar-Native's workspace: their dependencies are `workspace = true`, and
Helio comes from Pulsar-Native's `crates/renderer/helio` submodule. It builds
only inside a Pulsar-Native checkout:

```bash
git clone --recursive https://github.com/Far-Beyond-Pulsar/Pulsar-Native
cd Pulsar-Native
cargo check -p sprites_plugin -p sprites_component -p sprites_editor --features sprites_plugin/editor -p sprites-examples -p helio-pass-sprite-batch -p helio-pass-sprite-cull -p helio-pass-sprite-simulate --tests
cargo test -p sprites_plugin -p sprites_component -p helio-pass-sprite-batch -p helio-pass-sprite-cull -p helio-pass-sprite-simulate
```

Suites that render real frames need a GPU; CI leaves them out by name
(Pulsar-Native's `.config/nextest.toml`, `ci` profile). This repository's CI
checks the plugin inside a Pulsar-Native checkout: rustfmt, clippy and the
`ci` profile's tests.

A change that spans this plugin and Pulsar-Native (or Helio) merges
dependency-first: merge here, re-pin `plugins/vendor/sprites` in Pulsar-Native to
this repository's `main`, then merge the Pulsar-Native PR (Pulsar-Native's
`.agents/CRATES.md`, "Submodule pins").

### Architecture

- [Every object kind is a plugin](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/docs/architecture/plugin-migration.md): the
  rule, what Helio is, the plugin table and the "As built" notes of each
  phase.
- [The layered rewrite](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/docs/architecture/layered-rewrite.md): layers, buffer
  contracts, extension points and why the renderer has this shape.
- [The `helio-architecture` skill](https://github.com/Far-Beyond-Pulsar/Helio/blob/main/.agents/skills/helio-architecture/SKILL.md): required reading for any change
  here (see `AGENTS.md`).
- Pulsar-Native's `.agents/PLUGIN_SYSTEM.md` and `.agents/CRATES.md`: plugin
  descriptors, the installed set and the submodule pins.

History before 2026-11-02 (when the plugin moved into Pulsar-Native) is in
Helio's repository; this repository's history starts with that move
(`git subtree split` of `plugins/vendor/sprites`).

### License

MPL-2.0, as the rest of Pulsar (`LICENSE`).
