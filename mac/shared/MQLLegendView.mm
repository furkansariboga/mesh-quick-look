#import "MQLLegendView.h"

#import "MQLScene.h"

#include <cmath>

static const CGFloat kWidth = 168, kMargin = 8, kScaleHeight = 150, kRow = 17;
static const NSUInteger kMostGroups = 12;

@implementation MQLLegendView {
    NSAttributedString *_title;
    NSArray<NSAttributedString *> *_labels;
    NSArray<NSColor *> *_colors;  // of the groups; nil: there is a scale
    CGImageRef _scale;
    CGFloat _titleHeight;
}

- (void)dealloc { CGImageRelease(_scale); }
- (BOOL)isFlipped { return YES; }
- (BOOL)isEmpty { return _labels.count == 0; }

static NSAttributedString *styled(NSString *text, BOOL bold) {
    NSMutableParagraphStyle *p = [[NSMutableParagraphStyle alloc] init];
    p.lineBreakMode = bold ? NSLineBreakByWordWrapping : NSLineBreakByTruncatingMiddle;
    NSFont *font = bold ? [NSFont boldSystemFontOfSize:11] : [NSFont monospacedDigitSystemFontOfSize:11 weight:NSFontWeightRegular];
    return [[NSAttributedString alloc] initWithString:text
                                           attributes:@{NSFontAttributeName : font, NSForegroundColorAttributeName : NSColor.labelColor, NSParagraphStyleAttributeName : p}];
}

- (void)showModel:(MQLLoadedModel *)model entry:(size_t)entry step:(size_t)step {
    NSMutableArray *labels = [NSMutableArray array], *colors = nil;
    MQLEntry e = [model entry:entry];
    NSString *title = model.entryLabels[entry];
    if (e.stepCount == 0) {
        colors = [NSMutableArray array];
        NSUInteger count = model.view.groupCount;
        [model enumerateGroups:^(NSString *name, NSColor *color, BOOL *stop) {
            if (labels.count == kMostGroups && count > kMostGroups + 1) {
                [labels addObject:styled([NSString stringWithFormat:@"and %lu more", (unsigned long)(count - kMostGroups)], NO)];
                *stop = YES;
                return;
            }
            [labels addObject:styled(name, NO)];
            [colors addObject:color];
        }];
        title = @"Groups";
    } else {
        MQLStep s = [model step:step ofEntry:entry];
        if (e.stepCount > 1) title = [title stringByAppendingFormat:@"\nStep %zu of %zu", step + 1, e.stepCount];
        if (s.hasTime && (e.stepCount > 1 || s.time != 0)) title = [title stringByAppendingFormat:@"%@t = %.6g", e.stepCount > 1 ? @", " : @"\n", s.time];
        if (!s.hasRange) [labels addObject:styled(@"no values", NO)];
        else if (s.smallest == s.largest) [labels addObject:styled([NSString stringWithFormat:@"%.6g everywhere", s.smallest], NO)];
        else {
            double lo = s.smallest, hi = s.largest;
            // Enough digits to tell the labels apart.
            int digits = (int)ceil(log10(MAX(fabs(lo), fabs(hi)) / (hi - lo))) + 3;
            digits = MAX(4, MIN(9, digits));
            for (int i = 0; i <= 4; ++i) {
                double v = hi + (lo - hi) * i / 4;
                if (fabs(v) < (hi - lo) * 1e-6) v = 0;
                [labels addObject:styled([NSString stringWithFormat:@"%.*g", digits, v], NO)];
            }
        }
    }
    if (labels.count == 0) title = @"";
    if (!_scale) _scale = MQLCopyScaleImage();
    _title = styled(title, YES);
    _labels = labels;
    _colors = colors;
    NSRect r = [_title boundingRectWithSize:NSMakeSize(kWidth - 2 * kMargin, 60) options:NSStringDrawingUsesLineFragmentOrigin context:nil];
    _titleHeight = MIN(60, ceil(r.size.height));
    [self invalidateIntrinsicContentSize];
    self.needsDisplay = YES;
    self.accessibilityLabel = title;
}

- (BOOL)hasScale { return !_colors && _labels.count > 1; }
- (NSSize)intrinsicContentSize {
    CGFloat body = [self hasScale] ? kScaleHeight + kRow : kRow * (CGFloat)_labels.count;
    return NSMakeSize(kWidth, _titleHeight + body + 2 * kMargin + 4);
}

- (void)drawRect:(NSRect)dirty {
    if (self.isEmpty) return;
    [[NSColor.windowBackgroundColor colorWithAlphaComponent:0.75] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:7 yRadius:7] fill];
    CGFloat width = self.bounds.size.width - 2 * kMargin, top = kMargin;
    [_title drawWithRect:NSMakeRect(kMargin, top, width, _titleHeight)
                 options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingTruncatesLastVisibleLine
                 context:nil];
    top += _titleHeight + 4;
    if ([self hasScale]) {
        NSRect bar = NSMakeRect(kMargin, top + kRow / 2, 16, kScaleHeight);
        CGContextRef c = NSGraphicsContext.currentContext.CGContext;
        CGContextSaveGState(c);
        // The picture goes from left to right. Turned, it goes from the bottom up.
        CGContextTranslateCTM(c, NSMinX(bar), NSMaxY(bar));
        CGContextRotateCTM(c, -M_PI_2);
        CGContextDrawImage(c, CGRectMake(0, 0, bar.size.height, bar.size.width), _scale);
        CGContextRestoreGState(c);
        for (NSUInteger i = 0; i < _labels.count; ++i) {
            CGFloat y = NSMinY(bar) + kScaleHeight * (CGFloat)i / (CGFloat)(_labels.count - 1);
            [NSColor.secondaryLabelColor setFill];
            NSRectFill(NSMakeRect(NSMaxX(bar) + 2, MIN(y, NSMaxY(bar) - 1), 4, 1));
            [_labels[i] drawInRect:NSMakeRect(NSMaxX(bar) + 10, y - 7, width - 26, 15)];
        }
        return;
    }
    for (NSUInteger i = 0; i < _labels.count; ++i) {
        CGFloat y = top + kRow * (CGFloat)i;
        if (i < _colors.count) {
            [_colors[i] setFill];
            [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(kMargin, y + 2, 11, 11) xRadius:2 yRadius:2] fill];
        }
        CGFloat left = _colors ? 17 : 0;
        [_labels[i] drawInRect:NSMakeRect(kMargin + left, y, width - left, 15)];
    }
}

@end
