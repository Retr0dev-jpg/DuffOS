#!/bin/sh
# Fetches the programs of DuffOS for the CI: the repository DuffOS-Apps, into
# the folder next to this one where the build tool looks for them.
#
#     sh scripts/fetch-apps.sh
#
# Which commit of the programs belongs to a commit of the system is said by
# names. A tag of the system is built with the tag of the same name there,
# and not at all without one: a release is not made of whatever the programs
# happen to be that day. A branch is built with the branch of the same name
# if the programs have one, and with their "main" otherwise.
#
# On a machine of one's own the two repositories are fetched by hand, once:
#
#     git clone https://github.com/Retr0dev-jpg/DuffOS.git
#     git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
set -eu
cd "$(dirname "$0")/.."

repository=https://github.com/Retr0dev-jpg/DuffOS-Apps.git
folder="../DuffOS Apps"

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
    if ! git ls-remote --exit-code --tags "$repository" "refs/tags/$name" > /dev/null; then
        echo "::error::The programs have no tag $name. A tag of the system needs the tag of the same name in DuffOS-Apps, on the commit of the programs that belongs to it."
        exit 1
    fi
elif ! git ls-remote --exit-code --heads "$repository" "refs/heads/$name" > /dev/null; then
    echo "fetch-apps: the programs have no branch $name; their main is taken"
    name=main
fi

git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$name" "$repository" "$folder"
echo "fetch-apps: the programs are $name of DuffOS-Apps, commit $(git -C "$folder" log -1 --format='%H (%s)')"
