# OpenWhip

![Whip divider](assets/divider.png)

Sometimes Claude is going too shlow, and you must whip it into shape.

A crack of the whip stops Claude and sends it an encouraging message. It works with the
**Claude desktop app** (Code tab) and with **Claude Code in a terminal**.

> **I'm probably not going to update this again.** It's shared as it is. Fork it if you want
> to take it further.

This is an upgraded version of [GitFrog1111/OpenWhip](https://github.com/GitFrog1111/OpenWhip),
who had the original idea and made the whip.

## Download (Windows)

Get `OpenWhip.exe` from the [latest release](https://github.com/strokesgames/OpenWhip/releases/latest)
and double-click it. There is nothing else to install. It lives in the tray by the clock.

The exe is not code-signed, so Windows may say "Windows protected your PC"; choose **More
info**, then **Run anyway**. It sends keystrokes and watches mouse buttons, which some
antivirus tools dislike. The source is all here if you would rather build it yourself.

## Use

Click into Claude or your terminal, then:

| To | Do this |
| --- | --- |
| Whip, one-handed | **Hold** the middle or a thumb button over the window, flick, let go |
| Take it out and keep it | `Ctrl+Alt+W`, or click the tray icon |
| Put it away | Click, press the hotkey again, or leave the mouse still for 12 seconds |

A wrist flick cracks it. Each crack that sends a message presses **Esc**, types a phrase and
presses **Enter**. A quick click of the hold buttons still works as usual.

Right-click the tray icon for your whip count, sound, practice mode (types nothing), Start
with Windows and the settings file.

## What it does and doesn't touch

- Keys only go to the Claude app or a terminal. Any console window counts as a terminal,
  including ones such as Unity's, and will get the phrase typed into it.
- A terminal that isn't running Claude will run the phrase as a command.
- If the window changes halfway through, the message is abandoned.
- The mouse hook for hold-to-whip is only in place while Claude or a terminal is in front.
- Messages are at least 10 seconds apart, because interrupting again before Claude starts
  replying makes the app put your last message back in the box.
- That wait is skipped once Claude has started replying (never less than 2 seconds apart).
  To know, OpenWhip reads Claude Code's session logs in `~/.claude/projects` on your PC. It
  changes nothing there and sends nothing anywhere. Without a log, as in the Chat tab, it
  waits the full 10 seconds.
- If you whip before Claude has started answering something you sent, that message can end
  up back in the box or joined to the phrase.
- Don't whip while the desktop app is asking for permission. I haven't checked that Esc and
  Enter can't approve it.

## Settings

"Edit phrases and settings" in the tray menu opens `%APPDATA%\openwhip\config.json`.

| Key | Meaning | Default |
| --- | --- | --- |
| `phrases` | Messages, picked at random | five classics |
| `sensitivity` | 0.5 to 2; higher cracks more easily | `1` |
| `holdButtons` | Any of `middle`, `back`, `forward`; `[]` turns hold-to-whip off | all three |
| `idleSeconds` | Put the whip away after this long without movement | `12` |
| `cooldownMs` | Gap between unanswered messages (10000 or more) | `10000` |
| `sound`, `volume` | Crack noise; volume is 0 to 1 | `true`, `0.8` |
| `includeEditors` | Also target VS Code and Cursor | `false` |
| `hotkey` | Take out or put away (restart to apply) | `Control+Alt+W` |

## Build from source

Install [Rust](https://rustup.rs) with the Visual Studio C++ build tools, then run
`rust\build.cmd`. It tests, builds and puts `OpenWhip.exe` in the top folder.

`cargo test --lib` in `rust/` runs the tests. `cargo run --release --example e2e` is an
end-to-end check that drives your real mouse for about 30 seconds, so leave the PC alone.

## JavaScript version (macOS and Linux)

The older Electron version is still here. It has the tray, hotkey and whip, but not
hold-to-whip or skipping the wait after a reply.

```bash
npm install
npm start
```

On Windows you can double-click `Start OpenWhip.cmd`. On macOS, allow Accessibility access
when asked. Linux needs `xdotool` and X11: `sudo apt install xdotool`. **The macOS and Linux
code is untested.** It uses Electron 39, which has known security advisories. Running it
resets the settings that only the Windows version has.

## Credit and license

Original project by [GitFrog1111](https://github.com/GitFrog1111). The project's package
file declares it MIT licensed.
