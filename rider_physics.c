// SPDX-License-Identifier: GPL-2.0-or-later
// Single-threaded, cosmetic only. Body origins are the animated pivots; the
// shapes (and hence centers of mass) are offset from them in joint space.
#include "third_party/box3d/include/box3d/box3d.h"
#include <stdlib.h>

typedef struct { float q[4], p[4]; } Joint;

enum Part {
    Pelvis, Chest, Helmet, ThighL, ThighR, ArmL, ArmR,
    ShinL, ShinR, ForearmL, ForearmR, PartCount
};

typedef struct {
    b3WorldId world;
    b3BodyId body[PartCount];
    b3MeshData *mesh; // The world borrows this until b3DestroyWorld.
} Doll;

// The helmet follows Neck, not Head. Capsules include the boots and gloves.
static const struct {
    int bone;
    enum Part parent;
    float mass, z, radius, length;
} parts[PartCount] = {
    [Pelvis]   = { 0, Pelvis, 11, 0, 0, 0 },
    [Chest]    = { 7, Pelvis, 16, 10, 0, 0 },
    [Helmet]   = { 9, Chest, 5, 7, 6.6f, 0 },
    [ThighL]   = { 1, Pelvis, 6, -6.75f, 3.8f, 7 },
    [ThighR]   = { 4, Pelvis, 6, -6.75f, 3.8f, 7 },
    [ArmL]     = { 11, Chest, 3, -5.5f, 3.3f, 5 },
    [ArmR]     = { 14, Chest, 3, -5.5f, 3.3f, 5 },
    [ShinL]    = { 2, ThighL, 4, -8.4f, 3.6f, 11 },
    [ShinR]    = { 5, ThighR, 4, -8.4f, 3.6f, 11 },
    [ForearmL] = { 12, ArmL, 2, -7.8f, 3.2f, 10 },
    [ForearmR] = { 15, ArmR, 2, -7.8f, 3.2f, 10 },
};

static b3Vec3 vec(const float *v) {
    return (b3Vec3){v[0], v[1], v[2]};
}

enum { Scenery = 1, Torso = 2, Proximal = 4, Distal = 8 };

// The world is centered on the initial pelvis. Cover the short flight with
// the inward-facing side of a slab, centered at the nearest point on the plane.
static bool slab(b3WorldId world, b3Vec3 normal, float distance) {
    b3BodyDef body = b3DefaultBodyDef();
    body.position = b3MulSV(-distance - 64, normal);
    body.rotation = b3ComputeQuatBetweenUnitVectors(b3Vec3_axisZ, normal);
    b3BodyId id = b3CreateBody(world, &body);
    if (B3_IS_NULL(id)) return false;
    b3ShapeDef shape = b3DefaultShapeDef();
    shape.filter.categoryBits = Scenery;
    b3BoxHull box = b3MakeBoxHull(2048, 2048, 64);
    return B3_IS_NON_NULL(b3CreateHullShape(id, &shape, &box.base));
}

// One static shape with a triangle BVH. b3CreateMesh copies its inputs.
static bool scenery(Doll *doll, const float *points, int count) {
    if (!points || count < 1 || count > 2048) return false;
    b3MeshDef mesh = {.triangleCount = count, .vertexCount = count * 3,
                      .useMedianSplit = true, .identifyEdges = true,
                      .weldVertices = true, .weldTolerance = 0.015625f};
    mesh.vertices = malloc(mesh.vertexCount * sizeof(*mesh.vertices));
    mesh.indices = malloc(mesh.vertexCount * sizeof(*mesh.indices));
    if (mesh.vertices && mesh.indices) {
        for (int i = 0; i < mesh.vertexCount; i++) {
            mesh.vertices[i] = vec(points + 3 * i);
            mesh.indices[i] = i;
        }
        doll->mesh = b3CreateMesh(&mesh, NULL, 0);
    }
    free(mesh.vertices);
    free(mesh.indices);
    if (!doll->mesh) return false;
    b3BodyDef body = b3DefaultBodyDef();
    b3BodyId id = b3CreateBody(doll->world, &body);
    if (B3_IS_NULL(id)) return false;
    b3ShapeDef shape = b3DefaultShapeDef();
    shape.filter.categoryBits = Scenery;
    return B3_IS_NON_NULL(b3CreateMeshShape(id, &shape, doll->mesh, b3Vec3_one));
}

static bool shape_part(b3BodyId id, enum Part part) {
    b3ShapeDef shape = b3DefaultShapeDef();
    shape.filter.categoryBits = part <= Helmet ? Torso : part >= ShinL ? Distal : Proximal;
    shape.filter.maskBits = Scenery | (part <= Helmet ? Distal : part >= ShinL ? Torso : 0);
    float mass = parts[part].mass;
    b3Vec3 center = {0, 0, parts[part].z};
    if (part == Pelvis || part == Chest) {
        float x = part == Pelvis ? 9 : 10, z = part == Pelvis ? 7 : 14;
        b3BoxHull box = b3MakeOffsetBoxHull(x / 2, 7.5f, z / 2, center);
        shape.density = mass / (x * 15 * z);
        return B3_IS_NON_NULL(b3CreateHullShape(id, &shape, &box.base));
    }
    if (part == Helmet) {
        b3Sphere sphere = {center, parts[part].radius};
        shape.density = mass / b3ComputeSphereMass(&sphere, 1).mass;
        return B3_IS_NON_NULL(b3CreateSphereShape(id, &shape, &sphere));
    }
    if (part == ShinL || part == ShinR) center.x = 0.5f;
    b3Capsule capsule = {center, center, parts[part].radius};
    capsule.center1.z -= parts[part].length / 2;
    capsule.center2.z += parts[part].length / 2;
    shape.density = mass / b3ComputeCapsuleMass(&capsule, 1).mass;
    return B3_IS_NON_NULL(b3CreateCapsuleShape(id, &shape, &capsule));
}

