#!/bin/sh
# Uses every command for files and text on the system itself, and compares
# what comes out with what should. Run by the scenario a9-shell-commands, and
# like any other script by hand.

right=0
wrong=0
is() {
  if [ "$2" = "$3" ]; then
    right=$((right + 1))
  else
    wrong=$((wrong + 1))
    echo "$1: is \"$2\", not \"$3\""
  fi
}

work=/tmp/commands
mkdir $work $work/sub $work/sub/deep || exit 1
cd $work
trap 'cd /; rm -r $work' EXIT

# Text into files, and out of them again.
printf '%s\n' pear apple fig apple Fig > fruit.txt
printf 'no end' > sub/open.txt
is printf "$(printf '%05.1f|%-4s|%x' 3.14159 ab 255)" '003.1|ab  |ff'
is seq "$(seq -s ' ' 1 4) $(seq 100000 | tail -n 1)" '1 2 3 4 100000'
is sort "$(sort fruit.txt | head -n 2)" 'Fig
apple'
is uniq "$(sort -f fruit.txt | uniq -ci)" '      2 apple
      2 Fig
      1 pear'
is wc "$(wc fruit.txt) $(wc -c < sub/open.txt)" ' 5  5 25 fruit.txt 6'
is head "$(head -c 4 fruit.txt)" pear
is tail "$(tail -n +4 fruit.txt)" 'apple
Fig'
is grep "$(grep -in '^f' fruit.txt)" '3:fig
5:Fig'
is tee "$(echo both | tee one.txt)$(cat one.txt)" bothboth
is whole "$(seq 20000 | sort -rn | grep -c 9)" 6878

# Files and folders.
touch empty.txt
cp fruit.txt sub/deep/copy.txt
cp -r sub twin
mv twin/deep/copy.txt twin/deep/other.txt
mv twin moved
is find "$(find . -type f | tail -n 5)" './moved/deep/other.txt
./moved/open.txt
./one.txt
./sub/deep/copy.txt
./sub/open.txt'
is size "$(find . -empty) $(find . -size +20c -name 'O*')" './empty.txt ./moved/deep/other.txt'
is each "$(find moved -type f -exec basename {} .txt \;)" 'other
open'
is answer "$(find . -type f -exec grep -q 'no end' {} \; -print)" './moved/open.txt
./sub/open.txt'
is recursive "$(grep -rl 'no end' .)" './moved/open.txt
./sub/open.txt'
is copy "$(sort sub/deep/copy.txt fruit.txt | uniq -u)" ''
find moved -name open.txt -delete
is delete "$(find moved | wc -l)" 3
nowhere=
is nowhere "$(find "$nowhere" -delete 2> /dev/null || echo refused; cat one.txt)" 'refused
both'
is path "$(dirname /docs/shell.txt) $(basename /docs/shell.txt .txt)" '/docs shell'
is docs "$(grep -c '^Command Prompt$' /docs/shell.txt)" 1

# A large file: its copy takes the place of a small one.
seq 200000 > large.txt
cp large.txt empty.txt
is large "$(wc -l < empty.txt) $(tail -n 1 empty.txt)" '200000 200000'

# The clock, and what a name would start.
before=$(date +%s)
sleep 1.1
is sleep "$(($(date +%s) - before >= 1))" 1
is date "$(date -r large.txt +%Y) $(($(date +%Y) >= 2025))" "$(date +%Y) 1"
is which "$(cd /samples; which hello.app)" /samples/hello.app
is type "$(type grep)" 'grep is a command of the shell'

echo "$right are right, $wrong are wrong"
[ $wrong = 0 ]
