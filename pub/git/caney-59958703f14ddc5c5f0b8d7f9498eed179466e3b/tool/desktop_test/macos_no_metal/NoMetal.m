// A Metal device that draws nothing, for running the desktop test app (tool/desktop_test/app) on a Mac whose graphics have no
// Metal (a virtual machine's display adapter), where Flutter's engine stops at start ("Could not acquire Metal device").
// Loaded into the test app alone, never into anything else:
//
//   clang -dynamiclib -fno-objc-arc -framework Foundation -framework Metal -framework IOSurface -o libNoMetal.dylib NoMetal.m
//   DYLD_INSERT_LIBRARIES=$PWD/libNoMetal.dylib caney_desktop_test.app/Contents/MacOS/caney_desktop_test
//
// (check_macos.sh and restart_macos.sh do this, through standin.sh, when the Mac has no Metal device.) The app must be unsigned
// or signed without the hardened runtime, and the variable must be set by whatever starts the app's executable itself: macOS
// drops it from a protected program such as /bin/sh that it is given to, and so from what that one starts.
//
// MTLCreateSystemDefaultDevice and MTLCopyAllDevices are interposed and answer a stand-in device. Every object it gives takes
// every message of the Metal protocols: a method is answered from the protocol's own description, an object of a Metal protocol
// with another stand-in, a number with zero or a sensible limit, a structure with zeros. A buffer has real memory, a texture
// keeps the size and format it was made with, a command buffer calls its handlers when it is committed, and pipelines made
// with a completion handler are handed to it. Frames run through and nothing is drawn: Dart, layout, hit tests, windows,
// focus, channels and plug-ins are the real ones; pixels, and any picture read back from the engine, are not.
//
// NO_METAL_LOG=1 prints each selector answered without a description, once, every Objective-C exception, and a crash's stack.

#import <Foundation/Foundation.h>
#import <execinfo.h>
#import <signal.h>
#import <Metal/Metal.h>
#import <objc/objc-exception.h>
#import <objc/runtime.h>
#import <os/lock.h>
#import <stdatomic.h>

extern const char *_protocol_getMethodTypeEncoding(Protocol *, SEL, BOOL, BOOL);

#pragma mark - Method descriptions from the Metal protocols

// What a selector of a protocol returns and takes: the plain encoding (for NSMethodSignature) and, for an object, the class or
// protocol named by the extended encoding ("<MTLTexture>", "NSArray"), or nil.
@interface NMTypes : NSObject
@property(nonatomic, copy) NSString *plain;
@property(nonatomic, copy) NSString *returns;
@end
@implementation NMTypes
- (void)dealloc {
  [_plain release];
  [_returns release];
  [super dealloc];
}
@end

static Protocol **gProtocols;
static unsigned gProtocolCount;
static NSMutableDictionary<NSString *, NMTypes *> *gTypes;
static NSMutableSet<NSString *> *gLogged;
static os_unfair_lock gLock = OS_UNFAIR_LOCK_INIT;
static BOOL gLog;

static void NMCollectProtocols(void) {
  unsigned count = 0;
  Protocol *__unsafe_unretained *all = objc_copyProtocolList(&count);
  gProtocols = calloc(count, sizeof(Protocol *));
  for (unsigned i = 0; i < count; i++) {
    if (strncmp(protocol_getName(all[i]), "MTL", 3) == 0) gProtocols[gProtocolCount++] = all[i];
  }
  free(all);
  gTypes = [[NSMutableDictionary alloc] init];
  gLogged = [[NSMutableSet alloc] init];
  gLog = getenv("NO_METAL_LOG") != NULL;
}

static NSString *NMReturnName(const char *extended) {
  if (extended == NULL || extended[0] != '@' || extended[1] != '"') return nil;
  const char *end = strchr(extended + 2, '"');
  if (end == NULL) return nil;
  return [[[NSString alloc] initWithBytes:extended + 2 length:end - extended - 2 encoding:NSUTF8StringEncoding] autorelease];
}

static NMTypes *NMLookIn(Protocol *protocol, SEL sel) {
  for (int required = 1; required >= 0; required--) {
    struct objc_method_description description = protocol_getMethodDescription(protocol, sel, required, YES);
    if (description.types == NULL) continue;
    NMTypes *types = [[[NMTypes alloc] init] autorelease];
    types.plain = @(description.types);
    types.returns = NMReturnName(_protocol_getMethodTypeEncoding(protocol, sel, required, YES));
    return types;
  }
  return nil;
}

