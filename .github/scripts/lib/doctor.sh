# The stack checks' reading of the Doctor (GET /api/v1/doctor), sourced by
# palantarr.sh's verify and check-compose-stack.sh.

# Whether the Doctor's answer ($1) is healthy, demo-books' own check
# included. $2 holds words: with every-plugin, plugins with no upstream
# given fail their own checks (plugin-check:, plugin-config:) and leave it
# amber: those are let through, the rest must pass. With no-demo, the demo
# plugins don't run, so demo-books' check isn't looked for. With
# without:<plugin>, what gives that plugin something was left out, its
# settings not given: what the plugin then says it needs is let through.
doctor_healthy() {
  # What's left of a check after its id: where it's resolved is a list of objects in it.
  local d="$1" healthy='"health":"green"' w in='([^{}]|\{[^{}]*\})*'
  if [[ " ${2:-} " == *" every-plugin "* ]]; then
    healthy='"health":"(green|amber)"'
    d="$(printf '%s' "$d" | sed -E 's/\{"id":"plugin-(check|config):[^{}]*"ok":false'"$in"'\}//g')"
  fi
  for w in ${2:-}; do
    [[ "$w" == without:* ]] || continue
    healthy='"health":"(green|amber)"'
    d="$(printf '%s' "$d" | sed -E "s/\{\"id\":\"needs:${w#without:}\"[^{}]*\"ok\":false$in\}//g")"
  done
  printf '%s' "$d" | grep -Eq "$healthy" && ! printf '%s' "$d" | grep -q '"ok":false' \
    && { [[ " ${2:-} " == *" no-demo "* ]] \
      || printf '%s' "$d" | grep -q '"id":"plugin-check:demo-books:catalogue","label":"Demo books: Catalogue readable","ok":true'; }
}
