# Reading `play.log`

What the last run did, for a person or an AI assistant helping them. This layout is new in 2.2.0. The 2.2.0 pre-release has it too but calls itself 2.1.1: the `source` in the first line tells them apart. Logs from the 2.1.1 release and older start with untimed lines and have no header or ending.

## Where the logs are

In the launcher: **Help & tools, Last run**. On disk: `%APPDATA%\GimzzyLarp\logs\`.

| File | What it is |
| --- | --- |
| `play.log` | The last run. |
| `play.log.err` | Only while the game runs: the run so far. It becomes the start of `play.log` when the game ends. |
| `previous\` | Earlier runs (the last 10 files). |
| `crashes\` | Copies of the runs that ended badly (the last 5). |

**Before you send a log to anyone:** the file has your folder paths, which include your Windows user name. **Help & tools, Report a problem** makes a ZIP with names taken out.

## The shape of a line

```
2026-12-27T20:11:56.346814Z  INFO main lnx: this run: LNX-xsp 2.2.0, source 2eb672f
time (UTC)                   level thread part: subject: what happened
```

- **Level:** `ERROR` and `WARN` are the lines to look at first. `INFO` is normal. `DEBUG` and `TRACE` appear only with a detailed log.
- A line that starts with two spaces belongs to the line above it.
- Every line is in the order it happened.

## The top: what ran, and on what

```
... INFO main lnx: this run: LNX-xsp 2.2.0, source 2eb672f
  windows   : 11 (build 26100, 24H2)
  processor : AMD Ryzen 7 5800X 8-Core Processor, 16 threads, AVX2 yes
  memory    : 31.9 GB of RAM in 2 modules, 22.4 GB free; 47.9 GB with the page file
  command   : run "D:\Games\Title\game.exe" --execute
  switches set by you or the launcher: 1
    LARP_RESOLUTION=2560x1440
  how to read: time (UTC), level, thread, part, then "subject: what happened". WARN and ERROR are the lines to look at first.
```

- `source` is the commit the program was built from. The version number alone does not tell two test builds apart.
- `memory` says **1 module (single channel)** when the PC has one stick of RAM.
- `switches set by you or the launcher` leaves out the ones on by default. Those follow in the `defaults:` line.

## Lines worth finding

| Search for | What it tells you |
| --- | --- |
| `host GPU:` | The graphics card and what it can do. |
| `build:` | Which build of the game it is. `unknown` means the patches may not apply. |
| `bound:` | The game's imports. `0 missing` is normal. |
| `dlss:` | Which upscalers are there, or why none is used. |
| `settings:` | Your F10 settings, the game's own values, and what was put over them. |
| `title patch:` | Changes made to the game in memory. A `WARN` here means one was not put in. |
| `fps,` | The frame report: frame rate, frame time, processor and card time. |
| `being made` | Shaders (pipelines) still to be built. |
| `paging file is too small`, `out of memory`, `refused to commit` | The PC ran out of memory. |
| `waits for streaming with its pool full` | No room for textures while loading an area. |
| `device removed` | The graphics card was reset. |
| `; ending the process` | The program stopped itself, and why. |
| `memory:` | Frame rate and memory once a minute, and every 10 seconds while the game is very slow. `unknown` means Windows did not tell. |
| `shader cache: a translated shader could not be kept` | The disk is full or the folder cannot be written. The game goes on; the next start makes those shaders again. |
| `unhandled exception 0x` | The crash itself, and where it happened. |

For stutters, the end of a run says what caused most of them: see [the stutter recorder](stutters.md).

## The end: how it ended

```
how it ended: THE GAME CRASHED or stopped with an error
  ended    : 2026-12-27 20:31:02 UTC, after 42 min 10 s
  exit code: -1073741819 (0xC0000005)
  meaning  : Memory access crash. ...
```

A log with no `how it ended` block means the start script did not finish: the PC froze or restarted, or the script's window was closed.

| Exit code | Meaning |
| --- | --- |
| `0` | Closed normally. |
| `0xC000013A` | The window was closed. |
| `0xC0000005` | Bad memory access. Not the same as running out of RAM. |
| `0xC000001D` | An instruction the processor does not have (AVX2, BMI2, FMA and the like). |
| `0xC0000135` | A file the game needs is missing. |
| `0xC0000409` | Something ended the game at once. The number does not say what: look for `ending the process` or `panicked at` (an error of the program's own). With neither, it can be the program, the driver or an overlay. |
| `0x80000003` | The game stopped itself on an internal check. |
| `0x887A0005` | A step on the graphics card failed. The line `host GPU failure:` names it. The card was reset only if that line also says `device removed`. |
| `0x887A0006` | The graphics card stopped answering. |

## If you ask an AI to read it

Give it the whole file, or at least the top block, every `WARN` and `ERROR` line, the last 100 lines and the ending. Ask it to quote the lines it bases an answer on, so you can check them.

## A more detailed log

Start with **detailed log** on the Play page, or set Detailed log in Settings. The files get much bigger and it may cost some FPS, so use it only to catch a problem.
