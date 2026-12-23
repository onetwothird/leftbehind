<h1 align="center">leftbehind</h1>

<p align="center">
  <strong>See what AI coding agents, installers and scripts change on your computer outside your project.</strong>
</p>

<p align="center">
  <a href="https://github.com/onetwothird/leftbehind/actions/workflows/test.yml"><img alt="Tests" src="https://github.com/onetwothird/leftbehind/actions/workflows/test.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue.svg"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-b7410e.svg">
  <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg">
</p>

<p align="center">
  <a href="#installation">Installation</a> ·
  <a href="#usage">Usage</a> ·
  <a href="#what-it-checks">What it checks</a> ·
  <a href="#privacy-and-security">Privacy</a> ·
  <a href="#limitations">Limitations</a> ·
  <a href="#contributing">Contributing</a>
</p>

`git diff` shows what changed inside your repository. It does not show the global package,
the startup item, the new MCP server or the dev server that is still running. `leftbehind`
compares your system before and after a command, then prints a receipt of what is different.

<p align="center">
  <img alt="A leftbehind receipt listing a startup item, a running program, an MCP server, a Git setting and a global npm package" src="assets/receipt.svg" width="740">
</p>

<p align="center"><sub>Real output from a demo script run in a temporary home folder.</sub></p>

## Features

- **Works with any command.** Use it with Claude Code, Codex, an installer or a setup script.
- **Highlights what matters.** Startup items, MCP servers, risky Git settings and programs
  open to your network are marked for review.
- **Suggests how to undo changes.** It prints undo commands where it can and never runs them.
- **Automatic receipts for Claude Code.** One command adds a receipt to every session.
- **Private by design.** There is no network code, no account and no telemetry.
- **One small program.** It is written in Rust and needs nothing else installed.

## Installation

**Download:** get the file for your system from
[Releases](https://github.com/onetwothird/leftbehind/releases), unpack it, and put the program in a
folder on your PATH. The files are not code-signed, so Windows or macOS may ask you to
confirm the first time.

**With [Rust](https://rustup.rs) 1.88 or newer:**

```sh
cargo install --locked --git https://github.com/onetwothird/leftbehind
```

To remove it, run `leftbehind uninstall-hook` if you installed the hook, then delete the
program or run `cargo uninstall leftbehind`.

Version 0.1 was a Node.js package. After installing this version, run
`npm uninstall -g leftbehind`, then `leftbehind install-hook` if you use the hook.

## Usage

### Check a single command

```sh
leftbehind run -- claude
leftbehind run -- npm install -g some-tool
```

The command's output and exit code are passed through unchanged. The receipt is written to
standard error.

### Check every Claude Code session

```sh
leftbehind install-hook
```

This adds two hooks to `~/.claude/settings.json` and saves a backup of the file next to it.
A receipt is saved when each session ends.

### Check anything else

```sh
leftbehind start
# Do some work, in any app
leftbehind receipt
```

### Commands

| Command | Description |
|---|---|
| `leftbehind run -- <command>` | Run a command, then show what changed |
| `leftbehind start` | Take a snapshot of the system |
| `leftbehind receipt` | Show what changed since `start` |
| `leftbehind last` | Show the most recent receipt again |
| `leftbehind install-hook` | Create a receipt for every Claude Code session |
| `leftbehind uninstall-hook` | Remove the Claude Code hooks |

`receipt` and `last` accept `--json` for scripts and `--md` for Markdown.

## What it checks

| Area | Windows | macOS | Linux |
|---|:---:|:---:|:---:|
| Global npm packages | ✓ | ✓ | ✓ |
| Python packages in your user folder | ✓ | ✓ | ✓ |
| Tools from Cargo, Go, Bun, Deno, .NET and `~/.local/bin` | ✓ | ✓ | ✓ |
| Homebrew packages | – | ✓ | – |
| Shell, Git, SSH, npm, cloud and agent settings, and the `hosts` file | ✓ | ✓ | ✓ |
| MCP servers for Claude Code, Cursor, Gemini and Windsurf | ✓ | ✓ | ✓ |
| Programs listening on a network port | ✓ | ✓ | ✓ |
| New items at the top of your home folder | ✓ | ✓ | ✓ |
| Startup items and background services | ✓ | ✓ | ✓ |
| Scheduled tasks or cron jobs | ✓ | ✓ | ✓ |
| Saved PATH and environment variables | ✓ | Shell files | Shell files |

## How it works

1. **Snapshot.** `leftbehind` records the state of the areas above. For settings files, it
   stores a hash of each line instead of the text.
2. **Run.** Your command or session runs as usual.
3. **Compare.** A second snapshot is compared with the first. If an area could not be read,
   the receipt says so instead of guessing.

## Privacy and security

- **Nothing leaves your computer.** The tool contains no network code.
- **File contents are not stored in snapshots.** Cron lines are the exception, and they are
  stored with likely secrets hidden.
- **Receipts can include new lines** from settings files, with likely secrets hidden. Files
  meant for credentials, such as `.npmrc`, `.aws/credentials` and SSH keys, are reported
  without showing any lines.
- **Environment variables are shown by name only**, except for PATH folders.
- **Data stays in `~/.leftbehind`** and is cleaned up after 30 days as you use the tool.

Hiding secrets is a best effort. Review a receipt before you share it.

## Limitations

- A receipt shows what changed during a period, not **who** changed it. Other programs
  running at the same time can appear in it.
- Only the areas listed above are checked. An empty receipt does not prove that nothing
  changed.
- It reports changes after they happen. It is not a sandbox and does not block anything.
- Remote changes, such as deployments, pushes and database writes, are not detected.
- Some system tasks and programs are visible only to an administrator.
- Programs on high, randomly assigned ports are ignored.

## Related projects

| Project | Focus |
|---|---|
| [agentprint](https://github.com/jatingargiitk/agentprint) | Compares and restores dotfiles, written in Python |
| [zeroside](https://github.com/zeroside-dev/zeroside) | Cleans up processes, packages and worktrees on macOS and Linux |
| [try](https://github.com/binpash/try) | Previews a command's file changes on Linux before applying them |
| [sideledger](https://github.com/sohaibt/sideledger) | Tracks remote effects, such as deployments and pushes |

## Contributing

Bug reports, ideas and pull requests are welcome. If a tool left something behind that
`leftbehind` missed, please [open an issue](https://github.com/onetwothird/leftbehind/issues)
that says what it was and where you found it.

```sh
git clone https://github.com/onetwothird/leftbehind.git
cd leftbehind
cargo test
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org).

## License

Released under the [MIT License](LICENSE).
