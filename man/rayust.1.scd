rayust(1) "rayust" "User Commands"

; SPDX-License-Identifier: GPL-3.0-or-later
; After a change, convert it: scdoc < man/rayust.1.scd > man/rayust.1

# NAME

rayust - animations over your windows while you are away from the keyboard

# SYNOPSIS

*rayust* [_OPTIONS_] [_COMMAND_]

# DESCRIPTION

*rayust* shows an animation, such as snow, over your windows when there has
been no input for a while. It fades away as soon as you move the mouse, click
or type. It is not a screen saver: the windows stay visible, and nothing is
locked.

It draws on a transparent layer above the windows. Clicks go through it, and
it never reads what you type: the desktop only tells it that you are away or
back.

Nothing is shown when the desktop is set to reduce motion, nor over a window
in full screen. A program that asks to keep the screen on, such as a video
player, also prevents it, unless *always* is on.

Without a command, it prints the help.

# COMMANDS

*on*
	Start the program in the background. The animation shows after
	*idle_seconds* without input, and hides on input.

*off*
	Stop the program. Nothing is left running.

*startup* on|off
	Set whether the program starts with the session. It does not start or
	stop it now.

*status*
	Show whether the program is on, whether it starts with the session,
	and its settings.

*themes*
	List the available themes, including your own.

*set* _SETTING_ _VALUE_
	Change a setting. It applies at once if the program is on. The word
	*set* can be left out. See *SETTINGS*.

*preview* [_THEME_] [*-s* _SECONDS_]
	Show a theme now, by default the one in the settings. It ends by
	itself after _SECONDS_ (15 by default), not on input.

*run*
	Do the same as *on*, but in the foreground, until it is interrupted.
	It is useful to see errors, or on a system without systemd. Turn the
	program off first, or there will be two.

*help* [_COMMAND_]
	Print the help of the program or of a command.

# OPTIONS

*-h*, *--help*
	Print the help.

*-V*, *--version*
	Print the version.

*-s*, *--seconds* _SECONDS_
	With *preview*, the time to show the theme.

# SETTINGS

*idle_seconds* _SECONDS_
	Time without input before the animation shows. The default is 30.

*fps* _NUMBER_
	Maximum frames per second, from 1 to 1000. Fewer use less energy. The
	default is 60.

*always* on|off
	Show the animation all the time, even on input. The default is off.

*on_battery* on|off
	Show the animation on battery power. The default is on.

*mode* auto|dark|light
	Colors to use. With auto they follow the desktop. The default is auto.

*theme* _NAME_
	Theme to show. The default is snow.

# EXIT STATUS

*0*
	Success.

*1*
	Error.

*2*
	Wrong usage.

# ENVIRONMENT

*XDG_CONFIG_HOME*
	Used instead of _~/.config_.

*WAYLAND_DISPLAY*
	Wayland session to draw on.

*NO_COLOR*
	Disable colors in the output.

# FILES

_~/.config/rayust/config.toml_
	The settings, one in each line. There, on and off are written true
	and false.

_~/.config/rayust/themes/_
	Your own themes, each in a folder with its name.

_~/.config/systemd/user/rayust.service_
	The service that runs the program, written by *on* and *startup on*.

# EXAMPLES

Start it now and with each session:

```
rayust on
rayust startup on
```

Wait one minute before it shows:

```
rayust set idle_seconds 60
```

See the fireflies for 30 seconds:

```
rayust preview fireflies -s 30
```

# BUGS

It needs a Wayland desktop with the wlr-layer-shell protocol, such as KDE
Plasma. GNOME does not support it.

Report bugs at <https://github.com/Carlos12001/rayust/issues>.

# SEE ALSO

*systemctl*(1)

How to make a theme is explained at <https://github.com/Carlos12001/rayust>.
