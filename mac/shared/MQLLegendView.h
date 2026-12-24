#import <Cocoa/Cocoa.h>

#import "MQLModelLoader.h"

NS_ASSUME_NONNULL_BEGIN

// Says what the colors mean: a scale for results, or the names of the groups.
@interface MQLLegendView : NSView
- (void)showModel:(MQLLoadedModel *)model entry:(size_t)entry step:(size_t)step;
@property(nonatomic, readonly) BOOL isEmpty;
@end

NS_ASSUME_NONNULL_END
