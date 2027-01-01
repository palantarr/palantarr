# Reading a rendered chart, sourced by the chart checks. A render goes to a
# command through a pipe, never a here-string: Git Bash deadlocks writing
# one past 64 KiB.

# Whether a render ($1) has, or lacks, a text ($2); a failure says $3 and
# sets fail.
has() { [[ $1 == *"$2"* ]] || { echo "FAIL $3"; fail=1; }; }
lacks() { [[ $1 != *"$2"* ]] || { echo "FAIL $3"; fail=1; }; }

# A render's ($1) documents, each ended by \x1e: `while IFS= read -r -d $'\x1e' d`.
docs() { printf '%s\n' "$1" | awk 'BEGIN{RS="\n---"} {printf "%s\x1e", $0}'; }

# The document of kind $2 named $3.
doc() { printf '%s\n' "$1" | awk -v k="kind: $2" -v n="  name: $3" 'BEGIN{RS="\n---"} index($0, k) && index($0, n "\n")'; }

# A container's env entry $2 and the lines after it.
env() { printf '%s\n' "$1" | grep -A6 -- "- name: $2\$"; }
