#import "MQLViewerView.h"

#import <SceneKit/SceneKit.h>
#import <os/log.h>

#import "MQLLegendView.h"
#import "MQLScene.h"

#include <atomic>
#include <cmath>
#include <memory>

@class MQLEventView;

@interface MQLViewerView ()
- (void)rotateBy:(NSPoint)delta;
- (void)beginRotationAt:(NSPoint)point;
- (void)moveBy:(NSPoint)delta;
- (void)zoomBy:(double)factor at:(NSPoint)point;
- (void)rollBy:(double)radians;
- (void)fit;
@end

// Receives all mouse and trackpad events. Points are from the center, y up.
@interface MQLEventView : NSView
@property(nonatomic, weak) MQLViewerView *viewer;
@end

@implementation MQLEventView {
    NSPoint _last, _start;
    BOOL _moved;
    MQLTool _dragTool;
}

// Quick Look moves its window when the background is dragged, and its panel
// isn't always the key window. Both must not get in the way.
- (BOOL)mouseDownCanMoveWindow { return NO; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
// Space, Escape and the arrow keys belong to Quick Look.
- (BOOL)acceptsFirstResponder { return NO; }

- (NSPoint)pointOf:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    return NSMakePoint(p.x - NSMidX(self.bounds), p.y - NSMidY(self.bounds));
}

- (void)beginDrag:(NSEvent *)event tool:(MQLTool)tool {
    _last = _start = [self pointOf:event];
    _moved = NO;
    _dragTool = tool;
    if (tool == MQLToolRotate) [self.viewer beginRotationAt:_start];
}
- (void)continueDrag:(NSEvent *)event {
    NSPoint p = [self pointOf:event];
    NSPoint delta = NSMakePoint(p.x - _last.x, p.y - _last.y);
    if (delta.x == 0 && delta.y == 0) return;
    _last = p;
    _moved = YES;
    switch (_dragTool) {
        case MQLToolRotate: [self.viewer rotateBy:delta]; break;
        case MQLToolMove: [self.viewer moveBy:delta]; break;
        case MQLToolZoom: [self.viewer zoomBy:exp(delta.y * 0.01) at:_start]; break;
    }
}

- (void)mouseDown:(NSEvent *)event {
    NSEventModifierFlags flags = event.modifierFlags;
    MQLTool tool = self.viewer.tool;
    if (flags & (NSEventModifierFlagShift | NSEventModifierFlagControl)) tool = MQLToolMove;
    else if (flags & NSEventModifierFlagOption) tool = MQLToolZoom;
    [self beginDrag:event tool:tool];
}
- (void)mouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)mouseUp:(NSEvent *)event {
    if (event.clickCount == 2 && !_moved) [self.viewer fit];
}
- (void)rightMouseDown:(NSEvent *)event { [self beginDrag:event tool:MQLToolMove]; }
- (void)rightMouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)rightMouseUp:(NSEvent *)event {}
- (void)otherMouseDown:(NSEvent *)event { [self beginDrag:event tool:MQLToolMove]; }
- (void)otherMouseDragged:(NSEvent *)event { [self continueDrag:event]; }
- (void)otherMouseUp:(NSEvent *)event {}

- (void)scrollWheel:(NSEvent *)event {
    // A trackpad (and a Magic Mouse) reports phases, a wheel doesn't.
    BOOL touch = event.phase != NSEventPhaseNone || event.momentumPhase != NSEventPhaseNone;
    double dx = event.scrollingDeltaX, dy = event.scrollingDeltaY;
    if (touch && !(event.modifierFlags & (NSEventModifierFlagOption | NSEventModifierFlagCommand))) {
        [self.viewer moveBy:NSMakePoint(dx, -dy)];
        return;
    }
    double amount = fabs(dy) >= fabs(dx) ? dy : dx;  // Shift swaps the axes
    // Rolling the wheel away enlarges, whatever the scroll direction setting is.
    if (event.isDirectionInvertedFromDevice) amount = -amount;
    double step = event.hasPreciseScrollingDeltas ? 0.01 : 0.12;
    [self.viewer zoomBy:exp(MAX(-0.7, MIN(0.7, amount * step))) at:[self pointOf:event]];
}
- (void)magnifyWithEvent:(NSEvent *)event { [self.viewer zoomBy:MAX(0.2, 1 + event.magnification) at:[self pointOf:event]]; }
- (void)rotateWithEvent:(NSEvent *)event { [self.viewer rollBy:event.rotation * M_PI / 180]; }
- (void)smartMagnifyWithEvent:(NSEvent *)event { [self.viewer fit]; }