// The description of [sel], looked up first in [primary] (the protocol the object stands in for), then in every Metal protocol.
static NMTypes *NMTypesFor(NSString *primary, SEL sel) {
  NSString *key = [NSString stringWithFormat:@"%@ %s", primary ?: @"", sel_getName(sel)];
  os_unfair_lock_lock(&gLock);
  NMTypes *found = [[gTypes objectForKey:key] retain];
  os_unfair_lock_unlock(&gLock);
  if (found != nil) return [found autorelease];
  Protocol *own = primary != nil ? objc_getProtocol(primary.UTF8String) : NULL;
  if (own != NULL) found = NMLookIn(own, sel);
  for (unsigned i = 0; found == nil && i < gProtocolCount; i++) found = NMLookIn(gProtocols[i], sel);
  if (found == nil) {
    // Not described anywhere (a private call of Metal's own): answered as an object, nil.
    NSUInteger arguments = 0;
    for (const char *c = sel_getName(sel); *c; c++) arguments += *c == ':';
    NSMutableString *plain = [NSMutableString stringWithString:@"@@:"];
    for (NSUInteger i = 0; i < arguments; i++) [plain appendString:@"@"];
    found = [[[NMTypes alloc] init] autorelease];
    found.plain = plain;
    os_unfair_lock_lock(&gLock);
    BOOL first = ![gLogged containsObject:key];
    [gLogged addObject:key];
    os_unfair_lock_unlock(&gLock);
    if (first && gLog) fprintf(stderr, "NoMetal: no description of %s\n", key.UTF8String);
  }
  os_unfair_lock_lock(&gLock);
  [gTypes setObject:found forKey:key];
  os_unfair_lock_unlock(&gLock);
  return found;
}

static BOOL NMReturnsRetained(SEL sel) {
  const char *name = sel_getName(sel);
  return strncmp(name, "new", 3) == 0 || strncmp(name, "copy", 4) == 0 || strncmp(name, "mutableCopy", 11) == 0;
}

#pragma mark - The stand-ins

@class NMDevice;
static NMDevice *gDevice;

@interface NMObject : NSObject
- (instancetype)initWithProtocol:(NSString *)protocol;
@property(nonatomic, copy) NSString *protocolName;
@property(nonatomic, copy) NSString *label;
@end

static id NMStandIn(NSString *protocol);

@implementation NMObject

- (instancetype)initWithProtocol:(NSString *)protocol {
  self = [super init];
  _protocolName = [protocol copy];
  return self;
}

- (void)dealloc {
  [_protocolName release];
  [_label release];
  [super dealloc];
}

- (id<MTLDevice>)device {
  return (id<MTLDevice>)gDevice;
}

- (NSUInteger)maxTotalThreadsPerThreadgroup {
  return 1024;
}

- (NSUInteger)threadExecutionWidth {
  return 32;
}

- (BOOL)conformsToProtocol:(Protocol *)protocol {
  return strncmp(protocol_getName(protocol), "MTL", 3) == 0 || [super conformsToProtocol:protocol];
}

- (BOOL)respondsToSelector:(SEL)sel {
  if ([super respondsToSelector:sel]) return YES;
  for (unsigned i = 0; i < gProtocolCount; i++) {
    if (NMLookIn(gProtocols[i], sel) != nil) return YES;
  }
  return NO;
}

- (NSMethodSignature *)methodSignatureForSelector:(SEL)sel {
  NSMethodSignature *own = [super methodSignatureForSelector:sel];
  if (own != nil) return own;
  return [NSMethodSignature signatureWithObjCTypes:NMTypesFor(self.protocolName, sel).plain.UTF8String];
}

