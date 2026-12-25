#import <Cocoa/Cocoa.h>
#import <Quartz/Quartz.h>
#import <os/log.h>

#import "MQLViewerView.h"

// Named in Info.plist.
@interface PreviewViewController : NSViewController <QLPreviewingController>
@end

@implementation PreviewViewController {
    void (^_load)(void);  // until the file is loaded
    BOOL _cancelled;
}

- (void)loadView {
    self.view = [[MQLViewerView alloc] initWithFrame:NSMakeRect(0, 0, 900, 640)];
    self.preferredContentSize = NSMakeSize(900, 640);
}

- (void)preparePreviewOfFileAtURL:(NSURL *)url completionHandler:(void (^)(NSError *))handler {
    os_log_t log = os_log_create("io.github.furkansariboga.MeshQuickLook", "preview");
    os_log(log, "Preparing a preview (.%{public}@)", url.pathExtension.lowercaseString);
    // Quick Look shows nothing until the handler runs. Wait a moment, so that
    // small files appear at once, but then let the spinner be seen.
    __block void (^pending)(NSError *) = handler;
    void (^ready)(void) = ^{
        if (pending) pending(nil);
        pending = nil;
    };
    __weak PreviewViewController *weakSelf = self;
    _cancelled = NO;
    _load = ^{
        [(MQLViewerView *)weakSelf.view loadURL:url
                                     completion:^(NSError *error) {
                                         PreviewViewController *controller = weakSelf;
                                         if (controller) controller->_load = nil;
                                         // The view shows the message itself.
                                         if (error) os_log_error(log, "The file can't be shown: %{public}@", error.localizedDescription);
                                         else os_log(log, "Showing the model");
                                         ready();
                                     }];
    };
    _load();
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC * 4 / 10), dispatch_get_main_queue(), ready);
}

// Quick Look can show a view again that it hid while the file was loading.
- (void)viewWillAppear {
    [super viewWillAppear];
    if (_cancelled && _load) _load();
    _cancelled = NO;
}

- (void)viewDidDisappear {
    [super viewDidDisappear];
    _cancelled = YES;
    [(MQLViewerView *)self.view cancel];
}

@end
