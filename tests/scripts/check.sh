#!/bin/sh
# Checks the language of the shell on the system itself. Every line that
# begins with "is" compares what came out with what should. Run by the
# scenario a9-shell-script, and like any other script by hand.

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

work=/tmp/check
mkdir $work $work/sub || exit 1
cd $work
trap 'cd /; rm -r $work' EXIT

# Words and variables.
name="Anna  L."
is quotes "$name" 'Anna  L.'
is blanks "$(echo $name)" 'Anna L.'
is default "${none:-nobody} ${name:+there}" 'nobody there'
path=/a/b/c.tar.gz
is cut "${path##*/} ${path%%.*} ${path%.gz} ${#path}" 'c.tar.gz /a/b/c /a/b/c.tar 13'
is sum "$((2 + 3 * 4)) $(( (1 << 10) % 1000 )) $((-7 / 2))" '14 24 -3'

# Files, and patterns for their names.
echo one > a.txt
echo two > b.txt
echo three >> b.txt
echo log > "sub/c d.log"
is pattern "$(echo *.txt */*.LOG [!a]*)" 'a.txt b.txt sub/c d.log b.txt sub'
is none "$(echo *.zip)" '*.zip'
is input "$(cat < a.txt)" one
is lines "$(cat b.txt)" 'two
three'
cat nothing 2> why.txt
is failed $? 1
case $(cat why.txt) in
  "$0: line "*": cat: nothing: no such file or folder") is errors told told ;;
  *) is errors "$(cat why.txt)" "file, line and reason" ;;
esac
cat > made.txt <<END
$name
\$name $((1 + 1))
END
is text "$(cat made.txt)" 'Anna  L.
$name 2'

# Decisions, loops and functions.
words=
for word in c b a; do
  case $word in
    b) continue ;;
    [a-z]) words=$word$words ;;
  esac
done
is for "$words" ac
count=0
while [ $count -lt 100 ]; do
  count=$((count + 1))
  if [ $count = 40 ]; then break; fi
done
is while $count 40
factorial() {
  if [ $1 -le 1 ]; then echo 1; else echo $(($1 * $(factorial $(($1 - 1))))); fi
}
is function "$(factorial 12)" 479001600
is groups "$( (cd sub; pwd); pwd )" "$work/sub
$work"
is and "$(true && echo a || echo b; ! true || echo c)" 'a
c'

# Pipelines, of commands and of a program.
total=$(cat b.txt a.txt | while read line; do echo ${#line}; done)
is pipe "$(echo $total)" '3 5 3'
first=$(/samples/hello.app --exit 0 | { read -r line; echo "$line"; })
is program "${first%% *}" Hello
/samples/hello.app --exit 7 > /dev/null || is code $? 7

# A file read line by line, and one written the same way.
number=0
while read -r line; do
  number=$((number + 1))
  echo "$number: $line"
done < b.txt > numbered.txt
is numbered "$(cat numbered.txt)" '1: two
2: three'

echo "$right are right, $wrong are wrong"
[ $wrong = 0 ]
