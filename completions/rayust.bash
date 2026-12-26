# Completion of the rayust command for Bash.

_rayust() {
  local settings="idle_seconds fps always on_battery mode theme"
  local commands="on off toggle startup status themes set preview run help"
  local current="${COMP_WORDS[COMP_CWORD]}"
  local options=""
  local -a words=("${COMP_WORDS[@]:1:COMP_CWORD-1}")

  # The word "set" can be left out, so what follows it is the same.
  if [[ "${words[0]-}" == "set" ]]; then
    words=("${words[@]:1}")
    commands=""
    # These are commands, not settings.
    [[ "${words[0]-}" =~ ^(startup|preview)$ ]] && return
  fi

  case "${#words[@]}:${words[0]-}" in
    0:) options="${commands} ${settings}" ;;
    1:theme) options="$(rayust themes 2>/dev/null)" ;;
    1:mode) options="auto dark light" ;;
    1:always | 1:on_battery) options="on off" ;;
    1:fps) options="30 60 120" ;;
    1:idle_seconds) options="10 30 60 300" ;;
    1:startup) options="on off" ;;
    1:preview) options="$(rayust themes 2>/dev/null) --seconds" ;;
    2:preview) options="--seconds" ;;
  esac
  mapfile -t COMPREPLY < <(compgen -W "${options}" -- "${current}")
}

complete -F _rayust rayust
