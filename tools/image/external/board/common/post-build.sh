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
# Files under /home/user belong to the user the launcher will run as (root for now).
chmod 0755 "$TARGET_DIR/usr/sbin/pr1sme-session"
# An image without the ifupdown scripts (the G2: no network in its kernel) loses the copies an
# earlier incremental build installed, so "Starting network: FAIL" goes away there too.
if [ -n "${BR2_CONFIG:-}" ] && ! grep -q '^BR2_PACKAGE_IFUPDOWN_SCRIPTS=y' "$BR2_CONFIG"; then
    rm -f "$TARGET_DIR/etc/init.d/S40network" "$TARGET_DIR/etc/network/nfs_check" \
        "$TARGET_DIR/etc/network/if-pre-up.d/wait_iface"
fi
