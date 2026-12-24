#import <CoreGraphics/CoreGraphics.h>
#import <AppKit/AppKit.h>

#include "mesh_core.h"

NS_ASSUME_NONNULL_BEGIN

// An immutable model from the Rust core.
@interface MQLLoadedModel : NSObject
@property(nonatomic, readonly) const MQLModel *handle;
@property(nonatomic, readonly) MQLModelView view;
// "40 × 30 × 20 mm", in the user's number format.
@property(nonatomic, readonly) NSString *sizeDescription;
@property(nonatomic, readonly) NSString *countDescription;
// What is not shown, one sentence per line, or empty.
@property(nonatomic, readonly) NSString *notes;
// What can be shown: the mesh, and then the results.
@property(nonatomic, readonly) NSArray<NSString *> *entryLabels;

- (MQLEntry)entry:(size_t)entry;
- (MQLStep)step:(size_t)step ofEntry:(size_t)entry;
// The names and colors of the groups of elements that can be seen.
- (void)enumerateGroups:(void (^)(NSString *name, NSColor *color, BOOL *stop))block;
// For MQLSetColors. Takes a moment for large meshes.
- (NSData *)coordinatesForEntry:(size_t)entry step:(size_t)step;

// Blocks. Returns nil when `cancelled` returned YES, or with an error.
+ (nullable instancetype)modelWithContentsOfURL:(NSURL *)url
                                      cancelled:(nullable BOOL (^)(void))cancelled
                                          error:(NSError **)error;
- (nullable CGImageRef)newThumbnailWithWidth:(uint32_t)width height:(uint32_t)height CF_RETURNS_RETAINED;
@end

NS_ASSUME_NONNULL_END
