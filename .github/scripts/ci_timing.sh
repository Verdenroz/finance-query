#!/bin/bash
# Report pull request CI wall clock from the Actions API: per-day medians for
# the CI and soothfast workflows, then a per-job breakdown of recent runs.

set -euo pipefail

RUNS=${1:-200}
SAMPLE=${2:-8}

if [ "$RUNS" = "-h" ] || [ "$RUNS" = "--help" ]; then
    echo "Usage: $0 [runs_per_workflow] [runs_to_break_down]"
    echo "Example: $0 200 8"
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

for workflow in ci.yml soothfast.yml; do
    gh run list --workflow "$workflow" --event pull_request --limit "$RUNS" \
        --json databaseId,workflowName,headBranch,conclusion,createdAt,updatedAt,attempt \
        >"$tmp/$workflow.json"
done

echo "Wall clock per pull request run, minutes (created to last update, first attempts)"
printf 'day\tworkflow\truns\tmedian\tp90\tmax\n'
jq -rs '
    add
    | map(select((.conclusion == "success" or .conclusion == "failure") and .attempt == 1))
    | map(. + {day: .createdAt[0:10], min: (((.updatedAt | fromdate) - (.createdAt | fromdate)) / 60)})
    | group_by([.day, .workflowName])[]
    | (map(.min) | sort) as $m
    | [.[0].day, .[0].workflowName, ($m | length),
       ($m[($m | length) / 2 | floor] | floor),
       ($m[($m | length) * 0.9 | floor] | floor),
       ($m[-1] | floor)]
    | @tsv' "$tmp/ci.yml.json" "$tmp/soothfast.yml.json"

echo
echo "Last $SAMPLE finished soothfast runs: jobs over 1 minute (queue+run), gate steps over 1 minute"
jq -r --argjson n "$SAMPLE" '
    map(select(.conclusion == "success" or .conclusion == "failure"))[:$n][]
    | [.databaseId, .createdAt[5:16], .headBranch[0:36]] | @tsv' "$tmp/soothfast.yml.json" |
    while IFS=$'\t' read -r id created branch; do
        gh api "repos/{owner}/{repo}/actions/runs/$id/jobs?per_page=100" | jq -r \
            --arg created "$created" --arg branch "$branch" '
            def mins(a; b): (((b | fromdate) - (a | fromdate)) / 60 | floor);
            [.jobs[] | select(.conclusion != "skipped" and .completed_at != null)] as $jobs
            | "\($created)  \($branch)  wall=\(mins($jobs | map(.created_at) | min; $jobs | map(.completed_at) | max))m",
              ($jobs[]
               | select(mins(.started_at; .completed_at) >= 1 or mins(.created_at; .started_at) >= 1)
               | "    \(.name | sub("^soothfast / "; ""))  \(mins(.created_at; .started_at))+\(mins(.started_at; .completed_at))m"
                 + (if (.name | test("Build and gate")) then
                        "  [" + ([.steps[]
                                  | select(.completed_at != null and mins(.started_at; .completed_at) >= 1)
                                  | "\(.name | sub("^Run \\./\\.soothfast-action$"; "prebuild"))=\(mins(.started_at; .completed_at))"]
                                 | join(", ")) + "]"
                    else "" end))'
    done