- (BOOL)isAccessibilityElement { return YES; }
- (NSAccessibilityRole)accessibilityRole { return NSAccessibilityImageRole; }
- (NSString *)accessibilityLabel { return @"3D model"; }

@end

// Controls that react to the first click, although Quick Look isn't active.
@interface MQLButton : NSButton
@end
@implementation MQLButton
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end
@interface MQLSegments : NSSegmentedControl
@end
@implementation MQLSegments
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end
@interface MQLPopUp : NSPopUpButton
@end
@implementation MQLPopUp
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end

@interface MQLSlider : NSSlider
@end
@implementation MQLSlider
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)acceptsFirstResponder { return NO; }
@end

@implementation MQLViewerView {
    SCNView *_sceneView;
    MQLEventView *_eventView;
    NSVisualEffectView *_bar;
    MQLSegments *_tools;
    NSStackView *_results;
    MQLPopUp *_entries;
    MQLSlider *_steps;
    MQLButton *_edgeSwitch;
    MQLLegendView *_legend;
    NSTextField *_info, *_notes, *_message;
    NSProgressIndicator *_spinner;
    SCNNode *_cameraNode, *_body, *_edges, *_features;
    MQLLoadedModel *_model;
    MQLCamera *_camera;
    std::shared_ptr<std::atomic<bool>> _stop;
    NSUInteger _colorRequest;
}

- (instancetype)initWithFrame:(NSRect)frame {
    if ((self = [super initWithFrame:frame])) [self setUp];
    return self;
}
- (instancetype)initWithCoder:(NSCoder *)coder {
    if ((self = [super initWithCoder:coder])) [self setUp];
    return self;
}

