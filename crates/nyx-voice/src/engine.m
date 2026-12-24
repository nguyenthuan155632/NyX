// The calls to AVAudioEngine that can raise an exception, which is most of
// them: it raises when the input device changes under its hands, for example
// "format.sampleRate == hwFormat.sampleRate". An exception must not get into
// Rust, where it ends the app, so each of these catches what is raised.
//
// Those that return text return NULL when all went well; free() the text.
// Memory is managed by hand here (no ARC).

#import <AVFoundation/AVFoundation.h>
#include <stdlib.h>
#include <string.h>

static char *text_of(NSString *text) {
    const char *bytes = text.UTF8String;
    return strdup(bytes ? bytes : "unknown error");
}

static char *text_of_exception(NSException *e) {
    return text_of([NSString stringWithFormat:@"%@: %@", e.name, e.reason]);
}

// Makes an engine and tells the format of its input. The caller owns the
// engine, and gives it back with nyx_voice_engine_stop.
char *nyx_voice_engine_new(AVAudioEngine **made, double *rate, uint32_t *channels, size_t *kind) {
    @autoreleasepool {
        AVAudioEngine *engine = nil;
        @try {
            engine = [[AVAudioEngine alloc] init];
            AVAudioFormat *format = [engine.inputNode outputFormatForBus:0];
            *rate = format.sampleRate;
            *channels = format.channelCount;
            *kind = format.commonFormat;
            *made = engine;
            return NULL;
        } @catch (NSException *e) {
            [engine release];
            return text_of_exception(e);
        } @catch (...) {
            [engine release];
            return strdup("unknown exception");
        }
    }
}

// Hands the sound of the engine's input to `tap`, and starts it. No format is
// given for the tap: it takes the one the input has at that moment, which
// leaves less time for the two to differ.
char *nyx_voice_engine_start(AVAudioEngine *engine, uint32_t frames, AVAudioNodeTapBlock tap) {
    @autoreleasepool {
        @try {
            [engine.inputNode installTapOnBus:0 bufferSize:frames format:nil block:tap];
            [engine prepare];
            NSError *error = nil;
            if ([engine startAndReturnError:&error]) {
                return NULL;
            }
            return text_of([NSString stringWithFormat:@"%@ (%@ %ld)", error.localizedDescription,
                                                      error.domain, (long)error.code]);
        } @catch (NSException *e) {
            return text_of_exception(e);
        } @catch (...) {
            return strdup("unknown exception");
        }
    }
}

// Stops the engine and lets it go. The steps are apart, so that the engine
// stops even when the tap cannot be removed. There is nothing to do about an
// exception here: the engine is of no more use anyway.
void nyx_voice_engine_stop(AVAudioEngine *engine) {
    @autoreleasepool {
        @try {
            [engine.inputNode removeTapOnBus:0];
        } @catch (...) {
        }
        @try {
            [engine stop];
        } @catch (...) {
        }
        @try {
            [engine release];
        } @catch (...) {
        }
    }
}
