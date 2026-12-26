#!/bin/sh
newest="$(for kernel in "$NEWROOT"/usr/lib/modules/*/kernel; do
  kernel="${kernel%/kernel}" && echo "${kernel##*/}"
done | sort -V | tail -n 1)"
if [ "$newest" = "$(uname -r)" ] && [ -x /usr/lib/systemd/systemd-hibernate-resume ] &&
  [ -x /usr/lib/systemd/system-generators/systemd-hibernate-resume-generator ]; then
  mkdir -p /run/systemd/sleep.conf.d
  printf '[Sleep]\nAllowHibernation=yes\n' >/run/systemd/sleep.conf.d/50-solanum.conf
fi
