# rayust

Animations over your windows when you leave the keyboard and mouse alone for
30 seconds. They fade away as soon as you come back. It is not a screen
saver: your windows stay visible, and nothing is locked.

An animation is a theme: a folder with images and a text file that says how
they move. You can [make your own](#make-a-theme) without programming. The
program comes with these:

| Theme | What it shows |
| --- | --- |
| `snow` | Snowflakes that fall |
| `fireflies` | Lights that float and flash |

It works on KDE Plasma 6 with Wayland, where it is tested, and can start with
the session.

The name joins Ray, the firefly of *The Princess and the Frog* who spends his
nights looking at a star, and Rust, the language it is written in.

## Use it

1. Download it.

   ```sh
   git clone https://github.com/Carlos12001/rayust.git
   cd rayust
   ```

2. Build it. This needs [Rust][rust].

   ```sh
   cargo build --release
   ```

3. Install it in `~/.local/bin`, which must be in your `PATH`.

   ```sh
   install -Dm755 target/release/rayust ~/.local/bin/rayust
   ```

4. Try it. This shows the animation at once, without waiting, and ends by
   itself after 15 seconds.

   ```sh
   rayust preview
   ```

5. Start it in the background. From now on, the animation appears each time
   you leave the keyboard and mouse alone for 30 seconds, and stays until you
   come back.

   ```sh
   rayust on
   ```

6. Make it start with each session too.

   ```sh
   rayust startup on
   ```

To complete commands, settings and themes with the `Tab` key in Bash, install
this file too, and open a new terminal. It needs the package
`bash-completion`.

```sh
install -Dm644 completions/rayust.bash \
  ~/.local/share/bash-completion/completions/rayust
```

After building a new version, repeat step 3 and then run `rayust off`
and `rayust on`.

| Command | What it does |
| --- | --- |
| `rayust on`, `off` | Start or stop the program now; `off` leaves nothing running |
| `rayust startup on`, `startup off` | Start it with each session, or not |
| `rayust toggle` | Show it now and stay; again, show it only when you are away |
| `rayust status` | Show whether it is on, and the settings |
| `rayust themes` | List the themes there are, yours too |
| `rayust set NAME VALUE` | Change a setting |
| `rayust preview` | Show a theme at once, for 15 seconds; `-s 60` for 60 |
| `rayust run` | Wait in the terminal, without the service |

## Settings

Each setting is changed with `rayust set NAME VALUE`, and applies at once:

| To change | Type | At first |
| --- | --- | --- |
| Seconds without input before it appears | `rayust set idle_seconds 60` | `30` |
| Frames per second; fewer use less energy | `rayust set fps 30` | `60` |
| Show it all the time, or only when away | `rayust set always on` or `off` | `off` |
| Show it on battery power | `rayust set on_battery on` or `off` | `on` |
| Colors; `auto` follows the desktop | `rayust set mode auto`, `dark` or `light` | `auto` |
| What to show; `rayust themes` lists them | `rayust set theme fireflies` | `snow` |

The word `set` can be left out: `rayust mode light` does the same. To see the
current settings, type `rayust status`. To see how the animation looks with
them, type `rayust preview`.

They are kept in `~/.config/rayust/config.toml`, where `on` and `off`
are written `true` and `false`. After changing the file by hand, turn the
program off and on.

Nothing is shown when the desktop is set to reduce motion. While it waits
for you to be away, a program that asks to keep the screen on, such as a
video player, also stops it.

## Make a theme

1. Copy the snow theme under a new name.

   ```sh
   mkdir -p ~/.config/rayust/themes
   cp -r themes/snow ~/.config/rayust/themes/leaves
   ```

2. Change the SVG images and `theme.toml` in the new folder.

3. Look at the result.

   ```sh
   rayust preview leaves
   ```

Each figure has one color, chosen at random from the theme's. These are the
keys of `theme.toml`:

| Key | Meaning |
| --- | --- |
| `images` | The SVG files, one figure in each |
| `count` | How many figures on each screen, up to 500 |
| `size` | Smallest and largest size, in pixels |
| `path` | `"fall"`, or `"float"` to wander in any direction |
| `speed` | Slowest and fastest, in pixels per second |
| `sway` | How far a figure drifts to the sides, in pixels |
| `spin` | The fastest turn, in degrees per second |
| `blink` | Shortest and longest time between flashes, in seconds |
| `[dark]`, `[light]` | `colors` and `outline` for each mode |

A color is `"#rrggbb"`, `"accent"` for the accent color of the desktop, or
`"image"` to keep the colors of the image. `path`, `sway`, `spin`, `blink`
and `outline` are optional.

## How it works

The desktop tells the program when you are away, through the Wayland
protocol `ext-idle-notify`, so it never sees what you type. The figures are on a
transparent layer (`wlr-layer-shell`) that lets clicks through. GNOME does
not support these layers, so the program does not work there.

Each figure is a small image of its own, which the desktop only has to move.
It is drawn again when it has turned enough to notice.

| File | What is in it |
| --- | --- |
| `src/main.rs` | The command line and its help |
| `src/config.rs` | The settings |
| `src/service.rs` | The start with the session |
| `src/desktop.rs` | Dark mode, accent color and battery |
| `src/theme.rs` | Themes and their figures |
| `src/scene.rs` | The movement |
| `src/overlay.rs` | The figures on one screen |
| `src/app.rs` | When to show and hide it |

## Documentation

| Document | What it tells |
| --- | --- |
| [Performance](docs/performance.md) | What it costs, how that was brought down, and how to measure it |
| [Test a new theme](docs/testing-themes.md) | What to check before publishing one |

## License

[GPL-3.0-or-later](LICENSE)

[rust]: https://rustup.rs