- (void)forwardInvocation:(NSInvocation *)invocation {
  NMTypes *types = NMTypesFor(self.protocolName, invocation.selector);
  NSMethodSignature *signature = invocation.methodSignature;
  const char *type = signature.methodReturnType;
  while (*type == 'r' || *type == 'n' || *type == 'N' || *type == 'o' || *type == 'O' || *type == 'R' || *type == 'V') type++;
  if (*type == 'v') return;
  if (*type == '@' && types.returns != nil) {
    id value = nil;
    NSString *name = types.returns;
    if ([name hasPrefix:@"<MTL"]) {
      NSRange end = [name rangeOfString:@">"];
      value = NMStandIn([name substringWithRange:NSMakeRange(1, end.location - 1)]);
    } else if ([name isEqualToString:@"NSArray"]) {
      value = [[NSArray alloc] init];
    } else if ([name isEqualToString:@"NSDictionary"]) {
      value = [[NSDictionary alloc] init];
    }
    // Owned by the caller for new... and copy..., else given back autoreleased.
    if (value != nil && !NMReturnsRetained(invocation.selector)) [value autorelease];
    [invocation setReturnValue:&value];
    return;
  }
  NSUInteger length = signature.methodReturnLength;
  void *zero = calloc(1, MAX(length, 16));
  [invocation setReturnValue:zero];
  free(zero);
}

@end

#pragma mark Buffer

@interface NMBuffer : NMObject {
 @public
  void *_contents;
  NSUInteger _length;
  MTLResourceOptions _options;
  void (^_deallocator)(void *, NSUInteger);
}
@end

@implementation NMBuffer
- (void)dealloc {
  if (_deallocator != nil) {
    _deallocator(_contents, _length);
    [_deallocator release];
  } else {
    free(_contents);
  }
  [super dealloc];
}
- (void *)contents {
  return _contents;
}
- (NSUInteger)length {
  return _length;
}
- (NSUInteger)allocatedSize {
  return _length;
}
- (uint64_t)gpuAddress {
  return (uint64_t)_contents;
}
- (MTLResourceOptions)resourceOptions {
  return _options;
}
- (MTLStorageMode)storageMode {
  return (MTLStorageMode)((_options & MTLResourceStorageModeMask) >> MTLResourceStorageModeShift);
}
- (MTLCPUCacheMode)cpuCacheMode {
  return (MTLCPUCacheMode)(_options & MTLResourceCPUCacheModeMask);
}
- (void)didModifyRange:(NSRange)range {
}
@end

static NMBuffer *NMNewBuffer(NSUInteger length, MTLResourceOptions options) {
  NMBuffer *buffer = [[NMBuffer alloc] initWithProtocol:@"MTLBuffer"];
  buffer->_contents = calloc(1, MAX(length, 1));
  buffer->_length = length;
  buffer->_options = options;
  return buffer;
}

#pragma mark Texture

@interface NMTexture : NMObject {
 @public
  MTLTextureDescriptor *_descriptor;
  IOSurfaceRef _surface;
  NSUInteger _plane;
}
@end

@implementation NMTexture
- (void)dealloc {
  [_descriptor release];
  if (_surface != NULL) CFRelease(_surface);
  [super dealloc];
}
- (NSUInteger)width {
  return _descriptor.width;
}
- (NSUInteger)height {
  return _descriptor.height;
}
- (NSUInteger)depth {
  return _descriptor.depth;
}
- (MTLPixelFormat)pixelFormat {
  return _descriptor.pixelFormat;
}
- (MTLTextureType)textureType {
  return _descriptor.textureType;
}
- (NSUInteger)mipmapLevelCount {
  return _descriptor.mipmapLevelCount;
}
- (NSUInteger)sampleCount {
  return _descriptor.sampleCount;
}
- (NSUInteger)arrayLength {
  return _descriptor.arrayLength;
}
- (MTLTextureUsage)usage {
  return _descriptor.usage;
}
- (MTLStorageMode)storageMode {
  return _descriptor.storageMode;
}
- (MTLCPUCacheMode)cpuCacheMode {
  return _descriptor.cpuCacheMode;
}
- (MTLResourceOptions)resourceOptions {
  return _descriptor.resourceOptions;
}
- (BOOL)allowGPUOptimizedContents {
  return _descriptor.allowGPUOptimizedContents;
}
- (IOSurfaceRef)iosurface {
  return _surface;
}
- (NSUInteger)iosurfacePlane {
  return _plane;
}
- (id<MTLTexture>)newTextureViewWithPixelFormat:(MTLPixelFormat)format {
  NMTexture *view = [[NMTexture alloc] initWithProtocol:@"MTLTexture"];
  view->_descriptor = [_descriptor copy];
  view->_descriptor.pixelFormat = format;
  return (id<MTLTexture>)view;
}
@end

