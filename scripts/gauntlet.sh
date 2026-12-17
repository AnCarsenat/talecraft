#!/usr/bin/env bash
# The Talecraft gauntlet: every check a change must pass before review.
# See AGENTS.md §3. CI runs exactly this script.
#
#   scripts/gauntlet.sh          all stages
#   scripts/gauntlet.sh --fast   stages 1-4 (format, lint, build, tests) for inner loops
#   scripts/gauntlet.sh --list   list the stages
#
# A stage either passes, fails (the script stops and exits 1), or is "n/a" when what
# it checks does not exist yet (for example, no Godot project). A stage is never
# skipped because a tool is missing: a missing tool is a failure with an install hint.

set -euo pipefail
cd "$(dirname "$0")/.."

export INSTA_UPDATE=no        # snapshot mismatches fail instead of writing new files
export CARGO_TERM_COLOR="${CARGO_TERM_COLOR:-always}"

STAGES=(fmt clippy build test protocol walkthroughs snapshots godot deny secrets)
TITLES=("Format" "Lint" "Build" "Tests" "Protocol schema" "Scenario walkthroughs"
        "TUI snapshots" "Godot headless" "Supply chain" "Secrets scan")

if [[ -t 1 ]]; then B=$'\e[1m'; G=$'\e[32m'; R=$'\e[31m'; Y=$'\e[33m'; D=$'\e[2m'; N=$'\e[0m'
else B=; G=; R=; Y=; D=; N=; fi

na() { echo "        ${D}$1${N}"; exit 100; }   # runs inside the stage subshell

need() { # need <tool> <install hint>
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "${R}missing tool: $1${N}  install: $2" >&2
    return 1
  fi
}

find_gitleaks() {
  if [[ -n "${GITLEAKS:-}" ]]; then echo "$GITLEAKS"
  elif command -v gitleaks >/dev/null 2>&1; then command -v gitleaks
  elif [[ -x "$HOME/go/bin/gitleaks" ]]; then echo "$HOME/go/bin/gitleaks"
  fi
}

stage_fmt() { cargo fmt --all --check; }

stage_clippy() { cargo clippy --workspace --all-targets --locked -- -D warnings; }

stage_build() { cargo build --workspace --all-targets --locked; }

stage_test() {
  cargo test --workspace --locked
  packaging/appimage/test-apprun.sh
  scripts/test-install.sh
}

stage_protocol() {
  [[ -f protocol/schema.json ]] || na "no protocol/schema.json yet (milestone M2)"
  cargo run -q --locked -p talecraft-cli -- schema --check protocol/schema.json
}

stage_walkthroughs() {
  [[ -d scenarios ]] && find scenarios -name '*.walk' -print -quit | grep -q . \
    || na "no *.walk files under scenarios/ yet"
  cargo run -q --locked -p talecraft-cli -- test scenarios
}

stage_snapshots() {
  # Snapshot tests themselves run in stage 4 with INSTA_UPDATE=no.
  # Here we make sure no unreviewed snapshot files are lying around.
  local pending
  pending=$(find . -path ./target -prune -o \( -name '*.snap.new' -o -name '*.pending-snap' \) -print)
  if [[ -n "$pending" ]]; then
    echo "${R}unreviewed snapshots:${N}"; echo "$pending"
    echo "review them with: cargo insta review"
    return 1
  fi
}

stage_godot() {
  [[ -f godot/project.godot ]] || na "no godot/ project yet (milestone M5)"
  need godot "Godot 4.7+, https://godotengine.org/download"
  # The extension built in stage 3, and the extension list Godot reads at startup
  # (normally written by the editor; writing it avoids running the editor at all).
  mkdir -p godot/bin godot/.godot
  cp target/debug/libtalecraft_godot.so godot/bin/
  echo "res://talecraft.gdextension" > godot/.godot/extension_list.cfg
  # GDScript parse and type check with Godot's own parser (no extra tools needed).
  local script
  while IFS= read -r script; do
    godot --headless --path godot --check-only -s "res://${script#godot/}" > /dev/null 2>&1 \
      || { echo "GDScript errors in $script:"; godot --headless --path godot --check-only -s "res://${script#godot/}" 2>&1 | grep -i error; return 1; }
  done < <(find godot -name '*.gd' -not -path 'godot/.godot/*' | sort)
  # A folder of its own, so the tests never touch your scenarios, saves or keys.
  local folder rc=0
  folder=$(mktemp -d)
  XDG_DATA_HOME="$folder/godot" TALECRAFT_KEYRING=off \
    godot --headless --path godot -s tests/run.gd -- --folder="$folder/talecraft" || rc=$?
  rm -rf "$folder"
  return $rc
}

stage_deny() {
  if ! cargo deny --version >/dev/null 2>&1; then   # cargo also finds tools in ~/.cargo/bin
    echo "${R}missing tool: cargo-deny${N}  install: cargo install --locked cargo-deny" >&2
    return 1
  fi
  cargo deny --log-level error check
}

stage_secrets() {
  local gl; gl=$(find_gitleaks)
  if [[ -z "$gl" ]]; then
    need gitleaks "pacman -S gitleaks | brew install gitleaks | go install github.com/zricethezav/gitleaks/v8@latest"
  fi
  "$gl" git --no-banner --redact .   # committed history
  # Working tree: tracked + untracked files, minus .gitignore'd ones (target/, .env...).
  local tree; tree=$(mktemp -d); trap 'rm -rf "$tree"' RETURN
  git ls-files -co --exclude-standard -z | xargs -0 -r cp --parents -t "$tree" 2>/dev/null || true
  "$gl" dir --no-banner --redact "$tree"
}

run_stage() { # run_stage <index>
  local i=$1 name=${STAGES[$1]} title=${TITLES[$1]} start rc
  printf '%s[%2d/%d] %s%s\n' "$B" $((i + 1)) "${#STAGES[@]}" "$title" "$N"
  start=$(date +%s)
  set +e; ( set -e; "stage_$name" ); rc=$?; set -e
  local secs=$(( $(date +%s) - start ))
  if (( rc == 0 )); then
    printf '        %sok%s %s(%ss)%s\n' "$G" "$N" "$D" "$secs" "$N"; RESULTS+=("ok    $title")
  elif (( rc == 100 )); then
    printf '        %sn/a%s\n' "$Y" "$N"; RESULTS+=("n/a   $title")
  else
    printf '        %sFAIL%s %s(%ss)%s\n' "$R" "$N" "$D" "$secs" "$N"; RESULTS+=("FAIL  $title")
    summary; exit 1
  fi
}

summary() {
  echo; echo "${B}Gauntlet summary${N}"
  printf '  %s\n' "${RESULTS[@]}"
}

main() {
  local last=$(( ${#STAGES[@]} - 1 ))
  case "${1:-}" in
    --fast) last=3 ;;
    --list) for i in "${!STAGES[@]}"; do printf '%2d  %s\n' $((i + 1)) "${TITLES[$i]}"; done; exit 0 ;;
    "") ;;
    *) echo "usage: $0 [--fast|--list]" >&2; exit 2 ;;
  esac
  RESULTS=()
  for i in $(seq 0 "$last"); do run_stage "$i"; done
  summary
  if (( last < ${#STAGES[@]} - 1 )); then echo "${Y}fast run: run the full gauntlet before marking a PR ready${N}"; fi
  echo "${G}${B}gauntlet passed${N}"
}

main "$@"