- (void)setUp {
    _camera = mql_camera_new();
    NSAutoresizingMaskOptions fill = NSViewWidthSizable | NSViewHeightSizable;

    _sceneView = [[SCNView alloc] initWithFrame:self.bounds options:nil];
    _sceneView.autoresizingMask = fill;
    _sceneView.antialiasingMode = SCNAntialiasingModeMultisampling4X;
    _sceneView.allowsCameraControl = NO;
    _sceneView.hidden = YES;
    [self addSubview:_sceneView];

    _eventView = [[MQLEventView alloc] initWithFrame:self.bounds];
    _eventView.autoresizingMask = fill;
    _eventView.viewer = self;

    _message = [NSTextField wrappingLabelWithString:@""];
    _message.alignment = NSTextAlignmentCenter;
    _message.textColor = NSColor.secondaryLabelColor;
    _message.selectable = NO;
    _spinner = [[NSProgressIndicator alloc] initWithFrame:NSZeroRect];
    _spinner.style = NSProgressIndicatorStyleSpinning;
    _spinner.displayedWhenStopped = NO;
    _info = [NSTextField labelWithString:@""];
    _info.font = [NSFont monospacedDigitSystemFontOfSize:11 weight:NSFontWeightRegular];
    _info.textColor = NSColor.secondaryLabelColor;
    _info.lineBreakMode = NSLineBreakByTruncatingTail;
    [_info setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    _notes = [NSTextField labelWithString:@""];
    _notes.font = [NSFont systemFontOfSize:11];
    _notes.textColor = NSColor.systemOrangeColor;
    _notes.maximumNumberOfLines = 5;
    _notes.lineBreakMode = NSLineBreakByTruncatingTail;
    [_notes setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow forOrientation:NSLayoutConstraintOrientationHorizontal];
    _legend = [[MQLLegendView alloc] initWithFrame:NSZeroRect];
    _legend.hidden = YES;
    _showsEdges = YES;
    [self setUpBar];

    for (NSView *v in @[ _message, _spinner, _info, _notes, _legend, _bar ]) {
        v.translatesAutoresizingMaskIntoConstraints = NO;
        [self addSubview:v];
    }
    // Only the bar may take clicks away from the model.
    [self addSubview:_eventView positioned:NSWindowBelow relativeTo:_bar];
    [NSLayoutConstraint activateConstraints:@[
        [_message.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_message.centerYAnchor constraintEqualToAnchor:self.centerYAnchor],
        [_message.widthAnchor constraintLessThanOrEqualToAnchor:self.widthAnchor constant:-40],
        [_spinner.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_spinner.centerYAnchor constraintEqualToAnchor:self.centerYAnchor],
        [_info.leadingAnchor constraintEqualToAnchor:self.leadingAnchor constant:12],
        [_info.trailingAnchor constraintLessThanOrEqualToAnchor:self.trailingAnchor constant:-12],
        [_info.topAnchor constraintEqualToAnchor:self.topAnchor constant:10],
        [_notes.leadingAnchor constraintEqualToAnchor:_info.leadingAnchor],
        [_notes.trailingAnchor constraintLessThanOrEqualToAnchor:self.trailingAnchor constant:-12],
        [_notes.topAnchor constraintEqualToAnchor:_info.bottomAnchor constant:3],
        [_legend.trailingAnchor constraintEqualToAnchor:self.trailingAnchor constant:-10],
        [_legend.topAnchor constraintEqualToAnchor:self.topAnchor constant:34],
        [_bar.centerXAnchor constraintEqualToAnchor:self.centerXAnchor],
        [_bar.bottomAnchor constraintEqualToAnchor:self.bottomAnchor constant:-12],
    ]];
    [self updateLayoutForSize];
}

- (void)setUpBar {
    _tools = [MQLSegments segmentedControlWithLabels:@[ @"Rotate", @"Move", @"Zoom" ]
                                        trackingMode:NSSegmentSwitchTrackingSelectOne
                                              target:self
                                              action:@selector(chooseTool:)];
    _tools.selectedSegment = MQLToolRotate;
    _tools.toolTip = @"What dragging does. Shift-drag always moves.";
    [_tools setAccessibilityLabel:@"Drag tool"];
    MQLButton * (^button)(NSString *, NSString *, SEL) = ^(NSString *title, NSString *help, SEL action) {
        MQLButton *b = [MQLButton buttonWithTitle:title target:self action:action];
        b.toolTip = help;
        [b setAccessibilityLabel:help];
        return b;
    };
    MQLPopUp *views = [[MQLPopUp alloc] initWithFrame:NSZeroRect pullsDown:YES];
    [views addItemsWithTitles:@[ @"View", @"Isometric", @"Front", @"Back", @"Left", @"Right", @"Top", @"Bottom" ]];
    views.target = self;
    views.action = @selector(chooseView:);
    views.toolTip = @"Standard views";

    _edgeSwitch = [MQLButton checkboxWithTitle:@"Edges" target:self action:@selector(toggleEdges:)];
    _edgeSwitch.toolTip = @"Show the borders of the elements";
    _edgeSwitch.state = NSControlStateValueOn;

    _entries = [[MQLPopUp alloc] initWithFrame:NSZeroRect pullsDown:NO];
    _entries.target = self;
    _entries.action = @selector(chooseEntry:);
    _entries.toolTip = @"What the colors show";
    [_entries setAccessibilityLabel:@"Result"];
    _steps = [MQLSlider sliderWithValue:0 minValue:0 maxValue:1 target:self action:@selector(chooseStep:)];
    _steps.toolTip = @"Time step";
    [_steps setAccessibilityLabel:@"Time step"];
    _results = [NSStackView stackViewWithViews:@[ _entries, _steps ]];
    _results.spacing = 8;
    for (NSControl *c in _results.arrangedSubviews) c.controlSize = NSControlSizeSmall;
    [_entries.widthAnchor constraintLessThanOrEqualToConstant:300].active = YES;
    [_steps.widthAnchor constraintEqualToConstant:130].active = YES;

    NSStackView *row = [NSStackView stackViewWithViews:@[
        _tools, button(@"−", @"Zoom out", @selector(zoomOut:)), button(@"+", @"Zoom in", @selector(zoomIn:)),
        button(@"Fit", @"Show the whole mesh", @selector(fitAction:)), views, _edgeSwitch
    ]];
    row.spacing = 6;
    for (NSControl *c in row.arrangedSubviews) c.controlSize = NSControlSizeSmall;
    NSStackView *stack = [NSStackView stackViewWithViews:@[ _results, row ]];
    stack.orientation = NSUserInterfaceLayoutOrientationVertical;
    stack.spacing = 6;
    stack.edgeInsets = NSEdgeInsetsMake(6, 8, 6, 8);
    stack.translatesAutoresizingMaskIntoConstraints = NO;

    _bar = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
    _bar.material = NSVisualEffectMaterialPopover;
    _bar.blendingMode = NSVisualEffectBlendingModeWithinWindow;
    _bar.state = NSVisualEffectStateActive;
    _bar.wantsLayer = YES;
    _bar.layer.cornerRadius = 8;
    _bar.layer.masksToBounds = YES;
    _bar.hidden = YES;
    [_bar addSubview:stack];
    [NSLayoutConstraint activateConstraints:@[
        [stack.leadingAnchor constraintEqualToAnchor:_bar.leadingAnchor], [stack.trailingAnchor constraintEqualToAnchor:_bar.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:_bar.topAnchor], [stack.bottomAnchor constraintEqualToAnchor:_bar.bottomAnchor]
    ]];
}

- (void)dealloc {
    if (_stop) *_stop = true;
    mql_camera_free(_camera);
}

#pragma mark Loading

- (void)cancel {
    if (_stop) *_stop = true;
    _stop = nullptr;
}

- (void)loadURL:(NSURL *)url completion:(void (^)(NSError *))completion {
    [self cancel];
    auto stop = std::make_shared<std::atomic<bool>>(false);
    _stop = stop;
    _message.stringValue = @"";
    _info.stringValue = _notes.stringValue = @"";
    _legend.hidden = YES;
    _model = nil;  // also keeps the bar away
    _sceneView.scene = nil;
    _body = _edges = _features = nil;
    _sceneView.hidden = _bar.hidden = YES;
    [_spinner startAnimation:nil];
    __weak MQLViewerView *weakSelf = self;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSError *error = nil;
        MQLLoadedModel *model = [MQLLoadedModel modelWithContentsOfURL:url cancelled:^{ return (BOOL)stop->load(); } error:&error];
        SCNNode *body = nil, *edges = nil, *features = nil;
        size_t entry = model.view.defaultEntry, step = model ? [model entry:entry].defaultStep : 0;
        if (model) {
            body = MQLMakeBodyNode(model);
            MQLSetColors(body, model, [model coordinatesForEntry:entry step:step]);
            edges = MQLMakeEdgeNode(model, NO);
            features = MQLMakeEdgeNode(model, YES);
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            MQLViewerView *view = weakSelf;
            if (!view || *stop) return;
            [view->_spinner stopAnimation:nil];
            if (model) {
                view->_body = body;
                view->_edges = edges;
                view->_features = features;
                view->_entry = entry;
                view->_step = step;
                [view showModel:model];
            }
            else view->_message.stringValue = error.localizedDescription;
            if (completion) completion(error);
        });
    });
}

