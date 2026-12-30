# lnx-vram: LNX-xsp's own video memory manager

Status: in the program since 1.1.0, and on in the shipped `bin/extra-env.txt` (`LNX_VRAM=1` with `LNX_VRAM_CALM=1`).
Without `LNX_VRAM=1` the old `cardmem` path runs, unchanged. The first sections are the design of 2026-12-15; what came
later is under [Gentle compaction](#gentle-compaction-lnx_vram_gentle1) and [Fit to the budget](#fit-to-the-budget-lnx_vram_fit).

## The problem, measured

Log of 2026-12-14, RTX 5060 Ti 8 GB, frame generation off:

| | MB |
|---|---|
| system budget | 6715 |
| card memory in use | 7392 (**677 over budget**) |
| "reserved, empty" (F9) | 1031 |
| of it in the streamed-texture heaps | 775 |
| streamed-texture heaps | 24 blocks x 64 MB = 1536 |
| streamed textures in them | ~760 |

The streamed-texture heaps are **half holes**. D3D12MA gives a block back only
when it is fully empty, and nothing ever moves a texture, so the holes stay.
The card's reserve is meant to be about 210 MB; the other ~565 MB is stuck. Being
over budget makes Windows push memory to system RAM. That is the blurry, stuttery
streaming in new areas.

The old design spreads one job over five files (`cardmem`, `cardmem/placeline`,
`hostmem`, `texheap` (+ `spares`, `make`), `heaps`, and `mips` `Store::trim`).
Each one only looks at its own part. None of them can shrink a heap that has
holes.

## What lnx-vram does

One module, `crates/larp-gpu/src/lnxvram/`, owns the card budget:

1. **Budget** (`budget.rs`): the system's figures once a frame. Same budget,
   target and reserve maths as `cardmem` today, in one place, plus one new figure:
   **holes** = texture heaps minus textures minus reserve.
2. **Compactor** (`compact.rs`): the new part. While `holes` is more than one
   block (64 MB), it moves streamed textures out of the emptiest blocks into
   holes of fuller ones, so the emptied blocks go back to the system.
   - A move is a mip **change** that brings no new levels (`mips.rs`
     `open_change` with `new = (first, first)` and a `relocate` flag). Its
     texture is new (placed by the allocator), its levels are copied on the card
     from the old one (`Op::Copy`, the same path a level drop uses), then
     `exchange` swaps the handle to it. The old texture is retired only after
     the lists that use it are done (`crate::host::retire`). That's the same
     lifetime rule as every texture today, so no new kind of hazard.
   - Victim choice: per block fill from the shim (new
     `larp_d3d12ma_block_of(texture)` and `larp_d3d12ma_block_fill`). Only blocks
     under 50% full, emptiest first. Only handles that are complete, with no
     change open, not CPU-read, not loaded handles.
   - New placement must not land in a victim block. While a block is being
     emptied, the shim marks it "draining" so the best-fit search skips it.
   - Rate limit: at most 32 MB copied per frame (`LNX_VRAM_MOVE_MB`), only on
     frames where the copy queue is idle, none during loads.
3. **Pressure order** (`pressure.rs`): when use > target, in this order:
   compact holes → drop kept mips → (placeable copies stay in PC RAM) →
   governor steps texture detail down. Today the governor can drop texture
   detail while 775 MB of holes sit unused. That's the wrong order.

## Switches

- `LNX_VRAM=1`: on. Off: today's path, byte for byte.
- `LNX_VRAM_MOVE_MB=<n>`: copy budget per frame (default 32).
- `LNX_VRAM=report`: counts holes and the moves it would make, moves nothing.
  This is the first build to test.

- `LNX_VRAM_GENTLE=1` (with `LNX_VRAM=1`; unset, it goes with `LNX_VRAM_FIT`): compaction in small
  steps instead of the pass a second. See below. Not used together with
  `LARP_TEX_MAKE=recycle` (the pass a second runs then).

## Gentle compaction (`LNX_VRAM_GENTLE=1`)

Measured, 2026-12-24, 8 GB card, 32 MB heaps, `LNX_VRAM_CALM=1`: compaction sat out
371 of 416 passes. It begins 32 MB under the system's budget, and the layer held its
use about 100 MB under it, 230 MB over its own target. All that time 11 of 39 heaps
were under a quarter full, and the report's model said 6 or 7 (192 to 224 MB) could go
back for 7 to 15 MB copied. That model takes the pools as one and does not ask what may
move, so it is the most there could be, not a promise.

| | pass a second | gentle |
|---|---|---|
| begins | over the budget (CALM: 32 MB under) | over the layer's target |
| heaps emptied | under half full | under a quarter full (over the budget: half) |
| room asked for | in all heaps together | twice what moves, in the same pool, in heaps in use |
| new place | may make a heap | only where a heap in use has room, else the texture stays |
| at once | 32 MB, made by the submitting thread | 8 textures and 8 MB a frame (one texture may pass it), made on its own thread |
| over time | no limit | 8 MB a second, 64 MB saved up at most |
| when | any time | no long frame in the last second (over the budget: any time) |

What a texture goes through is the same as for every change of its levels: copied on
the card ahead of anything that may read the new one, its views made again after that,
the old one let go when the last submission that may name it has finished.

`LNX_VRAM_CALM` and `LNX_VRAM_ORDER` have no effect with it, so on a card under 10 GB the shipped `LNX_VRAM_CALM=1` has none. The stutter recorder says
which frames were long; with `LNX_STUTTERS=0` every moment counts as calm.

In the log, at the end of the `lnx-vram` line: heaps emptied and given up, textures
moved, those that found no room, the longest step, and steps held back. The line also
says (with either way) how many sparse heaps hold a texture compaction may not move:
those stay whatever it does.

## Fit to the budget (`LNX_VRAM_FIT`)

On by itself on a card with less than 10 GB of its own memory; `0` off, `1` on any card.

- Compaction is the gentle one unless `LNX_VRAM_GENTLE` says otherwise (still only with `LNX_VRAM=1`).
- The card's heaps of placed buffers are 64 MB long instead of 128 MB.
- When the use stays past the budget for 20 s all the same, streamed textures step down
  a level at 82 %, then 67 % of the usual distance. The nearest keep every level, none is
  more than one level under the game's choice, and it comes back when the use has been
  at the target for 30 s. `LARP_DYNAMIC_VRAM=1` takes its place where that is on.

It cannot reach memory that is in none of the layer's pools (the driver's, DLSS's). In 34
logs of an 8 GB card that was 1.3 to 1.5 GB without frame generation and 1.6 to 2.3 GB
with it.

## Empty space (`LNX_CARD_HEAP_MB`, `LNX_VRAM_WAITING`, both off)

Measured, 2026-12-25, 8 GB card, 10 minutes, medians: 848 MB reserved and empty. 382 MB of it lay in the
streamed textures' heaps (208 MB is the reserve kept on purpose), 450 MB in the 64 MB heaps of placed buffers.
Not in that figure: about 200 MB of geometry's 1 MiB chunks that no piece lies on.

- `LNX_CARD_HEAP_MB=16|32|64`: shorter heaps for the card's placed buffers. A piece over half of one keeps the
  usual heap. Geometry and ray tracing fell by 627 MB in that run and 1 of 27 heaps went back; shorter ones
  empty sooner. A model fed with the run's totals had 75 to 110 MB less empty at 16 MB, with four times the heaps
  made. Not measured in the game.
- `LNX_VRAM_WAITING=1` (gentle compaction): when no heap can be picked, up to two sparse heaps that only passing
  things hold take no new texture for up to 3 s; when all in one may move, it is emptied as usual. About 205 MB were
  stuck in heaps with something in them that could not move; how much of that is passing is not known.
- `LNX_VRAM_FULL=1` writes an `empty` line every 10 s: each heap, what lies in it, and why it cannot be emptied.

## What sits idle (`LNX_VRAM_FULL=1`)

Each `sample` line has, for each pool, the bytes on the card not used for over 5, 30 and 120 s (`idle_5s`, `idle_30s`,
`idle_120s`) and those it cannot say it of (`unknown`). `idle` has the sums. In `largest`, `idle_s` is null where it is
not known. It only measures.

A use is one the layer sees while the game's commands are recorded. Shaders also pick textures and buffers by a number
no call shows, so "no use seen" is not "idle": those bytes stay in `unknown`. `unseen_5s`, `unseen_30s` and
`unseen_120s` are the part of it that was in use before and has not been seen since. It is a guess.

| Pool | What is known |
| --- | --- |
| Streamed textures | Idle: those the layer keeps though the game let go of them. Others: in use when bound, else unknown |
| Texture objects | In use when bound, drawn into or copied, else unknown |
| Title memory copies | Every use, but for those shaders may pick by a number: unknown |
| Fed graphics heap, alias pool | Each heap as a whole, not its parts |
| Geometry pieces | In use when bound, by 1 MiB chunk, else unknown |
| Ray tracing, frame generation, uploads and the rest | Nothing: all unknown |

Memory in no pool (`no_pool`) and the empty part of the heaps (`free_*`) are in none of these figures.

## A full card keeps what is near (`LNX_NEAR_KEEP=1`, off)

Past the budget Windows moves heaps to the PC's memory by itself. With the residency tiers on, buffers, geometry and
targets are ranked above the streamed textures, so what is past the budget (about 560 MB of 1,200 MB of texture heaps in
the city, 29 Dec 2026, 8 GB card) comes out of the textures' heaps, which all have one rank.

Every 2 s on a full card, each heap is judged by how far the title takes its textures to be. The title asks for a
texture's levels by distance: all of them is near, one left out between, two or more far. The heaps worth least, as many
as cover the excess and 128 MB, at most half, go under the usual rank; the rest keep it. It works without `LNX_VRAM`.

- It ranks heaps, not textures: a heap holds near and far ones. In the `near keep` line, compare "near or not known" of
  the heaps ranked down and of the others. If the two are close, it does nothing useful.
- It knows what the title asks for, not what was drawn.
- `LNX_VRAM_FULL=1` writes the same figures in each `sample` line, under `near_keep`.

## Far textures leave early (`LNX_EARLY_ROOM=1`, off)

Past the budget Windows moves heaps when it likes, and a frame that needs one waits. With this, from 448 MB under the
budget on (`LNX_EARLY_ROOM=64` to `2048`: that many MB), streamed textures the title takes to be far are put in the PC's
memory by the layer: new ones at once, those on the card in steps of 8 MB a frame at most. One that is near again goes
back. At most 512 MB (`LNX_EARLY_ROOM_MAX_MB=16` to `4096`), and not while the PC has under 2 GB free or Windows
leaves the card under 1 GB of it.

- The card reads them over the bus, which is slower. So only far ones go.
- Far textures were 74 to 143 MB in two runs: it cannot bring a card 500 MB over its budget under it.
- The `early room` line says what lies there now and what was moved, every 30 s. Not run in the game yet.

## Ray tracing memory hardly used (`LNX_RT_THIN=1`, off)

Prebuilt structures lie in buffers of 4 MB in heaps of 64 MB, and a buffer goes back only once it is empty. With this,
nearly empty ones take nothing new, what is left in them is copied into the others, and they go back; a heap that holds
little else than that is emptied whole. At most 4 MB a frame. The `ray tracing thinning` line says what the buffers take,
what of it is used, and what was given back. Not run in the game yet.

`LNX_VRAM_FULL=1` writes both in each `sample` line, under `early_room` and `rt_thin`.

## The render targets' shared memory (`LNX_POOL_USED=1`, off)

The title's render targets lie over each other in one heap, as on the console. Its size follows the size the game renders at:
on one PC at 2560x1440, 578 MB with DLSS Balanced, 608 MB with Quality, and 989 MB with native, which renders 2.25 times the
pixels of Quality. Ray tracing adds 60 to 65 MB. The heap has room for targets the game never uses. The log says how many
were used and what they alone would take (`alias pool: ... the used ones alone would take`), after three minutes. The list is
kept for the next run. With `1`, a run with the same settings makes the heap for those only; the others get a second heap if
the game asks for one of them, which can stutter once. Not run in the game yet.

## Textures nothing shows any more

These are the kept textures. They go least recently used first as soon as the card is past the layer's target, and
`LARP_KEPT_MIPS_MB=<n>` holds them under n MB on any card
(F10 has it too; the 12 GB preset says 1,024, the 16 GB one 2,048). In 534 looks over two long runs on an 8 GB card (28 and
29 Dec 2026) they held 0 MB in the median, and at most 120 MB while the card was past its budget. So there is no second limit.

## Must-be-zero counters (logged every 5 s and at exit)

- moves whose new texture landed in a draining block
- moves exchanged while their handle had another change open
- textures retired while a list still named them (already counted by `host`)

## Steps

1. `report` mode: budget figures + holes + block fill + would-move list. No
   behaviour change. Test in game: confirm holes are mostly in a few sparse
   blocks.
2. Shim: block of a texture, block fill, draining flag. Unit-test with the
   allocator on a WARP device.
3. Relocate change in `mips.rs` + compactor loop. Test: holes go down, F9
   "reserved, empty" drops toward ~210 MB, no visual corruption, no device removed.
4. Pressure order: compactor before governor.
5. Once proven: `cardmem` becomes a thin wrapper over `lnxvram::budget`.

Credit: GPL-3.0-or-later like the rest of the project. It builds on Gimzzy's
`cardmem` / `mips` change machinery and on AMD's D3D12MA v3.3.0 (MIT).
