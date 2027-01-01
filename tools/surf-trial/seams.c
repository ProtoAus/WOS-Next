// SPDX-License-Identifier: GPL-2.0-or-later
// Compile on its own with section GC. Only the synthetic brushes below are used.
#include "motion/collision/com_bih.c"
#include <assert.h>
#include <stdio.h>
#ifdef NDEBUG
#error Seam checks require assertions
#endif

static void seam(int mode, float start, float end, float leave, int expected) {
    mplane_t planes[] = {
        {.normal={.8f,0,.6f}}, {.normal={0,1,0},.dist=leave},
        {.normal={.64f,-.6f,.48f},.dist=-.1f}
    };
    q2cbrushside_t sides[] = {{.plane=planes}, {.plane=planes+1}, {.plane=planes+2}};
    q2cbrush_t pieces[] = {
        {.brushside=sides, .numsides=2, .contents=FTECONTENTS_BODY},
        {.brushside=sides+2, .numsides=1, .contents=FTECONTENTS_BODY}
    };
    boxway_t way = {.start={start/.8f,0,0}, .end={end/.8f,1,0}};
    boxstop_t stop = {.share=1,.limit=1,.side=-1};
    int result = BoxSweep_Brush(&way, pieces, 2, BIH_BrushSide, &stop, mode);
    assert(result == expected);
    if (result != BOX_SEAM) return;
    assert(stop.side == 0 && stop.share > 0 && stop.share < 1);
    assert(!BIH_SeamCovered(&way, stop.share, pieces, pieces, 1, stop.side));
    assert(BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));
    planes[2].dist = -.21f; // inside but less than a clearance
    assert(!BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));
    planes[2].dist = -.5f; // actual gap
    assert(!BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));
    planes[2] = (mplane_t){.normal={0,-1,0}, .dist=-.1f}; // wall
    assert(!BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));

    // A steeper approach reaches the adjacent piece at exit, but it
    // must be close enough at the start to support zero-time contact.
    way.end[0] = -.06f/.8f;
    way.end[1] = 5;
    planes[1].dist = 1;
    assert(BoxSweep_Brush(&way, pieces, 2, BIH_BrushSide, &stop, mode) == BOX_SEAM);
    planes[2] = (mplane_t){.normal={.64f,-.6f,.48f}, .dist=-.2f};
    assert(!BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));
    planes[2].dist = -.05f;
    assert(BIH_SeamCovered(&way, stop.share, pieces, pieces, 2, stop.side));
}

int main(void) {
    seam(BOX_TRIAL_PROP, .02f, -.02f, .43f, BOX_SEAM);
    seam(BOX_TRIAL_PROP, .04f, -.04f, .43f, BOX_MISSED);
    seam(BOX_TRIAL_PROP, .02f, -.02f, .02f, BOX_MISSED);
    seam(BOX_TRIAL_PROP, .02f, -.02f, .75f, BOX_STOPPED);
    seam(BOX_TRIAL, .02f, -.02f, .43f, BOX_STOPPED);
    seam(BOX_STANDARD, .02f, -.02f, .43f, BOX_STOPPED);
    puts("PASS: covered edge, exposed exit, shallow or distant neighbor, wall and standard controls");
}
