# One of two scripts that use the same volumes at the same time (s2-vol-race). Whatever the
# other one has just closed or opened, or has a check of, is told and passed over.
n="1 2 3 4 5 6 7 8"
for again in $n; do
for i in $n; do
for v in STICK Data; do
  disks -o $v
  ls /Volumes/$v
  echo x > /Volumes/$v/one.txt
  cp -r /docs /Volumes/$v/d$i
  mv /Volumes/$v/d$i/shell.txt /tmp
  eject $v
done
done
done
