// The C interface of the Rust core. Nothing here throws or unwinds.
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MQLModel MQLModel;
typedef struct MQLCamera MQLCamera;

// Borrowed from the model: valid until mql_model_free. All indices are numbers
// of vertices.
typedef struct {
    const float *positions;  // x y z, relative to center
    const float *normals;    // x y z
    size_t vertexCount;
    const uint32_t *triangles, *edges, *features, *lines, *points;
    size_t triangleIndexCount, edgeIndexCount, featureIndexCount, lineIndexCount, pointCount;
    double edgeLength;  // the usual length of an edge
    double center[3], size[3];
    uint64_t nodeCount, elementCount;
    size_t entryCount;  // what can be shown; 0 is the mesh without results
    size_t defaultEntry;
    size_t groupCount;
    // UTF-8, never NULL. The notes are one per line.
    const char *format, *notes;
} MQLModelView;

typedef struct {
    const char *label;  // UTF-8
    size_t stepCount;   // 0 for the mesh without results
    size_t defaultStep;
} MQLEntry;
typedef struct {
    bool hasTime, hasRange;
    double time;
    float smallest, largest;
} MQLStep;
typedef struct {
    const char *name;  // UTF-8
    uint8_t rgb[3];
} MQLGroup;

// Can be called on any thread.
typedef bool (*MQLCancelled)(void *context);

typedef enum { MQLLoaded = 0, MQLFailed = 1, MQLCancelledByCaller = 2 } MQLStatus;

// Reads a file. `error` gets a sentence for the user, cut off if it doesn't fit.
MQLStatus mql_model_load(const char *path, MQLCancelled cancelled, void *context, MQLModel **model, char *error, size_t errorSize);
void mql_model_view(const MQLModel *model, MQLModelView *view);
void mql_model_free(MQLModel *model);

// Return false if there is no such entry, step or group.
bool mql_model_entry(const MQLModel *model, size_t entry, MQLEntry *out);
bool mql_model_step(const MQLModel *model, size_t entry, size_t step, MQLStep *out);
bool mql_model_group(const MQLModel *model, size_t group, MQLGroup *out);
// Two floats per vertex: the place of its color in the texture.
bool mql_model_coordinates(const MQLModel *model, size_t entry, size_t step, float *out, size_t count);

enum { MQLTextureWidth = 256, MQLTextureHeight = 4 };
// RGBA, sRGB, top row first. The top row is the color scale.
void mql_texture(uint8_t pixels[MQLTextureWidth * MQLTextureHeight * 4]);

// Draws a still picture: premultiplied RGBA, sRGB, top row first.
// `size` must be width * height * 4, and both at most 2048.
// False if that takes too long.
bool mql_model_thumbnail(const MQLModel *model, uint32_t width, uint32_t height, uint8_t *pixels, size_t size);

typedef enum { MQLViewIso, MQLViewFront, MQLViewBack, MQLViewLeft, MQLViewRight, MQLViewTop, MQLViewBottom } MQLStandardView;

// Screen coordinates are in points from the center of the view, y pointing up.
MQLCamera *mql_camera_new(void);
void mql_camera_free(MQLCamera *camera);
void mql_camera_set_model(MQLCamera *camera, const MQLModel *model);
void mql_camera_set_viewport(MQLCamera *camera, double width, double height);
void mql_camera_set_standard_view(MQLCamera *camera, MQLStandardView view);
void mql_camera_fit(MQLCamera *camera);
// Decides what the next rotations turn around: the surface under the pointer
// when the model is enlarged, otherwise its center.
void mql_camera_begin_rotation(MQLCamera *camera, const MQLModel *model, double x, double y);
void mql_camera_rotate(MQLCamera *camera, double dx, double dy);
void mql_camera_roll(MQLCamera *camera, double radians);
void mql_camera_pan(MQLCamera *camera, double dx, double dy);
void mql_camera_zoom(MQLCamera *camera, double factor, double x, double y);

typedef struct {
    double quaternion[4];  // x y z w
    double eye[3];
    double halfHeight;  // of the visible area, in model units
    double nearPlane, farPlane;
    double radius;
    double magnification;  // about 1 when the model fits
} MQLCameraState;
void mql_camera_state(const MQLCamera *camera, MQLCameraState *state);

#ifdef __cplusplus
}
#endif