- (void)showModel:(MQLLoadedModel *)model {
    SCNScene *scene = [SCNScene scene];
    [scene.rootNode addChildNode:_body];
    if (_edges) [scene.rootNode addChildNode:_edges];
    if (_features) [scene.rootNode addChildNode:_features];

    // The lights move with the camera, like a lamp on the viewer's shoulder.
    _cameraNode = [SCNNode node];
    _cameraNode.camera = [SCNCamera camera];
    _cameraNode.camera.usesOrthographicProjection = YES;
    void (^light)(SCNLightType, CGFloat, CGFloat, CGFloat) = ^(SCNLightType type, CGFloat intensity, CGFloat pitch, CGFloat yaw) {
        SCNNode *node = [SCNNode node];
        node.light = [SCNLight light];
        node.light.type = type;
        node.light.intensity = intensity;
        node.eulerAngles = SCNVector3Make(pitch, yaw, 0);
        [self->_cameraNode addChildNode:node];
    };
    light(SCNLightTypeAmbient, 260, 0, 0);
    light(SCNLightTypeDirectional, 720, -0.6, -0.45);
    light(SCNLightTypeDirectional, 260, 0.3, 0.8);
    [scene.rootNode addChildNode:_cameraNode];

    _model = model;
    _sceneView.scene = scene;
    _sceneView.pointOfView = _cameraNode;
    _sceneView.hidden = _bar.hidden = NO;
    _info.stringValue = [NSString stringWithFormat:@"%@  ·  %@", model.sizeDescription, model.countDescription];
    _notes.stringValue = model.notes;
    [_entries removeAllItems];
    for (NSString *label in model.entryLabels) {
        // The menu would drop the first one of two with the same title.
        NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:label action:nil keyEquivalent:@""];
        [_entries.menu addItem:item];
    }
    _results.hidden = model.entryLabels.count < 2;
    [self updateResults];
    mql_camera_set_model(_camera, model.handle);
    [self updateBackground];
    [self updateLayoutForSize];
