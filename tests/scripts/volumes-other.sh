# The other one of the two scripts, see volumes-one.sh.
n="1 2 3 4 5 6 7 8"
for again in $n; do
for i in $n; do
for v in STICK Data; do
  check $v
  cat /Volumes/$v/hello.txt
  rm -rf /Volumes/$v/d$i
  disks
  sync
  ls /Volumes
  cp /Volumes/$v/d$i/network.txt /Volumes/$v/e$i.txt
  mv /Volumes/$v/one.txt /Volumes/$v/other.txt
  eject $v
done
done
done
