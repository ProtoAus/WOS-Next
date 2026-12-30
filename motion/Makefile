# SPDX-License-Identifier: GPL-2.0-or-later
# The mover has no FTE dependency. Only the map and trace adapter uses FTE.
SHELL := /bin/bash
ROOT ?= ..
FTE ?= $(ROOT)/.local/fte-collision
ENGINE := $(FTE)/engine
OUT ?= .
CFLAGS ?= -O2
FLAGS := $(CFLAGS) -std=gnu11 -fPIC -ffunction-sections -fdata-sections -fno-strict-aliasing -ffp-contract=off -MMD -MP
INCLUDE := -I$(ROOT) -I$(FTE)/plugins -I$(ENGINE)/client -I$(ENGINE)/common -I$(ENGINE)/server -I$(ENGINE)/gl -I$(ENGINE)/qclib -DFTE_TLS=__thread
SOLVER := mover_crouch mover_floor mover_forces mover_jump mover_ladder mover_swim mover_tick mover_travel
COMMON := sha2 pmovetst mathlib com_bih q1bsp
# Cargo's OUT_DIR can contain spaces. Escape it for make's target parser,
# but pass the unescaped path as one shell argument to each tool. Only run
# make's list operations on the unit names, never on expanded paths.
empty :=
space := $(empty) $(empty)
OBJDIR := $(subst $(space),\$(space),$(OUT))
UNITS := adapter tick triggers vbsp props mod_phy runtime $(SOLVER) $(COMMON)
OBJECTS := $(addprefix $(OBJDIR)/,$(addsuffix .o,$(UNITS)))
EXPORTS := motion_prepare motion_activate motion_discard \
           motion_init motion_restart motion_step motion_step_observed motion_defaults motion_shutdown motion_contacts \
           motion_ramp_normal motion_pose motion_carried motion_start motion_save motion_capture motion_load motion_forget \
           motion_local_create motion_local_reset motion_local_destroy motion_local_step motion_local_copy motion_local_pose
OBJCOPY ?= objcopy

.PHONY: all verify
all: $(OBJDIR)/libmotion.a

# Check the complete file lists as well as bytes. An unlisted header in an
# include directory could otherwise shadow one of the pinned dependencies.
verify:
	@test -d "$(FTE)" || { echo 'Run tools/prepare-collision.sh first (see README.md).' >&2; exit 1; }
	@test -z "$$(find mover "$(FTE)" ! -type d ! -type f -print -quit)"
	@find mover ! -type d -print | LC_ALL=C sort | diff -u - <(cut -c67- mover.sha256)
	@sha256sum --quiet -c mover.sha256
	@cd "$(FTE)" && find . ! -type d -printf '%P\n' | LC_ALL=C sort | diff -u - <(cut -c67- "$(CURDIR)/collision.sha256")
	@cd "$(FTE)" && sha256sum --quiet -c "$(CURDIR)/collision.sha256"

$(OBJDIR):
	@mkdir -p "$@"

$(OBJDIR)/libmotion.a: $(OBJDIR)/motion.o
	$(AR) rcs "$@.$$$$" "$<" && mv "$@.$$$$" "$@"

$(OBJDIR)/motion.o: $(OBJECTS) Makefile
	$(LD) -r --gc-sections $(addprefix -u ,$(EXPORTS)) -o "$@" $(foreach unit,$(UNITS),"$(OUT)/$(unit).o")
	$(OBJCOPY) --strip-unneeded $(addprefix --keep-global-symbol=,$(EXPORTS)) "$@"

# Static pattern rules split multiword targets when deriving the stem.
# Bind pinned units to exact source paths before adding common prerequisites.
$(foreach unit,$(SOLVER),$(eval $(OBJDIR)/$(unit).o: mover/$(unit).c))
$(foreach unit,$(COMMON),$(eval $(OBJDIR)/$(unit).o: $(ENGINE)/common/$(unit).c))

$(addprefix $(OBJDIR)/,$(addsuffix .o,$(SOLVER))):
	$(CC) $(CPPFLAGS) $(FLAGS) -DMOVER_STANDALONE -c -o "$@" "$<"

$(addprefix $(OBJDIR)/,$(addsuffix .o,$(COMMON))):
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) -DSERVERONLY -c -o "$@" "$<"

$(OBJDIR)/mod_phy.o: $(FTE)/plugins/hl2/mod_phy.c
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) -DFTEPLUGIN -c -o "$@" "$<"

$(OBJDIR)/vbsp.o $(OBJDIR)/props.o: MODE := -DFTEPLUGIN
$(OBJDIR)/%.o: %.c
	$(CC) $(CPPFLAGS) $(INCLUDE) $(FLAGS) $(or $(MODE),-DSERVERONLY) -c -o "$@" "$<"

$(OBJECTS): Makefile collision.sha256 mover.sha256 | verify $(OBJDIR)
-include $(addprefix $(OBJDIR)/,$(addsuffix .d,$(UNITS)))
