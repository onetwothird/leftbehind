# leftbehind

**See what an AI coding agent, installer or script left behind on your computer.**

`git diff` shows what changed inside your project. It does not show the global
package, the PATH entry, the startup item or the dev server that is still running.
`leftbehind` does.

```
$ leftbehind run -- claude

leftbehind  changes outside your project, over 14 min

Starts by itself
  + HKCU\Software\Microsoft\Windows\CurrentVersion\Run\node-helper
      ! runs again without you starting it

Still running
  + node.exe on port 3000
      ! other devices on your network may be able to reach it

Settings files
  ~ ~\.gitconfig  2 new, 0 removed line(s)
      + [core]
      + hooksPath = C:/tools/hooks
      ! can run a program or redirect Git in every repository

Global npm packages
  + tsx  4.20.3

To undo (check first, nothing was run)
  reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v "node-helper"
  taskkill /pid 18244
  npm rm -g tsx
```

*An example of what a receipt looks like.*

- Works on Windows, macOS and Linux
- Works with any agent or command: Claude Code, Codex, Cursor's CLI, `npm install -g`, a setup script
- No dependencies, no account, no network use
- Only reads your system. It suggests undo commands but never runs them

## Install

You need [Node.js](https://nodejs.org) 22 or newer.

```sh
npm install -g github:onetwothird/leftbehind
```

## Use it

**Around one command:**

```sh
leftbehind run -- claude
leftbehind run -- npm install -g some-tool
```

**For every Claude Code session:**

```sh
leftbehind install-hook
```

This adds two hooks to `~/.claude/settings.json` and keeps a backup next to it. A receipt
is saved when each session ends. Run `leftbehind last` to read it, or
`leftbehind uninstall-hook` to stop.

**By hand:**

```sh
leftbehind start
# ...do anything...
leftbehind receipt
```

Add `--json` or `--md` to `receipt` and `last` for other formats.

## What it checks

| | Windows | macOS | Linux |
|---|---|---|---|
| Global npm packages | yes | yes | yes |
| Python packages in your user folder | yes | yes | yes |
| Tools from cargo, go, bun, deno, dotnet and `~/.local/bin` | yes | yes | yes |
| Homebrew packages | | yes | |
| Shell, Git, SSH, npm, cloud and agent settings files, and `hosts` | yes | yes | yes |
| MCP servers for Claude Code, Cursor, Gemini and Windsurf | yes | yes | yes |
| Programs still listening on a port | yes | yes | yes |
| New files and folders at the top of your home folder | yes | yes | yes |
| Things that start by themselves | Run keys, Startup folder, tasks, services | LaunchAgents, LaunchDaemons, cron | autostart, systemd, cron |
| Saved PATH and environment variables | yes | in shell files | in shell files |

## Your privacy

- Nothing leaves your computer. There is no network code.
- File contents are not stored. A snapshot keeps a hash of each line, which is enough to
  tell which lines are new. Cron lines are stored with secrets hidden.
- Environment variables are shown by name, never by value. PATH folders are the exception.
- Files made for keys and passwords, such as `.npmrc`, `.aws/credentials` and SSH keys, are
  reported as changed without showing any lines.
- In other files, values that look like secrets are hidden. This is a best guess, so read a
  receipt before you share it.
- Snapshots and receipts are kept in `~/.leftbehind` and deleted after 30 days.

## Limits

- It compares before and after. It cannot prove **who** made a change, so another program
  running at the same time can show up too.
- It checks the places listed above, not your whole disk. An empty receipt does not prove
  that nothing changed.
- It is not a sandbox and does not block anything.
- It does not see remote changes such as deployments, pushes or database writes.
- Some scheduled tasks and programs are only visible to an administrator.
- Programs on high, randomly assigned ports are ignored.

## Similar tools

- [agentprint](https://github.com/jatingargiitk/agentprint) (Python) can put dotfiles back.
- [zeroside](https://github.com/zeroside-dev/zeroside) (macOS and Linux) cleans up processes, packages and worktrees.
- [try](https://github.com/binpash/try) (Linux) shows a command's file changes before they are real.
- [sideledger](https://github.com/sohaibt/sideledger) tracks remote effects such as deploys and pushes.

## Contributing

Ideas for more places to check are very welcome. Open an issue that says what was left
behind and where. To run the tests:

```sh
npm test
```

## License

[MIT](LICENSE)
