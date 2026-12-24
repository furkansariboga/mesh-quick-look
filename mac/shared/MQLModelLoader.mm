#import "MQLModelLoader.h"

#import <CoreGraphics/CoreGraphics.h>

static bool isCancelled(void *context) {
    return ((__bridge BOOL (^)(void))context)();
}

@implementation MQLLoadedModel {
    MQLModel *_model;
}

+ (instancetype)modelWithContentsOfURL:(NSURL *)url cancelled:(BOOL (^)(void))cancelled error:(NSError **)error {
    char message[512] = "";
    MQLModel *model = nullptr;
    BOOL scoped = [url startAccessingSecurityScopedResource];
    MQLStatus status = mql_model_load(url.fileSystemRepresentation, cancelled ? isCancelled : nullptr,
                                      (__bridge void *)cancelled, &model, message, sizeof message);
    if (scoped) [url stopAccessingSecurityScopedResource];
    if (status != MQLLoaded) {
        if (error) {
            NSString *text = @(message) ?: @"The file can't be read.";
            *error = status == MQLCancelledByCaller
                         ? [NSError errorWithDomain:NSCocoaErrorDomain code:NSUserCancelledError userInfo:nil]
                         : [NSError errorWithDomain:NSCocoaErrorDomain
                                               code:NSFileReadCorruptFileError
                                           userInfo:@{NSLocalizedDescriptionKey : text}];
        }
        return nil;
    }
    MQLLoadedModel *result = [[self alloc] init];
    result->_model = model;
    mql_model_view(model, &result->_view);
    NSMutableArray *labels = [NSMutableArray array];
    for (size_t i = 0; i < result->_view.entryCount; ++i) [labels addObject:@([result entry:i].label) ?: @"?"];
    result->_entryLabels = labels;
    return result;
}

- (void)dealloc {
    mql_model_free(_model);
}

- (const MQLModel *)handle {
    return _model;
}

- (NSString *)sizeDescription {
    NSNumberFormatter *format = [[NSNumberFormatter alloc] init];
    format.numberStyle = NSNumberFormatterDecimalStyle;
    double largest = MAX(_view.size[0], MAX(_view.size[1], _view.size[2]));
    format.maximumFractionDigits = largest >= 1000 ? 1 : largest >= 10 ? 2 : 4;
    NSString *(^text)(double) = ^(double v) { return [format stringFromNumber:@(v)]; };
    NSString *size = [NSString stringWithFormat:@"%@ × %@ × %@", text(_view.size[0]), text(_view.size[1]), text(_view.size[2])];
    return size;
}

- (NSString *)countDescription {
    NSString * (^text)(uint64_t, NSString *) = ^(uint64_t count, NSString *name) {
        // Like the rest of the text. A local "2.688" would look like the numbers of the color scale.
        NSNumberFormatter *formatter = [[NSNumberFormatter alloc] init];
        formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US"];
        formatter.numberStyle = NSNumberFormatterDecimalStyle;
        NSString *number = [formatter stringFromNumber:@(count)];
        return [NSString stringWithFormat:@"%@ %@%@", number, name, count == 1 ? @"" : @"s"];
    };
    return [NSString stringWithFormat:@"%@  ·  %@  ·  %@", text(_view.nodeCount, @"node"), text(_view.elementCount, @"element"), @(_view.format) ?: @""];
}

- (NSString *)notes { return @(_view.notes) ?: @""; }

- (MQLEntry)entry:(size_t)entry {
    MQLEntry e = {"", 0, 0};
    mql_model_entry(_model, entry, &e);
    return e;
}
- (MQLStep)step:(size_t)step ofEntry:(size_t)entry {
    MQLStep s = {};
    mql_model_step(_model, entry, step, &s);
    return s;
}
- (void)enumerateGroups:(void (^)(NSString *, NSColor *, BOOL *))block {
    BOOL stop = NO;
    for (size_t i = 0; i < _view.groupCount && !stop; ++i) {
        MQLGroup g;
        if (!mql_model_group(_model, i, &g)) break;
        block(@(g.name) ?: @"", [NSColor colorWithSRGBRed:g.rgb[0] / 255.0 green:g.rgb[1] / 255.0 blue:g.rgb[2] / 255.0 alpha:1], &stop);
    }
}
- (NSData *)coordinatesForEntry:(size_t)entry step:(size_t)step {
    NSMutableData *data = [NSMutableData dataWithLength:_view.vertexCount * 8];
    mql_model_coordinates(_model, entry, step, (float *)data.mutableBytes, _view.vertexCount * 2);
    return data;
}

- (CGImageRef)newThumbnailWithWidth:(uint32_t)width height:(uint32_t)height {
    NSMutableData *pixels = [NSMutableData dataWithLength:(size_t)width * height * 4];
    if (!mql_model_thumbnail(_model, width, height, (uint8_t *)pixels.mutableBytes, pixels.length)) return nil;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)pixels);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGImageRef image = CGImageCreate(width, height, 8, 32, (size_t)width * 4, space,
                                     (CGBitmapInfo)kCGImageAlphaPremultipliedLast, provider, nullptr, true, kCGRenderingIntentDefault);
    CGColorSpaceRelease(space);
    CGDataProviderRelease(provider);
    return image;
}

@end
