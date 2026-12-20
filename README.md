<img src="assets/icon.svg" width="72" height="72" alt="">

# Loadout

**See what your agents have equipped.**

Loadout is a native desktop app for **Claude Code** and **Codex**, built with Rust and [Rune](https://github.com/anomalyco/rune). Open a folder to see which skills, instructions and settings apply there, or switch to **Global** to inspect your personal and system configuration.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="assets/workspace-light.png">
  <img src="assets/workspace.png" alt="Loadout’s Orbit demo with pixel art for each skill, invocation labels and the selected skill’s source and permissions.">
</picture>

- **See who can run a skill.** Filter by **User + agent**, **User only** or **Agent only**.
- **Trace a setting to its source.** Check which file supplied it, what overrides it and which settings the project inherits.
- **Undo changes.** Disable a skill, remove it from one or both tools, or restore a previous setting from **Change history**.

## Try the demo

On macOS, install a current stable Rust toolchain and the Xcode Command Line Tools. Start the demo from the repository root.

```sh
cargo run --locked --release -- --demo
```

The demo uses a temporary home and a sample project called Orbit. No Claude Code or Codex installation is required. Select **code-review**, choose **Delete from both**, review the two paths and confirm **Move to history**. One **Undo** restores both locations. The demo resets when you quit.

## Inspect your workspace

Restart without `--demo` to use your own files. The app opens in **Global** view. Choose **Open folder** or drag a folder onto the window.

```sh
cargo run --locked --release
```

Pass `--workspace` to open a specific directory. Add `--report` for a read-only summary in the terminal.

```sh
cargo run --locked --release -- --workspace /path/to/project
cargo run --locked --release -- --workspace . --report
cargo run --locked --release -- --global --report
```

Loadout reads local files. It never launches an agent, executes a hook or connects to an MCP server. Session flags, workspace trust and remote policies can affect what a running agent actually loads.

## Change and restore

Review the paths before confirming a removal. Loadout moves files and skill folders into history. For individual settings, it saves the complete original file. **Undo** and **Change history** restore those originals and refuse to overwrite newer edits.

On macOS, backups stay in `~/Library/Application Support/Loadout/History` until restored. **Backups are unencrypted and may contain secrets.** There is no permanent delete action or automatic cleanup.

- [Using Loadout](docs/usage.md) covers filters, keyboard shortcuts, skill controls and recovery.
- [How Loadout finds definitions](docs/loading.md) covers Claude Code and Codex loading rules, precedence and scan limits.

## Build the macOS app

The packaging script requires Python 3 and the macOS command-line tools. It creates `dist/Loadout.app` and a ZIP for the current CPU. The local build is ad-hoc signed and has been tested on Apple Silicon. It is not notarized.

```sh
./scripts/package-macos.sh
open dist/Loadout.app
```

## Verify a change

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The tests use temporary homes and Rune's headless runtime. You can regenerate both screenshots from the demo with a debug build.

```sh
cargo run --locked -- --demo --theme dark --scale 2 --snap assets/workspace.png
cargo run --locked -- --demo --theme light --scale 2 --snap assets/workspace-light.png
```