#ifdef MQL_SELF_TEST
    [self performSelector:@selector(testEvents) withObject:nil afterDelay:1];
#elif defined(MQL_DIAGNOSTICS)
    for (NSNumber *delay in @[ @1, @3, @6 ]) [self performSelector:@selector(writeTimedDiagnostics) withObject:nil afterDelay:delay.doubleValue];
#endif
}

#pragma mark Results

- (NSArray<NSString *> *)entryLabels { return _model.entryLabels ?: @[]; }

// The controls and the color scale.
- (void)updateResults {
    if (!_model) return;
    MQLEntry e = [_model entry:_entry];
    [_entries selectItemAtIndex:(NSInteger)_entry];
    _steps.hidden = e.stepCount < 2;
    _steps.maxValue = MAX(1, (double)e.stepCount - 1);
    _steps.integerValue = (NSInteger)_step;
    [_legend showModel:_model entry:_entry step:_step];
    [self updateVisibility];
}

- (void)showEntry:(NSUInteger)entry step:(NSUInteger)step completion:(void (^)(void))completion {
    if (!_model || entry >= _model.entryLabels.count) return;
    size_t steps = [_model entry:entry].stepCount;
    step = steps ? MIN(step, steps - 1) : 0;
    _entry = entry;
    _step = step;
    [self updateResults];
    NSUInteger request = ++_colorRequest;
    MQLLoadedModel *model = _model;
    __weak MQLViewerView *weakSelf = self;
    static dispatch_queue_t queue = dispatch_queue_create("io.github.furkansariboga.MeshQuickLook.colors", DISPATCH_QUEUE_SERIAL);
    dispatch_async(queue, ^{
        __block BOOL wanted = YES;
        dispatch_sync(dispatch_get_main_queue(), ^{
            MQLViewerView *view = weakSelf;
            wanted = view && view->_colorRequest == request && view->_model == model;
        });
        if (!wanted) return;  // the slider has moved on
        NSData *coordinates = [model coordinatesForEntry:entry step:step];
        dispatch_async(dispatch_get_main_queue(), ^{
            MQLViewerView *view = weakSelf;
            if (view && view->_model == model) MQLSetColors(view->_body, model, coordinates);
            if (completion) completion();
        });
    });
}
- (void)chooseEntry:(id)sender {
    NSUInteger entry = (NSUInteger)MAX(0, _entries.indexOfSelectedItem);
    size_t steps = [_model entry:entry].stepCount;
    // Stay at the same time when the other result has it too.
    BOOL same = steps > 1 && steps == [_model entry:_entry].stepCount;
    [self showEntry:entry step:same ? _step : [_model entry:entry].defaultStep completion:nil];
}
- (void)chooseStep:(id)sender {
    NSUInteger step = (NSUInteger)lround(_steps.doubleValue);
    if (step != _step) [self showEntry:_entry step:step completion:nil];
}
- (void)toggleEdges:(id)sender { self.showsEdges = _edgeSwitch.state == NSControlStateValueOn; }
- (void)setShowsEdges:(BOOL)shows {
    _showsEdges = shows;
    _edgeSwitch.state = shows ? NSControlStateValueOn : NSControlStateValueOff;
    [self updateCamera];
}

