################################################################################
#
# pr1sme-doom: the Doom app's engine (doomgeneric + Pr1sme's platform file)
#
################################################################################

# doomgeneric (https://github.com/ozkl/doomgeneric), GPL-2.0-or-later: one commit, its tarball's
# SHA-256 in pr1sme-doom.hash (Buildroot refuses a download that does not match).
PR1SME_DOOM_VERSION = e257a09527062bfb986b6e5e0780839b6cbd5b71
PR1SME_DOOM_SITE = $(call github,ozkl,doomgeneric,$(PR1SME_DOOM_VERSION))
PR1SME_DOOM_LICENSE = GPL-2.0+
PR1SME_DOOM_LICENSE_FILES = LICENSE

# The engine's files, as doomgeneric's own Makefile lists them, without its X11 platform file;
# Pr1sme's platform file instead (pipes to pr1sme, no screen or keyboard of its own).
PR1SME_DOOM_SRC = dummy am_map doomdef doomstat dstrings d_event d_items d_iwad d_loop d_main \
	d_mode d_net f_finale f_wipe g_game hu_lib hu_stuff info i_cdmus i_endoom i_joystick \
	i_scale i_sound i_system i_timer memio m_argv m_bbox m_cheat m_config m_controls m_fixed \
	m_menu m_misc m_random p_ceilng p_doors p_enemy p_floor p_inter p_lights p_map p_maputl \
	p_mobj p_plats p_pspr p_saveg p_setup p_sight p_spec p_switch p_telept p_tick p_user r_bsp \
	r_data r_draw r_main r_plane r_segs r_sky r_things sha1 sounds statdump st_lib st_stuff \
	s_sound tables v_video wi_stuff w_checksum w_file w_main w_wad z_zone w_file_stdc i_input \
	i_video doomgeneric

# 320x200 palette indexes (CMAP256): the frames pr1sme draws. gnu99: the engine defines its own
# true and false (C23, GCC 15's default, makes them keywords). Static: the program is run
# confined to a few files (Landlock), with no shared libraries to read.
PR1SME_DOOM_CFLAGS = $(TARGET_CFLAGS) -O2 -std=gnu99 -w -DCMAP256 -DDOOMGENERIC_RESX=320 \
	-DDOOMGENERIC_RESY=200 -DNORMALUNIX -DLINUX -D_DEFAULT_SOURCE

define PR1SME_DOOM_BUILD_CMDS
	cp $(PR1SME_DOOM_PKGDIR)/src/doomgeneric_pr1sme.c $(@D)/doomgeneric/
	cd $(@D)/doomgeneric && $(TARGET_CC) $(PR1SME_DOOM_CFLAGS) $(TARGET_LDFLAGS) -static \
		-o pr1sme-doom $(addsuffix .c,$(PR1SME_DOOM_SRC)) doomgeneric_pr1sme.c -lm
endef

# Not installed in the root filesystem: Doom is a custom app. The bundle (a folder the owner
# installs into /home/user/apps/doom, payloads/linux-calc/apps/external) is assembled in the
# images folder, images/apps/doom.p1app; pr1sme-freedoom adds the game data. tools/image/build.sh
# copies it into the image (not installed) only when asked: PRISME_APPS=doom.
PR1SME_DOOM_INSTALL_TARGET = NO
PR1SME_DOOM_INSTALL_IMAGES = YES
PR1SME_DOOM_BUNDLE = $(BINARIES_DIR)/apps/doom.p1app

define PR1SME_DOOM_INSTALL_IMAGES_CMDS
	$(INSTALL) -D -m 0755 $(@D)/doomgeneric/pr1sme-doom $(PR1SME_DOOM_BUNDLE)/pr1sme-doom
	$(TARGET_CROSS)strip $(PR1SME_DOOM_BUNDLE)/pr1sme-doom
	$(INSTALL) -D -m 0644 $(PR1SME_DOOM_PKGDIR)/manifest $(PR1SME_DOOM_BUNDLE)/manifest
	$(INSTALL) -D -m 0644 $(@D)/LICENSE $(PR1SME_DOOM_BUNDLE)/LICENSE
	$(INSTALL) -D -m 0644 $(PR1SME_DOOM_PKGDIR)/README $(PR1SME_DOOM_BUNDLE)/README
	$(INSTALL) -D -m 0644 $(PR1SME_DOOM_PKGDIR)/src/doomgeneric_pr1sme.c \
		$(PR1SME_DOOM_BUNDLE)/source/doomgeneric_pr1sme.c
endef

$(eval $(generic-package))
