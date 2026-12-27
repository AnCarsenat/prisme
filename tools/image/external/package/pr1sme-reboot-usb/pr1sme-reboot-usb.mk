################################################################################
#
# pr1sme-reboot-usb: Pr1sme's reboot (-s: USB loading mode, -h: HP OS)
#
################################################################################

PR1SME_REBOOT_USB_VERSION = 1
PR1SME_REBOOT_USB_SITE = $(BR2_EXTERNAL_PRISME_PATH)/package/pr1sme-reboot-usb/src
PR1SME_REBOOT_USB_SITE_METHOD = local
PR1SME_REBOOT_USB_LICENSE = GPL-3.0-or-later
# After BusyBox, whose /sbin/reboot link the wrapper replaces (BusyBox installs with
# install-noclobber, so a BusyBox rebuild keeps the wrapper).
PR1SME_REBOOT_USB_DEPENDENCIES = busybox

define PR1SME_REBOOT_USB_BUILD_CMDS
	$(TARGET_CC) $(TARGET_CFLAGS) $(TARGET_LDFLAGS) -Wall -Wextra -Werror \
		-o $(@D)/reboot-usb $(@D)/reboot-usb.c
endef

define PR1SME_REBOOT_USB_INSTALL_TARGET_CMDS
	$(INSTALL) -D -m 0755 $(@D)/reboot-usb $(TARGET_DIR)/usr/sbin/reboot-usb
	rm -f $(TARGET_DIR)/sbin/reboot
	$(INSTALL) -D -m 0755 $(@D)/reboot $(TARGET_DIR)/sbin/reboot
endef

$(eval $(generic-package))