#pragma mark Camera

- (void)updateCamera {
    if (!_model) return;
    MQLCameraState s;
    mql_camera_state(_camera, &s);
    [SCNTransaction begin];
    SCNTransaction.disableActions = YES;
    _cameraNode.position = SCNVector3Make(s.eye[0], s.eye[1], s.eye[2]);
    _cameraNode.orientation = SCNVector4Make(s.quaternion[0], s.quaternion[1], s.quaternion[2], s.quaternion[3]);
    _cameraNode.camera.orthographicScale = s.halfHeight;
    _cameraNode.camera.zNear = s.nearPlane;
    _cameraNode.camera.zFar = s.farPlane;
    // Edges lie exactly on the surfaces. Without perspective, moving them toward
    // the viewer changes nothing but their depth.
    double lift = MIN(s.radius * 0.004, s.halfHeight * 0.01);
    SCNVector3 front = _cameraNode.worldFront;
    _edges.position = _features.position = SCNVector3Make(-front.x * lift, -front.y * lift, -front.z * lift);
    // Elements that are small on screen would drown in their edges.
    double length = _model.view.edgeLength * self.bounds.size.height / 2 / s.halfHeight;
    _edges.opacity = MAX(0, MIN(1, (length - 3) / 9)) * 0.6;
    _edges.hidden = !_showsEdges || _edges.opacity == 0;
    _features.hidden = !_showsEdges;
    [SCNTransaction commit];
#ifdef MQL_DIAGNOSTICS
    [self recordDiagnostics];
#endif
}

- (void)beginRotationAt:(NSPoint)p {
    if (_model) mql_camera_begin_rotation(_camera, _model.handle, p.x, p.y);
}
- (void)rotateBy:(NSPoint)d {
    mql_camera_rotate(_camera, d.x, d.y);
    [self updateCamera];
}
- (void)moveBy:(NSPoint)d {
    mql_camera_pan(_camera, d.x, d.y);
    [self updateCamera];
}
- (void)zoomBy:(double)factor at:(NSPoint)p {
    mql_camera_zoom(_camera, factor, p.x, p.y);
    [self updateCamera];
}
- (void)rollBy:(double)radians {
    mql_camera_roll(_camera, radians);
    [self updateCamera];
}
- (void)fit {
    mql_camera_fit(_camera);
    [self updateCamera];
}

- (void)chooseTool:(id)sender { _tool = (MQLTool)_tools.selectedSegment; }
- (void)setTool:(MQLTool)tool {
    _tool = tool;
    _tools.selectedSegment = tool;
}
- (void)zoomIn:(id)sender { [self zoomBy:1.4 at:NSZeroPoint]; }
- (void)zoomOut:(id)sender { [self zoomBy:1 / 1.4 at:NSZeroPoint]; }
- (void)fitAction:(id)sender { [self fit]; }
- (void)chooseView:(NSPopUpButton *)sender {
    if (sender.indexOfSelectedItem < 1) return;
    mql_camera_set_standard_view(_camera, (MQLStandardView)(sender.indexOfSelectedItem - 1));
    [self updateCamera];
}

#pragma mark Appearance

