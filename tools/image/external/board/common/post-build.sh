#!/bin/sh
# Buildroot post-build script: install the pr1sme binary and MicroPython built by
# tools/image/build.sh
# (PRISME_BIN: prisme-device's pr1sme, stripped; PRISME_MICROPYTHON: the pinned MicroPython).
set -eu
TARGET_DIR=$1
if [ -z "${PRISME_BIN:-}" ] || [ ! -x "$PRISME_BIN" ]; then
    echo "post-build: PRISME_BIN is not set or not executable; run tools/image/build.sh" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_BIN" "$TARGET_DIR/usr/bin/pr1sme"
# MicroPython: the pinned static ARM build of tools/micropython/build.sh --arm.
if [ -z "${PRISME_MICROPYTHON:-}" ] || [ ! -x "$PRISME_MICROPYTHON" ]; then
    echo "post-build: PRISME_MICROPYTHON is not set or not executable; run tools/image/build.sh" >&2
    exit 1
fi
install -D -m 0755 "$PRISME_MICROPYTHON" "$TARGET_DIR/usr/bin/micropython"
# Custom apps' bundles (tools/image/build.sh PRISME_APPS, built by their packages into the
# images folder): in the image but not installed (`pr1sme --install-app`); none without it.
rm -rf "$TARGET_DIR/usr/share/pr1sme/apps"
for app in ${PRISME_APPS:-}; do
    bundle=${BINARIES_DIR:?}/apps/$app.p1app
    if [ ! -f "$bundle/manifest" ]; then
        echo "post-build: PRISME_APPS has $app but $bundle was not built" >&2
        exit 1
    fi
    mkdir -p "$TARGET_DIR/usr/share/pr1sme/apps"
    cp -a "$bundle" "$TARGET_DIR/usr/share/pr1sme/apps/"
done
# Files under /home/user belong to the user the launcher will run as (root for now).
chmod 0755 "$TARGET_DIR/usr/sbin/pr1sme-session"
# `reboot -s` must reach the kernel's USB-loading restart (package/pr1sme-reboot-usb): the
# wrapper, not BusyBox's link, is /sbin/reboot.
if [ -L "$TARGET_DIR/sbin/reboot" ] || ! grep -q '/usr/sbin/reboot-usb' "$TARGET_DIR/sbin/reboot" ||
    [ ! -x "$TARGET_DIR/usr/sbin/reboot-usb" ]; then
    echo "post-build: /sbin/reboot is not Pr1sme's wrapper (BR2_PACKAGE_PR1SME_REBOOT_USB)" >&2
    exit 1
fi
# An image without the ifupdown scripts (the G2: no network in its kernel) loses the copies an
# earlier incremental build installed, so "Starting network: FAIL" goes away there too.
if [ -n "${BR2_CONFIG:-}" ] && ! grep -q '^BR2_PACKAGE_IFUPDOWN_SCRIPTS=y' "$BR2_CONFIG"; then
    rm -f "$TARGET_DIR/etc/init.d/S40network" "$TARGET_DIR/etc/network/nfs_check" \
        "$TARGET_DIR/etc/network/if-pre-up.d/wait_iface"
fi
# G2: the display values built into the kit (tools/image/build.sh, PRISME_G2_DISPLAY: checked
# there), applied at boot by /etc/init.d/S05pr1sme-display; none: the kernel's defaults.
rm -f "$TARGET_DIR/etc/pr1sme-display.conf"
if [ -n "${PRISME_G2_DISPLAY:-}" ]; then
    # Without carriage returns: lines copied from the serial console's log end in CR LF, and
    # a value "144\r" would be refused by the kernel at boot.
    mkdir -p "$TARGET_DIR/etc"
    tr -d '\r' < "$PRISME_G2_DISPLAY" > "$TARGET_DIR/etc/pr1sme-display.conf"
    chmod 0644 "$TARGET_DIR/etc/pr1sme-display.conf"
fi
