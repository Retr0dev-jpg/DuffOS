#!/bin/sh
# Fetches the programs of DuffOS for the CI: the repository DuffOS-Apps, into
# the folder next to this one where the build tool looks for them.
#
#     sh scripts/fetch-apps.sh
#
# Which commit of the programs belongs to a commit of the system:
#
# * A tag of the system is built with the commit that scripts/apps-commit.txt
#   names, and not at all if the programs have no such commit: a release is
#   not made of whatever the programs happen to be that day. The programs
#   carry no tags of the system; what is released there are single programs.
# * A branch is built with the branch of the same name if the programs have
#   one, and with their "main" otherwise.
#
# On a machine of one's own the two repositories are fetched by hand, once:
#
#     git clone https://github.com/Retr0dev-jpg/DuffOS.git
#     git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
set -eu
cd "$(dirname "$0")/.."

repository=https://github.com/Retr0dev-jpg/DuffOS-Apps.git
folder="../DuffOS Apps"
# The file that names the commit of the programs a version is made with.
named_in=scripts/apps-commit.txt

# The programs name the system by "../DuffOS": the SDK they are built
# against is in this repository.
if [ "$(basename "$(pwd)")" != DuffOS ]; then
    echo "fetch-apps: this folder is called $(basename "$(pwd)"), and the programs look for the system in a folder called DuffOS next to theirs" >&2
    exit 1
fi

if [ -e "$folder" ]; then
    echo "fetch-apps: $folder is there already and is left as it is"
    exit 0
fi

# What GitHub says of the commit that is built. A pull request is built
# with the branch it comes from, if the programs have one of that name.
kind=${GITHUB_REF_TYPE:-branch}
name=${GITHUB_HEAD_REF:-${GITHUB_REF_NAME:-main}}

if [ "$kind" = tag ]; then
    # What follows a "#" is a remark; what is left of the file is the commit.
    commit=$(sed -e 's/#.*//' "$named_in" | tr -d ' \t\r\n')
    case $commit in
        *[!0-9a-f]*) commit= ;;
    esac
    if [ "${#commit}" -ne 40 ]; then
        echo "::error::$named_in does not name a commit of the programs: forty digits and letters from a to f, as \"git rev-parse HEAD\" prints them. A tag of the system is built with the commit named there."
        exit 1
    fi
    git -c init.defaultBranch=main init --quiet "$folder"
    git -C "$folder" remote add origin "$repository"
    if ! git -C "$folder" fetch --quiet --depth 1 origin "$commit"; then
        # Nothing is left behind that the next start would take for the programs.
        rm -rf "$folder"
        echo "::error::The programs have no commit $commit, which $named_in names for $name."
        exit 1
    fi
    git -C "$folder" -c advice.detachedHead=false checkout --quiet FETCH_HEAD
    echo "fetch-apps: the programs are the commit that $named_in names, $(git -C "$folder" log -1 --format='%H (%s)')"
    newest=$(git ls-remote "$repository" refs/heads/main | cut -f 1)
    if [ "$newest" != "$commit" ]; then
        echo "::notice::The programs have gone on since the commit $name is made with: their main is at $newest."
    fi
    exit 0
fi

if ! git ls-remote --exit-code --heads "$repository" "refs/heads/$name" > /dev/null; then
    echo "fetch-apps: the programs have no branch $name; their main is taken"
    name=main
fi

git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$name" "$repository" "$folder"
echo "fetch-apps: the programs are $name of DuffOS-Apps, commit $(git -C "$folder" log -1 --format='%H (%s)')"