- (void)updateLayoutForSize {
    NSSize size = self.bounds.size;
    mql_camera_set_viewport(_camera, size.width, size.height);
    [self updateVisibility];
    [self updateCamera];
}
// In a Finder column there is only room for the mesh.
- (void)updateVisibility {
    NSSize size = self.bounds.size;
    _tools.hidden = size.width < 480;
    _bar.hidden = !_model || size.width < 300 || size.height < 200;
    _info.hidden = _notes.hidden = size.height < 160;
    _legend.hidden = !_model || _legend.isEmpty || size.width < 420 || size.height < 300;
}
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    if (_camera) [self updateLayoutForSize];
}
- (void)updateBackground {
    BOOL dark = [[self.effectiveAppearance bestMatchFromAppearancesWithNames:@[ NSAppearanceNameAqua, NSAppearanceNameDarkAqua ]]
        isEqual:NSAppearanceNameDarkAqua];
    CGFloat gray = dark ? 0.30 : 0.95;  // dark edges must stay visible
    _sceneView.backgroundColor = [NSColor colorWithSRGBRed:gray green:gray blue:gray + 0.01 alpha:1];
}
- (void)viewDidChangeEffectiveAppearance {
    [super viewDidChangeEffectiveAppearance];
    [self updateBackground];
}
- (BOOL)mouseDownCanMoveWindow { return NO; }

#pragma mark Tests

- (NSView *)eventView { return _eventView; }
- (NSDictionary *)cameraState {
    MQLCameraState s;
    mql_camera_state(_camera, &s);
    return @{
        @"qx" : @(s.quaternion[0]), @"qy" : @(s.quaternion[1]), @"qz" : @(s.quaternion[2]), @"qw" : @(s.quaternion[3]),
        @"x" : @(s.eye[0]), @"y" : @(s.eye[1]), @"z" : @(s.eye[2]), @"halfHeight" : @(s.halfHeight), @"magnification" : @(s.magnification)
    };
}
- (NSImage *)snapshot { return [_sceneView snapshot]; }
- (NSBitmapImageRep *)pictureWithScale:(CGFloat)scale {
    NSSize size = self.bounds.size;
    NSBitmapImageRep * (^bitmap)(NSSize) = ^(NSSize s) {
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:(NSInteger)(s.width * scale)
                                                                        pixelsHigh:(NSInteger)(s.height * scale) bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
                                                                          isPlanar:NO colorSpaceName:NSCalibratedRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        rep = [rep bitmapImageRepByRetaggingWithColorSpace:NSColorSpace.sRGBColorSpace];
        rep.size = s;
        return rep;
    };
    [self layoutSubtreeIfNeeded];
    SCNRenderer *renderer = [SCNRenderer rendererWithDevice:_sceneView.device options:nil];
    renderer.scene = _sceneView.scene;
    renderer.pointOfView = _cameraNode;
    NSImage *scene = [renderer snapshotAtTime:0 withSize:NSMakeSize(size.width * scale, size.height * scale) antialiasingMode:SCNAntialiasingModeMultisampling4X];
    NSBitmapImageRep *result = bitmap(size);
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:result];
    [_sceneView.backgroundColor setFill];
    NSRectFill(self.bounds);
    [scene drawInRect:self.bounds];
    for (NSView *v in @[ _info, _notes, _legend ]) {
        if (v.hidden || NSIsEmptyRect(v.bounds)) continue;
        NSBitmapImageRep *part = bitmap(v.bounds.size);
        [v cacheDisplayInRect:v.bounds toBitmapImageRep:part];
        [part drawInRect:v.frame fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1 respectFlipped:YES hints:nil];
    }
    [NSGraphicsContext restoreGraphicsState];
    return result;
}

