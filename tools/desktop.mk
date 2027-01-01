# SPDX-License-Identifier: GPL-2.0-or-later
# Called by build.rs in the source directory, with Cargo's jobserver and OUT_DIR.
# Only escape spaces for make's parser. Quote the real paths in recipes.
empty :=
space := $(empty) $(empty)
D := $(subst $(space),\$(space),$(OUT_DIR))
CONFIG := tools/desktop.mk $(D)/desktop.toolchain
.DELETE_ON_ERROR:
.PHONY: all
all: $(D)/libplatform.a $(D)/rider.bin

$(D)/rider.bin: tools/bake_rider.py tools/rider_source.py $(CONFIG)
	python3 -B tools/bake_rider.py "$@"

# One compiler invocation per translation unit, including the optional physics
# library. This lets make skip unchanged units and ccache reuse the rest.
PLATFORM := io.c gpu.c latency.c audio.c
ifdef CARGO_FEATURE_MENU_WEB
PLATFORM += menu_web.c
endif
# Map units to output paths only after splitting the lists (OUT_DIR can contain spaces).
objects = $(addprefix $(D)/,$(notdir $(1:.c=.o)))
archive = $(AR) rcs "$@.$$$$" $(foreach f,$(notdir $(1:.c=.o)),"$(OUT_DIR)/$(f)") && mv "$@.$$$$" "$@"
ifeq ($(WOS_OBJECT_FORMAT),coff)
PLATFORM_INCLUDES := -I"$(WOS_WINDOWS_SDK)/include" -I"$(WOS_WINDOWS_SDK)/include/freetype2" -DLZMA_API_STATIC -DJSON_C_STATIC_LIB
else
PLATFORM_INCLUDES := -I/usr/include/freetype2
endif
$(call objects,$(PLATFORM)): FLAGS := $(PLATFORM_INCLUDES) -O2 -Wall -Wextra -g -ffp-contract=off
$(D)/libplatform.a: $(call objects,$(PLATFORM)) $(CONFIG)
	$(call archive,$(PLATFORM))

# The CPU replay tool uses only the BSP codec. Honor the cross sysroot.
.PHONY: local-checker
local-checker: $(D)/libmap_io.a $(D)/rider.bin
$(D)/libmap_io.a: $(D)/io.o $(CONFIG)
	$(call archive,io.c)
ifneq ($(filter local-checker,$(MAKECMDGOALS)),)
$(D)/io.o: FLAGS := $(CPPFLAGS) -O2 -Wall -Wextra -g -ffp-contract=off
endif

BOX :=
ifdef CARGO_FEATURE_BOX3D
all: $(D)/librider_physics.a
BOX := $(wildcard third_party/box3d/src/*.c) rider_physics.c
$(call objects,$(BOX)): FLAGS := -std=gnu17 -O2 -ffp-contract=off -fno-strict-aliasing \
    -DNDEBUG -DB3_MAX_WORLDS=1 -Ithird_party/box3d/include
# Recreate the archive on source removal as well as addition.
$(D)/librider_physics.a: $(call objects,$(BOX)) third_party/box3d/src $(CONFIG)
	$(call archive,$(BOX))
endif

SOURCES := $(PLATFORM) $(BOX)
$(foreach f,$(SOURCES),$(eval $(call objects,$(f)): $(f) $(CONFIG)))
$(call objects,$(SOURCES)):
	$(CC) $(FLAGS) -MMD -MP -MF "$@.d" -c "$<" -o "$@"
-include $(addprefix $(D)/,$(notdir $(SOURCES:.c=.o.d)))

# Generate dependencies with the same defines as the actual variant: e.g.
# lights.glsl is only included in the four per-pixel lamp shaders.
PLAIN := world.vert world.frag ui.vert ui.frag rider.vert rider.frag particles.vert \
    particles.frag line.vert line.frag range.vert range.frag depth.frag
DEFINES :=
VERT := lamp crowd
LIT := lit lit_solid lit_capture lit_capture_solid
FRAG := solid $(LIT) holes capture capture_solid
SPV := $(addsuffix .spv,$(PLAIN) $(addsuffix .vert,$(VERT)) $(addsuffix .frag,$(FRAG)))
all: $(addprefix $(D)/,$(SPV))
$(foreach s,$(PLAIN),$(eval $(D)/$(s).spv: shaders/$(s) $(CONFIG)))
$(addprefix $(D)/,$(addsuffix .vert.spv,$(VERT))): shaders/world.vert $(CONFIG)
$(addprefix $(D)/,$(addsuffix .frag.spv,$(FRAG))): shaders/world.frag $(CONFIG)
$(D)/lamp.vert.spv: DEFINES := -DLAMP
$(D)/crowd.vert.spv: DEFINES := -DCROWD
# No discard on the opaque/sky path, including MSAA depth writes.
$(D)/solid.frag.spv: DEFINES := -DSOLID=1
$(addprefix $(D)/,$(addsuffix .frag.spv,$(LIT))): DEFINES := -DLAMPS=11
$(D)/lit_solid.frag.spv $(D)/lit_capture_solid.frag.spv: DEFINES += -DSOLID=1
$(D)/lit_capture.frag.spv $(D)/lit_capture_solid.frag.spv: DEFINES += -DWATER_DEPTH
# Fences and leaves keep their holes. Only capture variants need a second output.
$(D)/holes.frag.spv: DEFINES := -DWATER_DEPTH -DHOLES
$(D)/capture.frag.spv: DEFINES := -DWATER_DEPTH -DCAPTURE
$(D)/capture_solid.frag.spv: DEFINES := -DWATER_DEPTH -DSOLID
$(addprefix $(D)/,$(SPV)):
	glslc -O $(DEFINES) -MD -MF "$@.d" -MT "$(subst $(space),\$(space),$@)" "$<" -o "$@"
# As with -MP for C, allow an obsolete include to be removed.
shaders/%.glsl: ;
-include $(addprefix $(D)/,$(addsuffix .d,$(SPV)))
