// Bench only: a page counts as in sight though other windows cover it, so that
// WebKit runs its timers and draws its frames as it does for one you look at.
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>

@interface WKWebView (Sight)
- (void)_setWindowOcclusionDetectionEnabled:(BOOL)on;
@end

static IMP made;

static id make(id view, SEL how, CGRect frame, id with) {
    view = ((id(*)(id, SEL, CGRect, id))made)(view, how, frame, with);
    if ([view respondsToSelector:@selector(_setWindowOcclusionDetectionEnabled:)]) {
        [view _setWindowOcclusionDetectionEnabled:NO];
    }
    return view;
}

__attribute__((constructor)) static void start(void) {
    Method method = class_getInstanceMethod([WKWebView class], @selector(initWithFrame:configuration:));
    made = method_setImplementation(method, (IMP)make);
}