#ifdef MQL_DIAGNOSTICS
// Only in test builds: writes what the extension shows to the system log, which
// tests/verify_quicklook.py reads.
- (void)recordDiagnostics {
    [NSObject cancelPreviousPerformRequestsWithTarget:self selector:@selector(writeDiagnostics) object:nil];
    [self performSelector:@selector(writeDiagnostics) withObject:nil afterDelay:0.15];
}
#ifdef MQL_SELF_TEST
// Quick Look forwards no synthetic events to an extension, so the test build
// sends them itself, through its real window and the normal search for the view.
- (void)testEvents {
    static os_log_t log = os_log_create("io.github.furkansariboga.MeshQuickLook", "diagnostics");
    NSWindow *window = self.window;
    NSPoint center = [self convertPoint:NSMakePoint(NSMidX(self.bounds), NSMidY(self.bounds)) toView:nil];
    void (^mouse)(NSEventType, int, NSEventModifierFlags) = ^(NSEventType type, int i, NSEventModifierFlags flags) {
        [window sendEvent:[NSEvent mouseEventWithType:type location:NSMakePoint(center.x + i * 12, center.y + i * 5) modifierFlags:flags
                                            timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
                                              context:nil eventNumber:i clickCount:1 pressure:1]];
    };
    void (^drag)(NSEventType, NSEventType, NSEventType, NSEventModifierFlags) = ^(NSEventType down, NSEventType move, NSEventType up, NSEventModifierFlags flags) {
        mouse(down, 0, flags);
        for (int i = 1; i <= 8; ++i) mouse(move, i, flags);
        mouse(up, 8, flags);
    };
    void (^scroll)(bool, int, int) = ^(bool trackpad, int dx, int dy) {
        for (int i = 0; i < 4; ++i) {
            CGEventRef e = CGEventCreateScrollWheelEvent(nullptr, trackpad ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine, 2, dy, dx);
            if (trackpad) {
                CGEventSetIntegerValueField(e, kCGScrollWheelEventIsContinuous, 1);
                CGEventSetIntegerValueField(e, kCGScrollWheelEventScrollPhase, i == 0 ? 1 : i == 3 ? 4 : 2);
            }
            [[window.contentView hitTest:[window.contentView.superview convertPoint:center fromView:nil]] scrollWheel:[NSEvent eventWithCGEvent:e]];
            CFRelease(e);
        }
    };
    NSArray *steps = @[
        @[ @"rotated by a drag", ^{ drag(NSEventTypeLeftMouseDown, NSEventTypeLeftMouseDragged, NSEventTypeLeftMouseUp, 0); } ],
        @[ @"moved by a right-drag", ^{ drag(NSEventTypeRightMouseDown, NSEventTypeRightMouseDragged, NSEventTypeRightMouseUp, 0); } ],
        @[ @"moved by a shift-drag", ^{ drag(NSEventTypeLeftMouseDown, NSEventTypeLeftMouseDragged, NSEventTypeLeftMouseUp, NSEventModifierFlagShift); } ],
        @[ @"zoomed by a wheel", ^{ scroll(false, 0, 2); } ],
        @[ @"moved by two fingers", ^{ scroll(true, -15, 10); } ]
    ];
    for (NSUInteger i = 0; i < steps.count; ++i)
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(i * 0.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            os_log(log, "expect %{public}@", steps[i][0]);
            ((void (^)(void))steps[i][1])();
        });
}
#endif
- (void)writeTimedDiagnostics { [self writeDiagnostics]; }
- (void)writeDiagnostics {
    static int count = 0;
    ++count;
    static os_log_t log = os_log_create("io.github.furkansariboga.MeshQuickLook", "diagnostics");
    NSData *state = [NSJSONSerialization dataWithJSONObject:self.cameraState options:0 error:nil];
    os_log(log, "state %d %{public}@", count, [[NSString alloc] initWithData:state encoding:NSUTF8StringEncoding]);
    NSImage *full = [self snapshot];
    NSBitmapImageRep *small = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:600 pixelsHigh:450 bitsPerSample:8 samplesPerPixel:4
                                                                        hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:small];
    [full drawInRect:NSMakeRect(0, 0, 600, 450)];
    [NSGraphicsContext restoreGraphicsState];
    NSString *text = [[small representationUsingType:NSBitmapImageFileTypeJPEG properties:@{NSImageCompressionFactor : @0.6}] base64EncodedStringWithOptions:0];
    for (NSUInteger i = 0; i * 800 < text.length; ++i)
        os_log(log, "image %d %lu %{public}@", count, (unsigned long)i, [text substringWithRange:NSMakeRange(i * 800, MIN(800ul, text.length - i * 800))]);
}
#endif

@end
