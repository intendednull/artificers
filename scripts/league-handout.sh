#!/usr/bin/env bash
# Hand a prepared league round to its entrants, and take their submissions back. Starts no model, plays no match.
#   LEAGUE_RUNNER=path/to/league scripts/league-handout.sh give SEASON ROUND
#   scripts/league-handout.sh take SEASON ROUND
# Entrants get a fixed list of files and a checker that points at copies in the season directory, never at the repository.
set -euo pipefail
[[ $# == 3 && $1 =~ ^(give|take)$ && $3 =~ ^[1-9][0-9]?$ ]] || { sed -n 2,4p "$0" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
season=$(realpath "$2") round=$3
build=$season/build-$round
[[ -f $build/roster.json ]] || { echo "Prepare round $round in $season first" >&2; exit 1; }
mapfile -t ids < <(node -p 'JSON.parse(fs.readFileSync(process.argv[1])).map(e=>e.entrant).join("\n")' "$build/roster.json")

if [[ $1 == take ]]; then
  missing=()
  for id in "${ids[@]}"; do
    from=$season/pilots/$id/round-$round
    if [[ -s $from/submission.json ]]; then cp "$from/submission.json" "$build/submissions/$id.json"; else missing+=("$id"); fi
    [[ -s $from/library-notes.md ]] || echo "No library notes from $id"
  done
  (( ${#missing[@]} == 0 )) || { echo "No submission from: ${missing[*]}" >&2; exit 1; }
  echo "Took ${#ids[@]} submissions. Next: league-pilots.mjs collect"
  exit
fi

repo=$(cd "$here/.." && pwd)
[[ $season/ != "$repo"/* ]] || { echo "Use a season directory outside the repository, so entrants can't wander into it" >&2; exit 1; }
[[ ! -e $season/pilots/${ids[0]}/round-$round ]] || { echo "Round $round is already handed out" >&2; exit 1; }
tools=$season/tools-$round
mkdir "$tools"
cp "${LEAGUE_RUNNER:?Set LEAGUE_RUNNER to the built league example}" "$tools/league"
cp "$here"/league-pilots.mjs "$here"/league-logs.mjs "$tools/"
node=$(command -v node)
for id in "${ids[@]}"; do
  dir=$season/pilots/$id/round-$round
  mkdir -p "$dir"
  cp "$build/$id.txt" "$dir/brief.txt"
  cp "$build"/{catalog,reactions,history}.json "$dir/"
  cp -r "$build/matches" "$dir/"
  [[ ! -f $build/packet.md ]] || cp "$build/packet.md" "$dir/"
  cat > "$dir/check.sh" <<C
#!/usr/bin/env bash
# Compile, price and measure books. Plays no match.
#   ./check.sh                    checks submission.json
#   ./check.sh a.json b.json ...  checks each file, one report entry per file in that order
# Each run has its own scratch file, so several can run at once.
set -euo pipefail
cd "$dir"
scratch=\$(mktemp)
trap 'rm -f "\$scratch"' EXIT
"$node" -e 'const [out,...files]=process.argv.slice(1);
const books=(files.length?files:["submission.json"]).map(f=>{
  try{return JSON.parse(fs.readFileSync(f,"utf8"))}catch(e){console.error(f+": "+e.message);process.exit(1)}
});
fs.writeFileSync(out,JSON.stringify(books))' "\$scratch" "\$@"
LEAGUE_RUNNER="$tools/league" "$node" "$tools/league-pilots.mjs" check "\$scratch"
C
  chmod +x "$dir/check.sh"
  # Prove this folder works before anyone starts in it.
  sample=$dir/.sample.json
  echo '{"name":"Sample","spells":["ball explosive","","","","","",""],"pilot":"guided-2","risk":"bold","near":90,"close":[1,2,3,4,5,6,7],"far":[1,2,3,4,5,6,7],"lift":10,"power":90}' > "$sample"
  "$dir/check.sh" "$sample" > /dev/null || { echo "The checker fails in $dir" >&2; exit 1; }
  rm "$sample"
done
echo "Handed round $round to ${#ids[@]} entrants in $season/pilots"
