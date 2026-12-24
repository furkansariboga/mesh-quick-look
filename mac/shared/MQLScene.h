#import <SceneKit/SceneKit.h>

#import "MQLModelLoader.h"

NS_ASSUME_NONNULL_BEGIN

// The surfaces, lines and points, without colors yet.
SCNNode *MQLMakeBodyNode(MQLLoadedModel *model);
// Changes what the colors of that node show. `coordinates` is from the model.
void MQLSetColors(SCNNode *body, MQLLoadedModel *model, NSData *coordinates);
// The borders of all elements, or only of the shape. nil when there are none.
SCNNode *_Nullable MQLMakeEdgeNode(MQLLoadedModel *model, BOOL onlyShape);

// The color scale from low to high.
CGImageRef MQLCopyScaleImage(void) CF_RETURNS_RETAINED;

NS_ASSUME_NONNULL_END
