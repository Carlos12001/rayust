#!/bin/bash
#
# Build rayust and install it for the current user.

set -euo pipefail

readonly PROG="${0##*/}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
readonly BIN_DIR="${HOME}/.local/bin"
readonly DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}"
readonly COMPLETION_DIR="${DATA_DIR}/bash-completion/completions"
readonly MAN_DIR="${DATA_DIR}/man/man1"

# The colors of cargo, by name, so that each terminal shows its own.
header="" literal="" red="" yellow="" reset=""

#######################################
# Use colors when a stream is a terminal and NO_COLOR is not set.
# Globals:
#   header, literal, red, yellow, reset
# Arguments:
#   File descriptor: 1 for stdout, 2 for stderr.
#######################################
set_colors() {
  header="" literal="" red="" yellow="" reset=""
  if [[ -t "$1" && -z "${NO_COLOR-}" ]]; then
    header=$'\e[1;92m' literal=$'\e[1;96m' reset=$'\e[0m'
    red=$'\e[1;91m' yellow=$'\e[1;93m'
  fi
}

#######################################
# Print the help.
# Outputs:
#   The help, on stdout.
#######################################
usage() {
  set_colors 1
  cat <<EOF
Build rayust and install it for the current user

${header}Usage:${reset} ${literal}${PROG}${reset} [OPTIONS]

It needs no administrator rights and installs no other software. Run it
again to update: if rayust is on, it is started again.

${header}Options:${reset}
  ${literal}-h${reset}, ${literal}--help${reset}     Print help
  ${literal}-V${reset}, ${literal}--version${reset}  Print version

${header}Files:${reset}
  ${literal}~/.local/bin/rayust${reset}
  ${literal}~/.local/share/bash-completion/completions/rayust${reset}
  ${literal}~/.local/share/man/man1/rayust.1${reset}

${header}Environment:${reset}
  ${literal}XDG_DATA_HOME${reset}  Used instead of ~/.local/share
  ${literal}NO_COLOR${reset}       Disable colors in the output

${header}Exit status:${reset}
  ${literal}0${reset}  Success
  ${literal}1${reset}  Error
  ${literal}2${reset}  Wrong usage
EOF
}

warn() {
  printf '%s: %swarning:%s %s\n' "${PROG}" "${yellow}" "${reset}" "$*" >&2
}

die() {
  printf '%s: %serror:%s %s\n' "${PROG}" "${red}" "${reset}" "$*" >&2
  exit 1
}

main() {
  set_colors 2
  case "${1-}" in
    '') ;;
    -h | --help)
      usage
      exit 0
      ;;
    -V | --version)
      # The first version in the file is that of the program.
      sed -n 's/^version = "\(.*\)"$/rayust \1/p; T; q' "${root}/Cargo.toml"
      exit 0
      ;;
    *)
      printf "%s: unknown argument '%s'\n" "${PROG}" "$1" >&2
      printf "Try '%s --help' for more information.\n" "${PROG}" >&2
      exit 2
      ;;
  esac

  if ((EUID == 0)); then
    die "run it as your own user, without sudo"
  fi
  if ! command -v cargo >/dev/null; then
    die "Rust is needed to build it; see https://rustup.rs"
  fi

  cargo build --release --locked \
    --manifest-path "${root}/Cargo.toml" --target-dir "${root}/target"
  install -Dm755 "${root}/target/release/rayust" "${BIN_DIR}/rayust"
  install -Dm644 "${root}/completions/rayust.bash" "${COMPLETION_DIR}/rayust"
  install -Dm644 "${root}/man/rayust.1" "${MAN_DIR}/rayust.1"

  # The new version writes its own service file when it is turned on.
  if systemctl --user --quiet is-active rayust.service 2>/dev/null; then
    "${BIN_DIR}/rayust" off
    "${BIN_DIR}/rayust" on
  fi

  if [[ ":${PATH}:" != *":${BIN_DIR}:"* ]]; then
    warn "${BIN_DIR} is not in your PATH; add it to use the command"
  fi
  if [[ ! -e /usr/share/bash-completion/bash_completion ]]; then
    warn "the Tab key needs the package bash-completion"
  fi
}

main "$@"
