# Test a new theme

Follow these steps before publishing a theme. They check that it works, that
it looks right, and that it does not cost too much.

## 1. Add it to the program

1. Put its folder in `themes/`.
2. Add it, with its images, to `BUILT_IN` in `src/theme.rs`.
3. Add it to the table of themes in the [README](../README.md), and to the
   `theme` setting in the help, in `src/main.rs`.

## 2. Run the automatic tests

```sh
cargo test
```

They go through every theme on their own, so a new one needs no new test:

| Test | What it catches |
| --- | --- |
| Every folder and image is in the program | A theme that was not added, or not completely |
| It can be seen in both modes, sizes and scales | A wrong color or an image that is too thin |
| No figure is cut when it turns | A figure that loses its border |
| Ten minutes of movement | Figures that get lost outside the screen |
| Lights go fully on and off | A `blink` that never shows |

## 3. Measure what it costs

```sh
cargo build --release
scripts/measure-theme.sh fireflies
```

It takes about 50 seconds; leave the computer alone meanwhile. The theme
passes when it costs at most 1.5 times what `snow` does, and uses less than
15 MB. If it says that something else was using KWin, run it again.

When a theme costs too much, lower `count` or `size` first.
[Performance](performance.md) tells what is slow and why.

## 4. Look at it

```sh
target/release/rayust preview fireflies --seconds 30
```

| Look for | How |
| --- | --- |
| It can be seen on any window | Put it over a white window and over a black one |
| It moves smoothly | Follow one figure; none should appear or vanish at once |
| It does not get in the way | Click and type in the window below |
| Full screen stays clean | Play a video in full screen: nothing over it |
| It works on every screen | Look at each one, also with another scale |
| Both modes look right | Change the desktop between light and dark, and repeat |

Then turn it on with `rayust set theme fireflies` and check that it goes away
when you move the mouse.
