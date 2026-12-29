# Warnings before you play

When you press **Play**, the launcher checks the PC and lists what it is short of. Nothing is listed on a PC that has what the game needs. You choose **Start anyway** or **Cancel start**. The same list is under **Help & tools, Check this PC**.

New in the 2.2.0 pre-release: 2.1.1 does not have it.

| Level | Meaning |
| --- | --- |
| **Extreme** (dark purple) | The game runs far worse than the PC could. Fix this first. |
| **High** (red) | The game may not start, may crash, or runs very badly. |
| **Medium** | Stutter, slow loading or lower FPS, sometimes a crash. |
| **Low** | Worth doing when you have time. |

## What each one means

| Level | Warning | When it is said | What to do |
| --- | --- | --- | --- |
| Extreme | One stick of RAM | The motherboard reports one removable module. The memory then most likely runs on one channel, with about half the bandwidth of two. Extreme is the project's own choice for this game, not a measurement. | Add a second stick of the same size and speed, in the slot the motherboard's manual names (often A2 and B2). |
| High | Processor without AVX2 (or another part of x86-64-v3: the warning names what is missing) | Intel before 2013, or some older budget processors. The game does not start. | There is no setting for this: the program is built for it. |
| High | Card without ray tracing | An NVIDIA card without "RTX" in its name (GTX, GT, MX). | Use an RTX 20 series card or newer. |
| High or Medium | Little video memory | 4 GB or less: High. 6 GB: Medium. | Use the **Low-end PC** or **Performance** preset. |
| High or Medium | Little RAM | 8 GB or less: High. 12 GB or less: Medium. | Close browsers and other programs, or add RAM. |
| Medium | Page file off or tiny | Under 31 GB of RAM, with next to no page file. | Let Windows manage the page file (System Properties, Advanced, Performance, Virtual memory). |
| Medium | Resizable BAR off | GeForce RTX 30 series and newer. RTX 20 cards do not have it, so nothing is said. | In the BIOS, turn on **Re-Size BAR Support** and **Above 4G Decoding**, with CSM off. |
| High | NVIDIA developer driver 635.05 | It cannot build the game's ray tracing shaders. | Install a normal GeForce driver. |
| Medium | Driver 616.x on an RTX 50 card | It can crash while shaders are built. | Use another version. |
| Medium | Driver 621 with DLSS frame generation (not in the pre-release yet) | RTX 40 and 50, frame generator set to DLSS. In the crash reports another port got, PCs on 621 crashed far more often than on 617. That is a count, not a proven cause, and says nothing about later drivers. | If the game crashes, set **Frame generator** to fsr, or try another driver. |
| Medium | 3x or more frame generation on a 60 Hz screen (not in the pre-release yet) | The main screen cannot show the extra frames. Only the main screen is looked at. | Use 2x. |
| Medium or Low | Old driver | Over a year old: Medium. Over six months: Low. A 617 driver on RTX 40 and 50 is not called old (not in the pre-release yet). | Update it, above all before you report a problem. **Check this PC** suggests it from three months on, without stopping a start. |
| High | NVIDIA setting not applied | The game will not start without it. | Press **Fix NVIDIA setting**, then **Set it**. Windows asks for administrator rights. |

## What is not checked

- AMD and Intel cards: the game is untested on them, and no warning says so.
- Memory speed, and which slots the sticks are in.
- The driver, where Windows lists several versions for one card. **Check this PC** says so.
- Laptops and handhelds with soldered memory are never reported as having one stick.

The limits are in [`launcher/app/src/warn.rs`](../launcher/app/src/warn.rs).
