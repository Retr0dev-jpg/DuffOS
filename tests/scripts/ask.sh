# Greets somebody. Without a name it asks for one.
name=$1
if [ -z "$name" ]; then
  echo "What is your name?"
  read -r name || exit 1
fi
echo "Hello $name, says $0"
[ "$name" != nobody ] || exit 3
