#!/bin/sh
command -v getarg >/dev/null || . /lib/dracut-lib.sh

solanum_stop() {
    printf '\n\nThe SolanumOS installer cannot start: %s\n\n' "$1" >/dev/console
    die "$1"
}

solanum_layer() {
    layer=/run/initramfs/live/solanum/installer.squashfs
    image=/run/rootfsbase
    top=/run/solanum-layer
    if ! [ -s "$layer" ]; then
        solanum_stop "the stick holds no solanum/installer.squashfs. Write the ISO to the stick again."
        return
    fi
    if ! [ -d "$image/usr" ]; then
        solanum_stop "the system's image on the stick did not open. Write the ISO to the stick again."
        return
    fi
    mkdir -p "$top" /run/overlayfs /run/ovlwork
    if ! mount -t squashfs -o loop,ro "$layer" "$top"; then
        solanum_stop "solanum/installer.squashfs on the stick did not open. Write the ISO to the stick again."
        return
    fi
    while grep -qs "^LiveOS_rootfs $NEWROOT " /proc/mounts; do
        umount "$NEWROOT" || break
    done
    if ! mount -t overlay LiveOS_rootfs -o "lowerdir=$top:$image,upperdir=/run/overlayfs,workdir=/run/ovlwork" "$NEWROOT"; then
        solanum_stop "the installer did not fit over the system's image. Try another stick, or tell us."
        return
    fi
    if ! [ -x "$NEWROOT/usr/lib/solanum/installer-session" ]; then
        solanum_stop "the installer is not in solanum/installer.squashfs. Write the ISO to the stick again."
    fi
}

if getargbool 0 rd.live.image; then
    solanum_layer
fi