static NMTexture *NMNewTexture(MTLTextureDescriptor *descriptor, IOSurfaceRef surface, NSUInteger plane) {
  NMTexture *texture = [[NMTexture alloc] initWithProtocol:@"MTLTexture"];
  texture->_descriptor = [descriptor copy];
  if (surface != NULL) texture->_surface = (IOSurfaceRef)CFRetain(surface);
  texture->_plane = plane;
  return texture;
}

#pragma mark Command buffer and queue

static dispatch_queue_t NMHandlerQueue(void) {
  static dispatch_queue_t queue;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    queue = dispatch_queue_create("no-metal.handlers", DISPATCH_QUEUE_SERIAL);
  });
  return queue;
}

@interface NMCommandBuffer : NMObject {
 @public
  id _queue;
  NSMutableArray *_scheduled;
  NSMutableArray *_completed;
  _Atomic(NSInteger) _status;
  dispatch_semaphore_t _done;
}
@end

@implementation NMCommandBuffer
- (instancetype)initWithQueue:(id)queue {
  self = [super initWithProtocol:@"MTLCommandBuffer"];
  _queue = [queue retain];
  _scheduled = [[NSMutableArray alloc] init];
  _completed = [[NSMutableArray alloc] init];
  _status = MTLCommandBufferStatusNotEnqueued;
  _done = dispatch_semaphore_create(0);
  return self;
}
- (void)dealloc {
  [_queue release];
  [_scheduled release];
  [_completed release];
  dispatch_release(_done);
  [super dealloc];
}
- (id<MTLCommandQueue>)commandQueue {
  return _queue;
}
- (MTLCommandBufferStatus)status {
  return (MTLCommandBufferStatus)_status;
}
- (NSError *)error {
  return nil;
}
- (BOOL)retainedReferences {
  return YES;
}
- (void)addScheduledHandler:(MTLCommandBufferHandler)block {
  @synchronized(self) {
    [_scheduled addObject:[[block copy] autorelease]];
  }
}
- (void)addCompletedHandler:(MTLCommandBufferHandler)block {
  @synchronized(self) {
    [_completed addObject:[[block copy] autorelease]];
  }
}
- (void)enqueue {
  _status = MTLCommandBufferStatusEnqueued;
}
- (void)commit {
  _status = MTLCommandBufferStatusCommitted;
  [self retain];
  dispatch_async(NMHandlerQueue(), ^{
    NSArray *scheduled, *completed;
    @synchronized(self) {
      scheduled = [[_scheduled copy] autorelease];
    }
    _status = MTLCommandBufferStatusScheduled;
    for (MTLCommandBufferHandler handler in scheduled) handler((id<MTLCommandBuffer>)self);
    @synchronized(self) {
      completed = [[_completed copy] autorelease];
    }
    _status = MTLCommandBufferStatusCompleted;
    dispatch_semaphore_signal(_done);
    for (MTLCommandBufferHandler handler in completed) handler((id<MTLCommandBuffer>)self);
    [self release];
  });
}
- (void)waitUntilScheduled {
  if (_status == MTLCommandBufferStatusNotEnqueued || _status == MTLCommandBufferStatusEnqueued) return;
  while (_status < MTLCommandBufferStatusScheduled) usleep(100);
}
- (void)waitUntilCompleted {
  if (_status == MTLCommandBufferStatusNotEnqueued || _status == MTLCommandBufferStatusEnqueued) return;
  dispatch_semaphore_wait(_done, DISPATCH_TIME_FOREVER);
  dispatch_semaphore_signal(_done);
}
- (id<MTLRenderCommandEncoder>)renderCommandEncoderWithDescriptor:(MTLRenderPassDescriptor *)descriptor {
  return [NMStandIn(@"MTLRenderCommandEncoder") autorelease];
}
- (id<MTLBlitCommandEncoder>)blitCommandEncoder {
  return [NMStandIn(@"MTLBlitCommandEncoder") autorelease];
}
- (id<MTLComputeCommandEncoder>)computeCommandEncoder {
  return [NMStandIn(@"MTLComputeCommandEncoder") autorelease];
}
- (id<MTLComputeCommandEncoder>)computeCommandEncoderWithDispatchType:(MTLDispatchType)type {
  return [NMStandIn(@"MTLComputeCommandEncoder") autorelease];
}
@end

