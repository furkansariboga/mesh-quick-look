// Asks the system for thumbnails, as Finder does, and saves them:
// thumbnail-host <directory for pictures> <size> <file>...
#import <Cocoa/Cocoa.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 4) return 64;
        int failures = 0;
        for (int i = 3; i < argc; ++i) {
            NSURL *url = [NSURL fileURLWithPath:@(argv[i])];
            CGFloat size = atof(argv[2]);
            QLThumbnailGenerationRequest *request =
                [[QLThumbnailGenerationRequest alloc] initWithFileAtURL:url size:CGSizeMake(size, size) scale:2
                                                    representationTypes:QLThumbnailGenerationRequestRepresentationTypeThumbnail];
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            NSDate *start = [NSDate date];
            __block BOOL ok = NO;
            [QLThumbnailGenerator.sharedGenerator
                generateBestRepresentationForRequest:request
                                   completionHandler:^(QLThumbnailRepresentation *t, NSError *error) {
                                       if (t) {
                                           NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:t.CGImage];
                                           NSString *name = [NSString stringWithFormat:@"%s/%@.png", argv[1], url.lastPathComponent];
                                           ok = [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:name atomically:YES];
                                           printf("%s: %ld x %ld", argv[i], (long)rep.pixelsWide, (long)rep.pixelsHigh);
                                       } else {
                                           printf("%s: no thumbnail (%s)", argv[i], error.localizedDescription.UTF8String);
                                       }
                                       dispatch_semaphore_signal(done);
                                   }];
            if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 40 * NSEC_PER_SEC))) printf("%s: no answer", argv[i]);
            printf(", %.1f s\n", -start.timeIntervalSinceNow);
            fflush(stdout);
            failures += !ok;
        }
        return failures != 0;
    }
}
