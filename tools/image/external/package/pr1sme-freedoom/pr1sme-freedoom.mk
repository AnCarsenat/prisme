################################################################################
#
# pr1sme-freedoom: Freedoom: Phase 1, the Doom app's default game data
#
################################################################################

# Freedoom's release zip; its SHA-256 in pr1sme-freedoom.hash is the one Freedoom publishes
# (freedoom-0.13.0-CHECKSUM, signed). BSD-3-Clause. Phase 1 only (freedoom1.wad, Doom-compatible
# episodes): Phase 2 would add another 28 MiB to the RAM-booted root filesystem.
PR1SME_FREEDOOM_VERSION = 0.13.0
PR1SME_FREEDOOM_SOURCE = freedoom-$(PR1SME_FREEDOOM_VERSION).zip
PR1SME_FREEDOOM_SITE = https://github.com/freedoom/freedoom/releases/download/v$(PR1SME_FREEDOOM_VERSION)
PR1SME_FREEDOOM_LICENSE = BSD-3-Clause
PR1SME_FREEDOOM_LICENSE_FILES = COPYING.txt

define PR1SME_FREEDOOM_EXTRACT_CMDS
	$(UNZIP) -j -d $(@D) $(PR1SME_FREEDOOM_DL_DIR)/$(PR1SME_FREEDOOM_SOURCE) \
		freedoom-$(PR1SME_FREEDOOM_VERSION)/freedoom1.wad \
		freedoom-$(PR1SME_FREEDOOM_VERSION)/COPYING.txt \
		freedoom-$(PR1SME_FREEDOOM_VERSION)/CREDITS.txt
endef

# Into the Doom app's bundle (package/pr1sme-doom), not the root filesystem.
PR1SME_FREEDOOM_INSTALL_TARGET = NO
PR1SME_FREEDOOM_INSTALL_IMAGES = YES
PR1SME_FREEDOOM_BUNDLE = $(BINARIES_DIR)/apps/doom.p1app

define PR1SME_FREEDOOM_INSTALL_IMAGES_CMDS
	$(INSTALL) -D -m 0644 $(@D)/freedoom1.wad $(PR1SME_FREEDOOM_BUNDLE)/freedoom1.wad
	$(INSTALL) -D -m 0644 $(@D)/COPYING.txt $(PR1SME_FREEDOOM_BUNDLE)/freedoom/COPYING.txt
	$(INSTALL) -D -m 0644 $(@D)/CREDITS.txt $(PR1SME_FREEDOOM_BUNDLE)/freedoom/CREDITS.txt
endef

$(eval $(generic-package))
