# SPDX-License-Identifier: GPL-2.0-or-later
# The mover stands alone. Only the map and trace adapter uses collision/.
SHELL := /bin/bash
ROOT ?= ..
OUT ?= .
CFLAGS ?= -O2
FLAGS := $(CFLAGS) -std=gnu11 -fPIC -ffunction-sections -fdata-sections -fno-strict-aliasing -ffp-contract=off -MMD -MP
INCLUDE := -I$(ROOT) -Icollision -DFTE_TLS=__thread
SOLVER := mover_crouch mover_eye mover_floor mover_fly mover_forces mover_jump mover_keys mover_ladder mover_swim mover_tick mover_travel
COMMON := pmovetst mathlib com_bih q1bsp
# Cargo's OUT_DIR can contain spaces. Escape it for make's target parser,
# but pass the unescaped path as one shell argument to each tool. Only run
# make's list operations on the unit names, never on expanded paths.
empty :=
space := $(empty) $(empty)
OBJDIR := $(subst $(space),\$(space),$(OUT))
UNITS := adapter sha256 tick triggers vbsp props mod_phy runtime arena_carry $(SOLVER) $(COMMON)
OBJECTS := $(addprefix $(OBJDIR)/,$(addsuffix .o,$(UNITS)))
EXPORTS := motion_prepare motion_prepare_pinned motion_activate motion_discard \
           motion_init motion_restart motion_destination motion_step motion_step_observed motion_defaults motion_shutdown motion_contacts \
           motion_ramp_normal motion_pose motion_carried motion_start motion_save motion_capture motion_load motion_forget \
           motion_local_create motion_local_reset motion_local_destroy motion_local_step motion_local_copy motion_local_pose \
           motion_arena_read motion_arena_restore
OBJCOPY ?= objcopy

.PHONY: all verify
all: $(OBJDIR)/libmotion.a

# The mover is an unchanged copy. Check the file list as well as the bytes.
verify:
	@test -z "$$(find mover ! -type d ! -type f -print -quit)"
	@find mover ! -type d -print | LC_ALL=C sort | diff -u - <(cut -c67- mover.sha256)
	@sha256sum --quiet -c mover.sha256

$(OBJDIR):
	@mkdir -p "$@"

ifeq ($(WOS_OBJECT_FORMAT),coff)
# MinGW partial linking with --gc-sections can leave .pdata unwind records
# referring to discarded functions. Let the final PE linker collect sections.
$(OBJDIR)/libmotion.a: $(OBJECTS) Makefile
	$(AR) rcs "$@.$$$$" $(foreach unit,$(UNITS),"$(OUT)/$(unit).o") && mv "$@.$$$$" "$@"
else
$(OBJDIR)/libmotion.a: $(OBJDIR)/motion.o
	$(AR) rcs "$@.$$$$" "$<" && mv "$@.$$$$" "$@"

$(OBJDIR)/motion.o: $(OBJECTS) Makefile
	$(LD) -r --gc-sections $(addprefix -u ,$(EXPORTS)) -o "$@" $(foreach unit,$(UNITS),"$(OUT)/$(unit).o")
	$(OBJCOPY) --strip-unneeded $(addprefix --keep-global-symbol=,$(EXPORTS)) "$@"
endif

# Static pattern rules split multiword targets when deriving the stem.
# Bind pinned units to exact source paths before adding common prerequisites.
$(foreach unit,$(SOLVER),$(eval $(OBJDIR)/$(unit).o: mover/$(unit).c))
$(foreach unit,$(COMMON),$(eval $(OBJDIR)/$(unit).o: collision/$(unit).c))

$(addprefix $(OBJDIR)/,$(addsuffix .o,$(SOLVER))):
	$(CC) $(CPPFLAGS) $(FLAGS) -DMOVER_STANDALONE -c -o "$@" "$<"

$(addprefix $(OBJDIR)/,$(addsuffix .o,$(COMMON))):
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) -DSERVERONLY -c -o "$@" "$<"

$(OBJDIR)/arena_carry.o: arena/carry.c
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) -DSERVERONLY -c -o "$@" "$<"

$(OBJDIR)/mod_phy.o: collision/mod_phy.c
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) -DFTEPLUGIN -c -o "$@" "$<"

$(OBJDIR)/vbsp.o $(OBJDIR)/props.o: MODE := -DFTEPLUGIN
$(OBJDIR)/%.o: %.c
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) $(or $(MODE),-DSERVERONLY) -c -o "$@" "$<"

ifdef WOS_TOOLCHAIN_STAMP
$(OBJECTS): $(OBJDIR)/toolchain
endif
$(OBJECTS): Makefile mover.sha256 | verify $(OBJDIR)
-include $(addprefix $(OBJDIR)/,$(addsuffix .d,$(UNITS)))