@interface NMQueue : NMObject
@end

@implementation NMQueue
- (id<MTLCommandBuffer>)commandBuffer {
  return (id<MTLCommandBuffer>)[[[NMCommandBuffer alloc] initWithQueue:self] autorelease];
}
- (id<MTLCommandBuffer>)commandBufferWithUnretainedReferences {
  return [self commandBuffer];
}
- (id<MTLCommandBuffer>)commandBufferWithDescriptor:(MTLCommandBufferDescriptor *)descriptor {
  return [self commandBuffer];
}
@end

#pragma mark Library and function

@interface NMFunction : NMObject {
 @public
  NSString *_name;
}
@end

@implementation NMFunction
- (void)dealloc {
  [_name release];
  [super dealloc];
}
- (NSString *)name {
  return _name;
}
// The stage the engine's shader names end in: ..._vertex_main, ..._fragment_main, else a kernel.
- (MTLFunctionType)functionType {
  if ([_name hasSuffix:@"_vertex_main"]) return MTLFunctionTypeVertex;
  if ([_name hasSuffix:@"_fragment_main"]) return MTLFunctionTypeFragment;
  return MTLFunctionTypeKernel;
}
@end

@interface NMLibrary : NMObject
@end

@implementation NMLibrary
- (id<MTLFunction>)newFunctionWithName:(NSString *)name {
  NMFunction *function = [[NMFunction alloc] initWithProtocol:@"MTLFunction"];
  function->_name = [name copy];
  return (id<MTLFunction>)function;
}
- (id<MTLFunction>)newFunctionWithName:(NSString *)name
                        constantValues:(MTLFunctionConstantValues *)values
                                 error:(NSError **)error {
  return [self newFunctionWithName:name];
}
- (void)newFunctionWithName:(NSString *)name
             constantValues:(MTLFunctionConstantValues *)values
          completionHandler:(void (^)(id<MTLFunction>, NSError *))handler {
  id<MTLFunction> function = [self newFunctionWithName:name];
  void (^copied)(id<MTLFunction>, NSError *) = [handler copy];
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
    copied(function, nil);
    [copied release];
    [function release];
  });
}
- (NSArray<NSString *> *)functionNames {
  return @[];
}
@end

#pragma mark Device

@interface NMDevice : NMObject
@end

