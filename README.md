<img src="assets/icon.svg" width="72" height="72" alt="">

# Loadout

**See what your agents have equipped.**

Loadout is a native desktop app for **Claude Code** and **Codex**, built with Rust and [Rune](https://github.com/anomalyco/rune). Open a folder to see which skills, instructions and settings apply there, or switch to **Global** to inspect your personal and system configuration.

[**Download for macOS · Apple Silicon**](https://github.com/deniskrainovic/agentworkspacerrr/releases/latest/download/Loadout-arm64.zip) · [Release notes and checksum](https://github.com/deniskrainovic/agentworkspacerrr/releases/latest)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="assets/workspace-light.png">
  <img src="assets/workspace.png" alt="Loadout’s Orbit demo with a pixel icon, invocation badge and project and global activity maps for each skill.">
</picture>

- **See who can run a skill.** Filter by **User + agent**, **User only** or **Agent only**.
- **See which skills you use.** Compare project and global heatmaps across five time windows, from one week to six months. Click a map to see activity by date, harness and trigger.
- **Trace a setting to its source.** Check which file supplied it, what overrides it and which settings the project inherits.
- **Undo changes.** Disable a skill, remove it from one or both tools, or restore a previous setting from **Change history**.

## Install on macOS

On an Apple Silicon Mac, unzip `Loadout-arm64.zip` and drag `Loadout.app` to Applications. The download uses an ad-hoc signature and has no Apple notarization. If macOS blocks it, you can [build the app from source](#build-the-macos-app).

To verify the archive, download `Loadout-arm64.zip.sha256` from the same release and run this command in the folder containing both files.

```sh
shasum -a 256 -c Loadout-arm64.zip.sha256
```

## Try the demo

With the app in Applications, launch the demo from Terminal.

```sh
open -n /Applications/Loadout.app --args --demo
```

To try it from source, install a current stable Rust toolchain and the Xcode Command Line Tools. Start the demo from the repository root.

```sh
cargo run --locked --release -- --demo
```

The demo uses a temporary home, a sample project called Orbit and synthetic session history. No Claude Code or Codex installation is required. Click the heatmaps beside **code-review** to compare both harnesses. Select a day to see the individual records.

To try recovery, choose **Delete from both**, review the two paths and confirm **Move to history**. One **Undo** restores both locations. The demo resets when you quit.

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

## Skill usage

Gold shows activity in the open folder and its subfolders. Teal shows the global total, including that folder. In Global view you see just the teal map. A row with both logos combines the harnesses when they share the same skill document.

Skills opens with **28d** selected. Choose **3mo** or **6mo** to see weekly totals through today. In **Usage**, click a week to reveal its days, then click a day to see the individual records.

![Six months of code-review activity in Orbit and globally. The latest week is expanded into daily counts with a breakdown by harness.](assets/usage.png)

Counts come from [existing local session records](docs/usage.md#read-skill-activity). Missing sessions can leave gaps. **Inferred reads** adds likely Codex file reads to the maps and starts off because opening a file alone cannot confirm an invocation.

## Change and restore

Review the paths before confirming a removal. Loadout moves files and skill folders into history. For individual settings, it saves the complete original file. **Undo** and **Change history** restore those originals and refuse to overwrite newer edits.

On macOS, backups stay in `~/Library/Application Support/Loadout/History` until restored. **Backups are unencrypted and may contain secrets.** There is no permanent delete action or automatic cleanup.

- [Using Loadout](docs/usage.md) covers filters, keyboard shortcuts, skill controls and recovery.
- [How Loadout finds definitions](docs/loading.md) covers Claude Code and Codex loading rules, precedence and scan limits.

## Build the macOS app

The packaging script requires a current stable Rust toolchain, Python 3 and the Xcode Command Line Tools. It creates `dist/Loadout.app`, a ZIP for the current CPU and a SHA-256 checksum. The local build is ad-hoc signed and has been tested on Apple Silicon.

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

The tests use temporary homes and Rune's headless runtime. You can regenerate the screenshots from the demo with a debug build.

```sh
cargo run --locked -- --demo --theme dark --scale 2 --snap assets/workspace.png
cargo run --locked -- --demo --theme light --scale 2 --snap assets/workspace-light.png
cargo run --locked -- --demo --theme dark --size 1320x950 --scale 2 --script scripts/usage-demo.json --at 1.7 --snap assets/usage.png
```
