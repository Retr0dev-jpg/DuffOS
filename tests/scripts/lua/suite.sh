#!/bin/sh
# suite.sh <lua> [<file>...] runs the tests that the authors of Lua have made for it, each file of them by itself, and
# says what it ended with: 0 if everything is as it should be. It is started in the folder of these tests, which
# are not in this repository: `cargo xtask port lua --tests <folder>` puts them somewhere. The scenario a9-lua-suite
# does. <lua> is the program, by its name or as a file. With names of files behind it (without .lua), only these are run.
# Nothing in the tests is changed. What some of them have to be given, or cannot have here, stands where they are run.

lua=$1
shift
only=$*
right=0
wrong=0
said=/tmp/suite.txt

# run <file> <argument>... runs one file with these arguments for Lua, and shows the end of what it said if something is wrong.
run() {
  file=$1
  shift
  if [ -n "$only" ]; then
    case " $only " in
      *" $file "*) ;;
      *) return ;;
    esac
  fi
  "$lua" "$@" > $said 2>&1
  code=$?
  echo "suite: $file: $code"
  if [ $code = 0 ]; then
    right=$((right + 1))
  else
    wrong=$((wrong + 1))
    tail -n 8 $said
  fi
}

# What is put on the volume for a scenario are files, and this folder is empty.
[ -d libs/P1 ] || mkdir libs/P1

for file in api attrib bitwise bwcoercion calls closure code constructs coroutine cstack db errors events gc gengc goto \
  literals locals math nextvar pm sort strings tpack tracegc utf8 vararg verybig heavy; do
  run $file $file.lua
done
# It stops in the middle, for whoever runs it to go on with it, as all.lua does.
run big -e 'local big = coroutine.wrap(assert(loadfile("big.lua"))) assert(big() == "b") assert(big() == "a")'
# This one wants a variable PATH, and nobody gives a program variables here. They only look whether it is there.
path='local get = os.getenv function os.getenv(name) return get(name) or name == "PATH" and "/Apps" or nil end'
# These two are written for a system like Unix, and stop where DuffOS is none, after most of what is in them was as it should be.
# `files` wants the "-" of `cat` for what it reads (`cat - > file`), and signals behind that. `main` starts Lua again and again, with
# input from files and from a "|", and with `env`; then it wants the word "lua" in the place where parts written in C would be, which
# is /Apps/Lua here.
run files -e "$path" files.lua
run main main.lua
# All of them in one Lua, one after the other, with all that takes long and much memory: a program has 128 MiB on a machine
# of 512, and they need most of that. `_port` leaves out what is not for every system, which was run above.
run all -e "$path" -e '_port=true' all.lua
rm $said
echo "suite: $right as they should be, $wrong not"