@implementation NMDevice
- (id<MTLDevice>)device {
  return (id<MTLDevice>)self;
}
- (NSString *)name {
  return @"No Metal (stand-in)";
}
- (uint64_t)registryID {
  return 1;
}
- (BOOL)hasUnifiedMemory {
  return YES;
}
- (BOOL)isLowPower {
  return NO;
}
- (BOOL)isHeadless {
  return NO;
}
- (BOOL)isRemovable {
  return NO;
}
- (BOOL)supportsFamily:(MTLGPUFamily)family {
  return family == MTLGPUFamilyMac2 || family == MTLGPUFamilyCommon1 || family == MTLGPUFamilyCommon2 ||
         family == MTLGPUFamilyCommon3;
}
- (BOOL)supportsTextureSampleCount:(NSUInteger)count {
  return count == 1 || count == 2 || count == 4;
}
- (MTLSize)maxThreadsPerThreadgroup {
  return MTLSizeMake(1024, 1024, 1024);
}
- (NSUInteger)maxThreadgroupMemoryLength {
  return 32768;
}
- (NSUInteger)maxBufferLength {
  return 1u << 30;
}
- (uint64_t)recommendedMaxWorkingSetSize {
  return 4ull << 30;
}
- (NSUInteger)minimumLinearTextureAlignmentForPixelFormat:(MTLPixelFormat)format {
  return 256;
}
- (NSUInteger)minimumTextureBufferAlignmentForPixelFormat:(MTLPixelFormat)format {
  return 256;
}
- (id<MTLCommandQueue>)newCommandQueue {
  return (id<MTLCommandQueue>)[[NMQueue alloc] initWithProtocol:@"MTLCommandQueue"];
}
- (id<MTLCommandQueue>)newCommandQueueWithMaxCommandBufferCount:(NSUInteger)count {
  return [self newCommandQueue];
}
- (id<MTLBuffer>)newBufferWithLength:(NSUInteger)length options:(MTLResourceOptions)options {
  return (id<MTLBuffer>)NMNewBuffer(length, options);
}
- (id<MTLBuffer>)newBufferWithBytes:(const void *)bytes length:(NSUInteger)length options:(MTLResourceOptions)options {
  NMBuffer *buffer = NMNewBuffer(length, options);
  if (bytes != NULL) memcpy(buffer->_contents, bytes, length);
  return (id<MTLBuffer>)buffer;
}
- (id<MTLBuffer>)newBufferWithBytesNoCopy:(void *)pointer
                                   length:(NSUInteger)length
                                  options:(MTLResourceOptions)options
                              deallocator:(void (^)(void *, NSUInteger))deallocator {
  NMBuffer *buffer = [[NMBuffer alloc] initWithProtocol:@"MTLBuffer"];
  buffer->_contents = pointer;
  buffer->_length = length;
  buffer->_options = options;
  buffer->_deallocator = deallocator != nil ? [deallocator copy] : [^(void *p, NSUInteger n) {
  } copy];
  return (id<MTLBuffer>)buffer;
}
- (id<MTLTexture>)newTextureWithDescriptor:(MTLTextureDescriptor *)descriptor {
  return (id<MTLTexture>)NMNewTexture(descriptor, NULL, 0);
}
- (id<MTLTexture>)newTextureWithDescriptor:(MTLTextureDescriptor *)descriptor
                                 iosurface:(IOSurfaceRef)surface
                                     plane:(NSUInteger)plane {
  return (id<MTLTexture>)NMNewTexture(descriptor, surface, plane);
}
- (id<MTLLibrary>)newDefaultLibrary {
  return (id<MTLLibrary>)[[NMLibrary alloc] initWithProtocol:@"MTLLibrary"];
}
- (id<MTLLibrary>)newDefaultLibraryWithBundle:(NSBundle *)bundle error:(NSError **)error {
  return [self newDefaultLibrary];
}
- (id<MTLLibrary>)newLibraryWithFile:(NSString *)path error:(NSError **)error {
  return [self newDefaultLibrary];
}
- (id<MTLLibrary>)newLibraryWithURL:(NSURL *)url error:(NSError **)error {
  return [self newDefaultLibrary];
}
- (id<MTLLibrary>)newLibraryWithData:(dispatch_data_t)data error:(NSError **)error {
  return [self newDefaultLibrary];
}
- (id<MTLLibrary>)newLibraryWithSource:(NSString *)source
                               options:(MTLCompileOptions *)options
                                 error:(NSError **)error {
  return [self newDefaultLibrary];
}

// Hands a pipeline to a completion handler of (pipeline, error) or (pipeline, reflection, error): nil follows it either way.
static void NMHand(id object, void (^handler)(id, id, NSError *)) {
  void (^copied)(id, id, NSError *) = [handler copy];
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
    copied(object, nil, nil);
    [copied release];
    [object release];
  });
}

- (void)newRenderPipelineStateWithDescriptor:(MTLRenderPipelineDescriptor *)descriptor
                           completionHandler:(void (^)(id<MTLRenderPipelineState>, NSError *))handler {
  NMHand(NMStandIn(@"MTLRenderPipelineState"), (void (^)(id, id, NSError *))handler);
}
- (void)newRenderPipelineStateWithDescriptor:(MTLRenderPipelineDescriptor *)descriptor
                                     options:(MTLPipelineOption)options
                           completionHandler:(void (^)(id<MTLRenderPipelineState>, MTLRenderPipelineReflection *,
                                                       NSError *))handler {
  NMHand(NMStandIn(@"MTLRenderPipelineState"), (void (^)(id, id, NSError *))handler);
}
- (void)newComputePipelineStateWithFunction:(id<MTLFunction>)function
                          completionHandler:(void (^)(id<MTLComputePipelineState>, NSError *))handler {
  NMHand(NMStandIn(@"MTLComputePipelineState"), (void (^)(id, id, NSError *))handler);
}
- (void)newComputePipelineStateWithFunction:(id<MTLFunction>)function
                                    options:(MTLPipelineOption)options
                          completionHandler:(void (^)(id<MTLComputePipelineState>, MTLComputePipelineReflection *,
                                                      NSError *))handler {
  NMHand(NMStandIn(@"MTLComputePipelineState"), (void (^)(id, id, NSError *))handler);
}
- (void)newComputePipelineStateWithDescriptor:(MTLComputePipelineDescriptor *)descriptor
                                      options:(MTLPipelineOption)options
                            completionHandler:(void (^)(id<MTLComputePipelineState>, MTLComputePipelineReflection *,
                                                        NSError *))handler {
  NMHand(NMStandIn(@"MTLComputePipelineState"), (void (^)(id, id, NSError *))handler);
}
@end