static bool connect(Doll *doll, enum Part part) {
    b3BodyId parent = doll->body[parts[part].parent], child = doll->body[part];
    // Use the live pivot but the common rest axes for the angular limits.
    b3Vec3 anchor = b3Body_GetLocalPoint(parent, b3Body_GetPosition(child));
    float length2 = b3LengthSquared(anchor);
    if (length2 < 1 || length2 > 32 * 32) return false;
    if (part >= ShinL) {
        b3RevoluteJointDef joint = b3DefaultRevoluteJointDef();
        joint.base.bodyIdA = parent;
        joint.base.bodyIdB = child;
        joint.base.localFrameA.p = anchor;
        b3Vec3 axis = {0, part >= ForearmL ? -1 : 1, 0};
        joint.base.localFrameA.q = joint.base.localFrameB.q =
            b3ComputeQuatBetweenUnitVectors(b3Vec3_axisZ, axis);
        joint.enableLimit = true;
        joint.lowerAngle = -0.04f;
        joint.upperAngle = 2.34f;
        return B3_IS_NON_NULL(b3CreateRevoluteJoint(doll->world, &joint));
    }
    b3SphericalJointDef joint = b3DefaultSphericalJointDef();
    joint.base.bodyIdA = parent;
    joint.base.bodyIdB = child;
    joint.base.localFrameA.p = anchor;
    joint.enableConeLimit = joint.enableTwistLimit = true;
    joint.coneAngle = part <= Helmet ? 0.6f : part < ArmL ? 1.27f : 1.53f;
    joint.upperTwistAngle = part < ArmL ? 0.65f : 1.1f;
    joint.lowerTwistAngle = -joint.upperTwistAngle;
    return B3_IS_NON_NULL(b3CreateSphericalJoint(doll->world, &joint));
}

void rider_doll_drop(Doll *doll) {
    if (B3_IS_NON_NULL(doll->world)) b3DestroyWorld(doll->world);
    if (doll->mesh) b3DestroyMesh(doll->mesh);
    free(doll);
}

Doll *rider_doll_new(const Joint pose[17], const float velocity[3], float floor_distance,
                     const float *wall, const float *points, int triangles, unsigned broken,
                     const float (*motion)[6]) {
    // `motion`: every part has a velocity and a spin of its own, in the order
    // of the enum. A body that was struck, not one that ran into something.
    // Doll holds the exclusive Rust guard across creation, stepping and teardown.
    static bool initialized;
    if (!initialized) {
        b3SetLengthUnitsPerMeter(40);
        initialized = true;
    }
    Doll *doll = calloc(1, sizeof(*doll));
    if (!doll) return NULL;
    b3WorldDef world = b3DefaultWorldDef();
    world.workerCount = 1;
    world.gravity = (b3Vec3){0, 0, -800};
    world.maximumLinearSpeed = motion ? 4500 : 900;
    doll->world = b3CreateWorld(&world);
    if (B3_IS_NULL(doll->world)) goto fail;
    if (triangles) {
        if (!scenery(doll, points, triangles)) goto fail;
    } else if (!slab(doll->world, b3Vec3_axisZ, floor_distance) ||
               (wall && !slab(doll->world, vec(wall), wall[3]))) goto fail;

    for (enum Part i = Pelvis; i < PartCount; i++) {
        const Joint *j = &pose[parts[i].bone];
        b3BodyDef body = b3DefaultBodyDef();
        body.type = b3_dynamicBody;
        body.position = vec(j->p);
        body.rotation = b3NormalizeQuat((b3Quat){vec(j->q), j->q[3]});
        body.linearVelocity = vec(motion ? motion[i] : velocity);
        if (motion) body.angularVelocity = vec(motion[i] + 3);
        body.linearDamping = motion ? 0.02f : 0.75f;
        body.angularDamping = motion ? 1.1f : 3;
        body.sleepThreshold = 8;
        doll->body[i] = b3CreateBody(doll->world, &body);
        if (B3_IS_NULL(doll->body[i]) || !shape_part(doll->body[i], i)) goto fail;
        // The crash has already happened. Start with the failed mount open;
        // keep all joints below it, including the elbow or knee, working.
        if (broken & (1u << parts[i].bone)) {
            float side = i == ArmL || i == ThighL || i == ForearmL || i == ShinL ? 1 : -1;
            b3Vec3 kick = {-85, 115 * side, i == Helmet ? 155 : 75};
            b3Body_ApplyLinearImpulseToCenter(doll->body[i], b3MulSV(parts[i].mass, kick), true);
            b3Body_SetAngularVelocity(doll->body[i], (b3Vec3){side * 9, -8, 4});
        } else if (i != Pelvis && !connect(doll, i)) goto fail;
    }
    if (motion) return doll;
    // One kick to break up rigid translation; velocity is already speed-limited.
    b3Vec3 impulse = b3MulSV(0.2f * parts[Chest].mass, vec(velocity));
    b3Body_ApplyLinearImpulseToCenter(doll->body[Chest], impulse, true);
    return doll;
fail:
    rider_doll_drop(doll);
    return NULL;
}

bool rider_doll_step(Doll *doll, Joint pose[17]) {
    b3World_Step(doll->world, 1.0f / 60, 4);
    for (enum Part i = Pelvis; i < PartCount; i++) {
        b3Transform t = b3Body_GetTransform(doll->body[i]);
        pose[parts[i].bone] = (Joint){{t.q.v.x, t.q.v.y, t.q.v.z, t.q.s}, {t.p.x, t.p.y, t.p.z, 0}};
    }
    return b3World_GetAwakeBodyCount(doll->world) != 0;
}
