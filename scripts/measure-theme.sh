#!/bin/bash
#
# Compare what a theme costs with the snow theme.

set -euo pipefail

readonly PROG="${0##*/}"
readonly SECONDS_EACH=5
readonly MAX_RATIO=1.5
readonly MAX_MEMORY_MB=15

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
readonly RAYUST="${root}/target/release/rayust"

usage() {
  cat <<EOF
${PROG} - compare what a theme costs with the snow theme

Usage:
  ${PROG} <theme>

Shows both themes twice, for about 50 seconds in all, and prints how much of
one processor core the program and KWin use. Leave the computer alone while
it runs. If rayust is on, it is turned off meanwhile and on again at the end.

Options:
  -h, --help  Show this help

Exit status:
  0  The theme costs at most ${MAX_RATIO} times what snow does
  1  It costs more, or it could not be measured
  2  Wrong usage
EOF
}

die() {
  printf '%s: error: %s\n' "${PROG}" "$*" >&2
  exit 1
}

# Print the microseconds of processor a process has used.
used() {
  cat "/proc/$1"/task/*/schedstat \
    | awk '{ s += $1 } END { printf "%d", s / 1000 }'
}

# Print two amounts of microseconds as a percentage of one core.
percent() {
  awk -v a="$1" -v b="$2" -v s="${SECONDS_EACH}" \
    'BEGIN { printf "%.1f", (b - a) / s / 10000 }'
}

# Print what KWin uses with nothing shown.
measure_alone() {
  local before
  before="$(used "${kwin}")"
  sleep "${SECONDS_EACH}"
  percent "${before}" "$(used "${kwin}")"
}

# Show a theme; print the program, KWin and the memory in MB.
measure_theme() {
  local pid program_before kwin_before program kwin_used memory
  "${RAYUST}" preview "$1" --seconds "$((SECONDS_EACH + 3))" &
  pid=$!
  # Past the fade in, which costs more than the rest.
  sleep 2.5
  program_before="$(used "${pid}")"
  kwin_before="$(used "${kwin}")"
  sleep "${SECONDS_EACH}"
  program="$(percent "${program_before}" "$(used "${pid}")")"
  kwin_used="$(percent "${kwin_before}" "$(used "${kwin}")")"
  memory="$(awk '/^VmRSS/ { printf "%.1f", $2 / 1024 }' "/proc/${pid}/status")"
  wait "${pid}"
  printf '%s %s %s\n' "${program}" "${kwin_used}" "${memory}"
}

main() {
  local theme="${1-}" name
  case "${theme}" in
    -h | --help)
      usage
      exit 0
      ;;
    '' | -*)
      printf '%s: a theme is needed\n' "${PROG}" >&2
      printf "Try '%s --help' for more information.\n" "${PROG}" >&2
      exit 2
      ;;
  esac
  [[ -x "${RAYUST}" ]] || die "build it first: cargo build --release"
  kwin="$(pgrep -xo kwin_wayland)" || die "KWin is not running"

  # Two copies at once would be measured together.
  if systemctl --user --quiet is-active rayust.service; then
    trap 'systemctl --user start rayust.service' EXIT
    systemctl --user stop rayust.service
  fi

  local results=""
  results+="alone 0 $(measure_alone) 0"$'\n'
  for name in snow "${theme}" snow "${theme}"; do
    # The second word tells apart the theme when it is snow itself.
    results+="shown ${name} $(measure_theme "${name}")"$'\n'
  done
  results+="alone 0 $(measure_alone) 0"$'\n'

  awk -v theme="${theme}" -v ratio="${MAX_RATIO}" \
    -v max_memory="${MAX_MEMORY_MB}" '
    $1 == "alone" { alone[++n] = $3; next }
    $1 == "shown" {
      program[$2] += $3 / 2; kwin[$2] += $4 / 2
      if ($5 > memory[$2]) memory[$2] = $5
      runs[$2]++
    }
    END {
      base = (alone[1] + alone[2]) / 2
      printf "KWin alone: %.1f %%, then %.1f %%\n", alone[1], alone[2]
      for (name in runs) {
        # Snow against itself is shown four times instead of two.
        program[name] *= 2 / runs[name]; kwin[name] *= 2 / runs[name]
        cost[name] = program[name] + kwin[name] - base
        printf "%s: program %.1f %%, KWin %.1f %%, %.1f MB\n", \
          name, program[name], kwin[name], memory[name]
      }
      gap = alone[1] - alone[2]
      if (gap < 0) gap = -gap
      if (gap > 5 || cost["snow"] <= 0) {
        print "Something else was using KWin: measure again."
        exit 1
      }
      result = cost[theme] / cost["snow"]
      printf "%s costs %.2f times what snow does (limit %.1f)\n", \
        theme, result, ratio
      if (memory[theme] > max_memory) {
        printf "It uses more than %d MB\n", max_memory
        exit 1
      }
      exit result > ratio
    }' <<<"${results}"
}

main "$@"
