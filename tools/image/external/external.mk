# Pr1sme's own Buildroot packages (package/*/), see Config.in.
include $(sort $(wildcard $(BR2_EXTERNAL_PRISME_PATH)/package/*/*.mk))
