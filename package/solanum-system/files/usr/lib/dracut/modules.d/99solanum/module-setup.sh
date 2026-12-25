#!/bin/bash
check() {
  return 0
}
depends() {
  echo base
}
install() {
  local names='^(ID|VERSION_ID|IMAGE_ID|IMAGE_VERSION)=' release="$initdir/usr/lib/initrd-release"
  sed -i -E "/$names/d" "$release"
  grep -E "$names" "${dracutsysrootdir-}/etc/os-release" >>"$release"
  [[ -z $(find "$srcmods" -name 'nvidia.ko*') ]] || return 0
  inst_multiple mkdir sort tail uname
  inst_hook pre-pivot 90 "$moddir/wakes.sh"
}
