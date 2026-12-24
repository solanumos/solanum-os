#!/bin/bash

check() {
    return 255
}

depends() {
    echo dmsquash-live overlayfs
}

installkernel() {
    hostonly="" instmods overlay squashfs loop isofs
}

install() {
    inst_multiple grep umount mount
    inst_hook pre-mount 50 "$moddir/solanum-layer.sh"
}