// A new stand-in for [protocol], owned by the caller.
static id NMStandIn(NSString *protocol) {
  if ([protocol isEqualToString:@"MTLDevice"]) return [gDevice retain];
  if ([protocol isEqualToString:@"MTLCommandQueue"]) return [[NMQueue alloc] initWithProtocol:protocol];
  if ([protocol isEqualToString:@"MTLLibrary"]) return [[NMLibrary alloc] initWithProtocol:protocol];
  if ([protocol isEqualToString:@"MTLBuffer"]) return NMNewBuffer(16, 0);
  if ([protocol isEqualToString:@"MTLTexture"]) {
    return NMNewTexture([MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                                                           width:1
                                                                          height:1
                                                                       mipmapped:NO],
                        NULL, 0);
  }
  return [[NMObject alloc] initWithProtocol:protocol];
}

#pragma mark - The functions replaced

static id<MTLDevice> NMCreateSystemDefaultDevice(void) {
  return [(id<MTLDevice>)gDevice retain];
}

static NSArray<id<MTLDevice>> *NMCopyAllDevices(void) {
  return [[NSArray alloc] initWithObjects:gDevice, nil];
}

static objc_exception_preprocessor gPreviousPreprocessor;

// With NO_METAL_LOG, every Objective-C exception thrown is printed with where it came from: AppKit swallows one thrown on the
// main thread, through any Dart frames under it.
static id NMSeeException(id exception) {
  if ([exception isKindOfClass:[NSException class]]) {
    NSException *e = exception;
    fprintf(stderr, "NoMetal: exception %s: %s\n%s\n", e.name.UTF8String, e.reason.UTF8String,
            [[NSThread callStackSymbols] componentsJoinedByString:@"\n"].UTF8String);
  }
  return gPreviousPreprocessor != NULL ? gPreviousPreprocessor(exception) : exception;
}

// With NO_METAL_LOG, a crash prints the stack of the thread it happened on before the process ends as it would have: a crash
// report is not always written for an app started in another user's session.
static void NMSeeCrash(int signal) {
  void *frames[64];
  int count = backtrace(frames, 64);
  fprintf(stderr, "NoMetal: signal %d\n", signal);
  backtrace_symbols_fd(frames, count, 2);
  struct sigaction fallback = {.sa_handler = SIG_DFL};
  sigaction(signal, &fallback, NULL);
  raise(signal);
}

__attribute__((constructor)) static void NMStart(void) {
  NMCollectProtocols();
  if (gLog) {
    gPreviousPreprocessor = objc_setExceptionPreprocessor(NMSeeException);
    struct sigaction seen = {.sa_handler = NMSeeCrash};
    sigaction(SIGSEGV, &seen, NULL);
    sigaction(SIGBUS, &seen, NULL);
  }
  gDevice = [[NMDevice alloc] initWithProtocol:@"MTLDevice"];
  if (gLog) fprintf(stderr, "NoMetal: %u Metal protocols, stand-in device %p\n", gProtocolCount, (void *)gDevice);
}

typedef struct {
  const void *replacement;
  const void *replaced;
} NMInterpose;

__attribute__((used)) static const NMInterpose kInterpose[] __attribute__((section("__DATA,__interpose"))) = {
    {(const void *)NMCreateSystemDefaultDevice, (const void *)MTLCreateSystemDefaultDevice},
    {(const void *)NMCopyAllDevices, (const void *)MTLCopyAllDevices},
};
