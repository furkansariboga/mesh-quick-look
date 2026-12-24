#import <Cocoa/Cocoa.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, MQLTool) { MQLToolRotate, MQLToolMove, MQLToolZoom };

// Shows a mesh file, with zoom, move and rotate for a mouse and a trackpad.
@interface MQLViewerView : NSView

// Loads in the background and shows a spinner, or a message if it fails.
// `completion` runs on the main thread, and not at all after a newer load.
- (void)loadURL:(NSURL *)url completion:(nullable void (^)(NSError *_Nullable error))completion;
- (void)cancel;

@property(nonatomic) MQLTool tool;
@property(nonatomic) BOOL showsEdges;
// Shows another result, or another time step of it.
- (void)showEntry:(NSUInteger)entry step:(NSUInteger)step completion:(nullable void (^)(void))completion;
@property(nonatomic, readonly) NSUInteger entry, step;

// For tests.
@property(nonatomic, readonly) NSView *eventView;
@property(nonatomic, readonly) NSDictionary<NSString *, NSNumber *> *cameraState;
- (NSImage *)snapshot;
// With the text and the color scale, but without the controls.
- (NSBitmapImageRep *)pictureWithScale:(CGFloat)scale;
@property(nonatomic, readonly) NSArray<NSString *> *entryLabels;

@end

NS_ASSUME_NONNULL_END
