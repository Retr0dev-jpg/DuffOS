#!/bin/sh
# Says whether the scenarios have passed already for a commit of the
# system: in a run of the CI for a push to main, on that commit, with the
# programs that scripts/apps-commit.txt names. The release workflow asks
# this before it runs them again for a tag.
#
#     sh scripts/scenarios-passed.sh <commit>
#
# Prints the number of that run, or nothing if there is none such: then the
# release runs the scenarios itself. What was found is said on the error
# output, as a notice of GitHub's. Nothing makes it fail but a wrong call:
# whatever else goes wrong, the scenarios simply run again.
#
# It needs gh, signed in (on GitHub's runners through GH_TOKEN), and the
# repository as owner/name in GITHUB_REPOSITORY, as the runners have it.
# Only for trying the script: BRANCH and EVENT name another branch than
# main and another event than a push.
set -u
cd "$(dirname "$0")/.."

commit=${1:?"which commit? sh scripts/scenarios-passed.sh <commit>"}
repository=${GITHUB_REPOSITORY:?"GITHUB_REPOSITORY names no repository (owner/name)"}
branch=${BRANCH:-main}
event=${EVENT:-push}
named_in=scripts/apps-commit.txt

say() {
    echo "::notice::$1" >&2
}

# What follows a "#" is a remark; what is left of the file is the commit.
wanted=$(sed -e 's/#.*//' "$named_in" | tr -d ' \t\r\n')

# The newest run of the CI for a push to main on this commit that passed.
run=$(gh api "repos/$repository/actions/workflows/ci.yml/runs?head_sha=$commit&branch=$branch&event=$event&status=success&per_page=1" \
    --jq '.workflow_runs[0].id // empty' 2> /dev/null) || run=
if [ -z "$run" ]; then
    say "No run of the CI for a $event to $branch has passed for $commit: the scenarios run here."
    exit 0
fi

# Each of its parts on Windows kept the commit of the programs it ran with.
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
if ! gh run download "$run" --repo "$repository" --pattern 'programs-windows-*' --dir "$folder" > /dev/null 2>&1; then
    say "Run $run of the CI passed for $commit, but has kept no commit of the programs it ran with: the scenarios run here."
    exit 0
fi
parts=0
for file in $(find "$folder" -name programs-commit.txt); do
    used=$(tr -d ' \t\r\n' < "$file")
    if [ "$used" != "$wanted" ]; then
        say "Run $run of the CI ran $commit with the programs at $used, and $named_in names $wanted: the scenarios run here."
        exit 0
    fi
    parts=$((parts + 1))
done
if [ "$parts" -eq 0 ]; then
    say "Run $run of the CI passed for $commit, but has kept no commit of the programs it ran with: the scenarios run here."
    exit 0
fi
say "Run $run of the CI passed every scenario for $commit, in $parts parts, with the programs at $wanted: they do not run again."
echo "$run"
