# The stutter recorder

`LNX_STUTTERS` (on unless `0`). Every stutter of a run goes to
`stutters.jsonl` in the log's folder, with its most likely cause, and a summary
in plain words is in the log when the game ends. The run before is kept as
`stutters.before.jsonl`. `LNX_STUTTERS_FILE=<path>` puts the file elsewhere.
Where the log is not a file (a console), there is only the summary.

A stutter is a frame at least 1.5 times as long as the usual one of the moment
and at least 8 ms longer. Long frames in a row are one stutter, told by the
longest. Eight or more in a row are a lower frame rate, not a stutter
(`slower`). A frame of 2 s or more is a `stop`: a loading screen, a pause or a
real stop, which nothing here tells apart.

## The file

One JSON object a line, written every 2 s, so a crash loses at most that.
Readers should skip a `type` or a key they do not know, and a last line that is
cut off. Milliseconds unless the name says otherwise.

First line: `{"type":"run","version":1,"unix_ms":…}`, the time the file was made.

Then `hitch`, `stop` and `slower` lines:

| key | |
|---|---|
| `at_s` | seconds from the first frame |
| `frame` | the longest frame's number |
| `ms` | how long it took |
| `typical_ms` | the usual frame then |
| `frames` | long frames in a row |
| `extra_ms` | how far past the usual they were together |
| `cause` | see below |
| `shader_ms` … `poll_ms` | the longest frame's waits: see below |
| `card_idle_ms` | the card had nothing to do |
| `moved_mb` | the system moved this much between the card's memory and the PC's |
| `over_budget_mb` | in use past what the system gives the game (0: within it) |

Last line, only when the game ended by itself: `summary`, with `minutes`,
`hitches`, `over_budget` (hitches while past the budget), `stops`, `slower`, and
`causes`: by cause, `count`, `extra_ms` and `longest_ms`.

At most 20,000 stutters are written; the summary counts them all.

## The causes

A wait is the cause when it is longer than usual by at least half of the time
the frame is longer than usual. A wait counts while at least one of the title's
main, render, recording or submitting threads is in it, once for all of them.

| `cause` | what was seen |
|---|---|
| `shader` | a thread built a pipeline, or waited for one (`shader_ms`) |
| `allocation` | a call of the system's that makes or releases memory was slow (`alloc_ms`) |
| `disk` | one of those threads read a file itself (`disk_ms`) |
| `card` | the layer waited for the card (`card_ms`); or the card was never out of work and the title's render thread polled for it (`poll_ms`) |
| `display` | the swap chain's Present call was slow (`display_ms`) |
| `paging` | as `card`, or nothing else found, while more memory was in use than the budget and the system moved 32 MB or more |
| `unknown_cpu` | none of these, and the card stood idle: the time went on the processor |
| `unknown` | none of these |

What is not seen, and so ends in one of the last two: the title's waits for its
own threads (its streaming threads read files for others), and other programs.
A stutter in memory pressure without `paging` is only counted (`over_budget`),
not blamed on it.
