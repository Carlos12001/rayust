# How the cost was brought down

Snow is decoration, so it should cost close to nothing. This page tells what
was measured, what was slow, and what changed. The summary, with 40 flakes
at 60 frames per second:

| | First drawing | Now |
| --- | --- | --- |
| Program | 4.8 % | **1.4 %** |
| KWin | 24 % | **15 %** |
| Memory of the program | 35 MB | **7 MB** |
| Program while it waits | 0 % | 0 % |

Percentages are of one processor core. KWin, the part of Plasma that puts the
windows on the screen, uses 3 to 5 % without snow.

The main lesson: **the program was never the expensive part**. Most of the
work was done by KWin, because of the way the program handed it the frames.

## Nothing to do while waiting

The program does not check the time or the keyboard in a loop. It asks the
desktop, through `ext-idle-notify`, to be told after 30 seconds without
input, and sleeps until then. In a test of 5 seconds it was not woken once.

Everything needed for drawing is made when the snow starts and freed when it
ends, so waiting takes 5 MB of memory.

## The steps

The first version had one transparent image as large as the screen and drew
every flake on it. These are the changes, in order. Each row was compared
with the one before it, on the same day and the same computer.

| Change | Program | KWin | Memory |
| --- | --- | --- | --- |
| Start: one large image | 4.8 % | 24 % | 35 MB |
| Keep the turned flakes | 2.1 % | 24 % | 35 MB |
| One small surface for each flake | 1.4 % | 15 % | 7 MB |

### Fewer flakes

With an early version, the number of flakes was changed to see what the cost
depended on:

| Flakes | Program | KWin |
| --- | --- | --- |
| 1 | 1.2 % | 13 % |
| 20 | 2.7 % | 23 % |
| 40 | 5.0 % | 25 % |
| 70 | 8.0 % | 30 % |

The theme went from 70 flakes to 40. The table also held two clues. The
program's cost grew with each flake, so drawing them was its slow part. The
cost of KWin jumped between 1 and 20 flakes and then grew little, which was
explained only later.

### Keep the turned flakes

Turning an image is slow: each pixel is a mix of four others. It was done for
every flake in every frame, although a flake turns less than one degree in
that time.

Now a flake is drawn again only after turning 3 degrees, which moves its
border by about one pixel. Until then the same image is used. This cut the
cost of the program by more than half, and did nothing for KWin.

### One small surface for each flake

A profile of KWin, taken with `perf` while it snowed, showed 37 % of its time
in one single loop that copies memory. At the speed of this computer, that
is about 15 MB for each frame: the size of the whole screen, although the
flakes cover a very small part of it.

The reason is in the [source of KWin][kwin-texture] 6.8.4. A program tells it
which areas of an image changed. With one or two areas, it copies those. With
three or more, it copies the smallest rectangle that holds them all:

```cpp
static Region simplifyDamage(const Region &damage)
{
    if (damage.rects().size() < 3) {
        return damage;
    } else {
        return damage.boundingRect();
    }
}
```

Flakes are spread over the whole screen, so that rectangle was the whole
screen, 60 times per second. It also explains the jump between 1 and 20
flakes.

Now each flake is a small surface of its own, about as large as the flake.
To move it, the program sends its new position and KWin copies nothing. A
flake is copied only when it has turned enough to be drawn again. The large
image is gone, and with it most of the memory.

### Let the compositor change the brightness

Fireflies flash, so their opacity changes in almost every frame. At first
each step was a new drawing, sent again to KWin. Now the program sends only
a number, through the protocol `wp_alpha_modifier_v1`, and KWin applies it
to the image it already has:

| Fireflies | Program |
| --- | --- |
| A new drawing for each step | 8.2 % |
| Only a number | 1.0 % |

This was measured on another day, with two screens and the processor in its
`balanced` mode, so compare it only with itself. In that same test `snow`
used 3.8 %. A desktop without the protocol still gets the first way.

A firefly that is dark sends nothing at all until it lights up.

## Details that matter

| Detail | Why |
| --- | --- |
| Positions are rounded to pixels of the screen | Flakes stay sharp, and one that has not moved a whole pixel sends nothing |
| Each image is a little larger than its surface | A surface can only be placed at whole units, which are 1.5 pixels at a scale of 150 %. Showing another part of the image does the rest |
| Frames are timed from when the last one was due | The screen has 144 frames per second, not a multiple of 60. The first version drew 72 instead of 60 |
| The layer is below windows in full screen | It does not get in the way of games and videos |

## What is left

A single flake already cost KWin 13 %. That is about the price of putting 60
new frames per second on this screen, and no change in this program can avoid
it. The only setting that lowers it is `fps`:

| Setting | Program | KWin |
| --- | --- | --- |
| `fps = 60` | 1.4 % | 15 % |
| `fps = 30` | 1.0 % | 10 % |

## Measure it again

The numbers above come from a laptop with an Intel Core i7-12650H, on a
2560x1440 screen at 144 Hz and a scale of 150 %, with KWin 6.8.4. Intel
graphics draw the desktop, and an NVIDIA RTX 3050 sends it to the screen.
Each measurement took 6 seconds, so a difference of one point means nothing.

1. Show the snow for long enough.

   ```sh
   rayust preview -s 30 &
   ```

2. Save this as a script and run it with the name of a process, `rayust` or
   `kwin_wayland`. It prints the percentage of one core used in 6 seconds.

   ```sh
   #!/bin/bash
   # Print how much of one core a process uses.
   set -euo pipefail

   pid="$(pgrep -xn "$1")"

   # Nanoseconds of processor used by all the threads of the process.
   used() {
     cat "/proc/${pid}"/task/*/schedstat | awk '{ s += $1 } END { print s }'
   }

   before="$(used)"
   sleep 6
   after="$(used)"
   awk -v a="${before}" -v b="${after}" \
     'BEGIN { printf "%.1f %%\n", (b - a) / 6 / 1e7 }'
   ```

3. To see where KWin spends its time, record it while it snows. This needs
   root, because KWin has a privilege that hides it from normal users.

   ```sh
   sudo perf record -g -p "$(pgrep -x kwin_wayland)" -- sleep 9
   sudo perf report
   ```

Compare a change with the version before it in the same session, and measure
KWin without snow first: its cost depends on what else is on the screen.

[kwin-texture]: https://github.com/KDE/kwin/blob/v6.8.4/src/scene/opengl/texture.cpp
