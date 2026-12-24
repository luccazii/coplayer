#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

// This bridge runs inside Coplayer: capture permission belongs to the application,
// not a command-line helper. Rust calls it only from a blocking worker thread.
static void on_main(void (^block)(void)) {
    if ([NSThread isMainThread]) block();
    else dispatch_sync(dispatch_get_main_queue(), block);
}

static pid_t last_external_pid = 0;
static NSString *last_external_app_name = nil;
static BOOL workspace_observer_installed = NO;

static void record_running_app(NSRunningApplication *app) {
    if (!app || app.terminated || app.processIdentifier <= 0 || app.processIdentifier == getpid()) {
        return;
    }
    last_external_pid = app.processIdentifier;
    last_external_app_name = [app.localizedName copy];
}

static void ensure_workspace_observer(void) {
    on_main(^{
        if (workspace_observer_installed) return;
        workspace_observer_installed = YES;
        record_running_app(NSWorkspace.sharedWorkspace.frontmostApplication);
        [[NSWorkspace.sharedWorkspace notificationCenter]
            addObserverForName:NSWorkspaceDidActivateApplicationNotification
                        object:nil
                         queue:NSOperationQueue.mainQueue
                    usingBlock:^(NSNotification *note) {
            NSRunningApplication *activated = note.userInfo[NSWorkspaceApplicationKey];
            record_running_app(activated);
        }];
    });
}

static NSDictionary *resolve_frontmost_app(void) {
    ensure_workspace_observer();
    __block pid_t pid = 0;
    __block NSString *appName = nil;
    on_main(^{
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (front && !front.terminated && front.processIdentifier > 0 && front.processIdentifier != getpid()) {
            record_running_app(front);
        }
        if (last_external_pid > 0 && last_external_pid != getpid()) {
            NSRunningApplication *tracked = [NSRunningApplication runningApplicationWithProcessIdentifier:last_external_pid];
            if (tracked && !tracked.terminated) {
                pid = tracked.processIdentifier;
                appName = tracked.localizedName ?: last_external_app_name ?: @"Aplicativo";
            } else {
                last_external_pid = 0;
                last_external_app_name = nil;
            }
        }
    });
    if (pid <= 0) {
        return @{ @"pid": NSNull.null, @"appName": NSNull.null };
    }
    return @{ @"pid": @(pid), @"appName": appName ?: @"Aplicativo" };
}

static BOOL is_candidate_window(SCWindow *window) API_AVAILABLE(macos(14.0)) {
    SCRunningApplication *owner = window.owningApplication;
    return owner != nil &&
           owner.processID != getpid() &&
           window.onScreen &&
           window.windowLayer == 0 &&
           window.frame.size.width >= 80 &&
           window.frame.size.height >= 80;
}

static NSDictionary *window_dict(SCWindow *window) API_AVAILABLE(macos(14.0)) {
    SCRunningApplication *owner = window.owningApplication;
    return @{
        @"id": @(window.windowID),
        @"pid": @(owner.processID),
        @"title": window.title ?: @"Janela sem título",
        @"appName": owner.applicationName ?: @"Aplicativo",
        @"width": @(window.frame.size.width),
        @"height": @(window.frame.size.height)
    };
}

static BOOL is_victoria3_app_name(NSString *name) {
    if (!name.length) return NO;
    NSString *lower = [[name stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet] lowercaseString];
    return [lower isEqualToString:@"victoria 3"] ||
           [lower isEqualToString:@"victoria3"] ||
           [lower isEqualToString:@"victoria 3.app"] ||
           [lower hasPrefix:@"victoria 3 "] ||
           [lower hasPrefix:@"victoria3 "];
}

static NSDictionary *failure(NSString *message) {
    return @{ @"error": message };
}

static SCShareableContent *content(NSError **resultError) API_AVAILABLE(macos(14.0)) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block SCShareableContent *result = nil;
    __block NSError *error = nil;
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES
                                             onScreenWindowsOnly:YES
                                               completionHandler:^(SCShareableContent *value, NSError *cause) {
        result = value;
        error = cause;
        dispatch_semaphore_signal(done);
    }];
    if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC))) {
        *resultError = [NSError errorWithDomain:@"Coplayer" code:1 userInfo:@{NSLocalizedDescriptionKey: @"A listagem de janelas excedeu 15 segundos. Tente novamente."}];
        return nil;
    }
    *resultError = error;
    return result;
}

static NSDictionary *perform(NSDictionary *request) {
    NSString *action = request[@"action"];
    if ([action isEqualToString:@"status"] || [action isEqualToString:@"permission"]) {
        BOOL supported = NO;
        if (@available(macOS 14.0, *)) supported = YES;
        BOOL granted = CGPreflightScreenCaptureAccess();
        if ([action isEqualToString:@"permission"] && !granted) {
            on_main(^{ CGRequestScreenCaptureAccess(); });
            granted = CGPreflightScreenCaptureAccess();
        }
        return @{ @"supported": @(supported), @"permissionGranted": @(granted) };
    }
    if ([action isEqualToString:@"screen"]) {
        __block BOOL hasCenter = NO;
        __block CGFloat centerX = 0;
        __block CGFloat centerY = 0;
        if (@available(macOS 14.0, *)) {
            NSNumber *windowId = request[@"windowId"];
            NSNumber *pid = request[@"pid"];
            if ([windowId isKindOfClass:NSNumber.class] && [pid isKindOfClass:NSNumber.class] && CGPreflightScreenCaptureAccess()) {
                NSError *screenError = nil;
                SCShareableContent *available = content(&screenError);
                for (SCWindow *window in available.windows) {
                    if (window.windowID == windowId.unsignedIntValue &&
                        window.owningApplication.processID == pid.intValue &&
                        window.owningApplication.processID != getpid()) {
                        centerX = CGRectGetMidX(window.frame);
                        centerY = CGRectGetMidY(window.frame);
                        hasCenter = YES;
                        break;
                    }
                }
            }
        }
        __block NSDictionary *bounds = nil;
        on_main(^{
            NSArray<NSScreen *> *screens = NSScreen.screens;
            NSScreen *primary = screens.firstObject;
            CGFloat primaryHeight = primary ? primary.frame.size.height : 900.0;
            NSScreen *target = nil;
            if (hasCenter && primary) {
                NSPoint appkitPoint = NSMakePoint(centerX, primaryHeight - centerY);
                for (NSScreen *screen in screens) {
                    if (NSPointInRect(appkitPoint, screen.frame)) {
                        target = screen;
                        break;
                    }
                }
            }
            if (!target) target = NSScreen.mainScreen ?: primary;
            if (target) {
                NSRect vf = target.visibleFrame;
                bounds = @{
                    @"x": @(vf.origin.x),
                    @"y": @(primaryHeight - (vf.origin.y + vf.size.height)),
                    @"width": @(vf.size.width),
                    @"height": @(vf.size.height)
                };
            }
        });
        return bounds ?: failure(@"Não foi possível obter a área visível da tela.");
    }
    if ([action isEqualToString:@"observe"]) {
        ensure_workspace_observer();
        return @{ @"observing": @YES };
    }
    if ([action isEqualToString:@"frontmost"]) {
        return resolve_frontmost_app();
    }
    if ([action isEqualToString:@"hide"]) {
        on_main(^{ [NSApp hide:nil]; });
        return @{ @"hidden": @YES };
    }
    if ([action isEqualToString:@"unhide"]) {
        on_main(^{
            [NSApp unhide:nil];
            if (@available(macOS 14.0, *)) [NSApp activate];
        });
        return @{ @"visible": @YES };
    }
    if (@available(macOS 14.0, *)) {
        if ([action isEqualToString:@"activate"]) {
            pid_t pid = [request[@"pid"] intValue];
            if (pid <= 0 || pid == getpid()) return failure(@"Selecione uma janela externa ao Coplayer.");
            __block BOOL activated = NO;
            on_main(^{
                NSRunningApplication *target = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
                if (target && !target.terminated) {
                    activated = [target activateFromApplication:[NSRunningApplication currentApplication] options:0];
                }
            });
            return activated ? @{ @"activated": @YES } : failure(@"O macOS não confirmou a ativação do aplicativo selecionado. Verifique se ele continua aberto.");
        }
        if (!CGPreflightScreenCaptureAccess()) {
            return failure(@"Permita Gravação da Tela para o Coplayer nos Ajustes do Sistema. Se necessário, encerre e abra o aplicativo novamente.");
        }
        NSError *error = nil;
        SCShareableContent *available = content(&error);
        if (!available) return failure(error.localizedDescription ?: @"Não foi possível consultar as janelas.");
        if ([action isEqualToString:@"windows"]) {
            NSMutableArray *windows = [NSMutableArray array];
            for (SCWindow *window in available.windows) {
                if (!is_candidate_window(window)) continue;
                [windows addObject:window_dict(window)];
            }
            return @{ @"windows": windows };
        }
        if ([action isEqualToString:@"resolveTarget"]) {
            pid_t requestedPid = 0;
            if ([request[@"pid"] isKindOfClass:NSNumber.class]) {
                requestedPid = [request[@"pid"] intValue];
            } else {
                NSDictionary *front = resolve_frontmost_app();
                if ([front[@"pid"] isKindOfClass:NSNumber.class]) {
                    requestedPid = [front[@"pid"] intValue];
                }
            }
            NSMutableArray *windows = [NSMutableArray array];
            SCWindow *bestVictoriaFrontmost = nil;
            double bestVictoriaFrontmostArea = -1.0;
            SCWindow *bestVictoriaAny = nil;
            double bestVictoriaAnyArea = -1.0;
            SCWindow *bestFrontmost = nil;
            double bestFrontmostArea = -1.0;

            for (SCWindow *window in available.windows) {
                if (!is_candidate_window(window)) continue;
                [windows addObject:window_dict(window)];
                SCRunningApplication *owner = window.owningApplication;
                double area = window.frame.size.width * window.frame.size.height;
                BOOL isVic3 = is_victoria3_app_name(owner.applicationName);
                BOOL isFront = requestedPid > 0 && owner.processID == requestedPid;
                if (isVic3 && isFront && area > bestVictoriaFrontmostArea) {
                    bestVictoriaFrontmost = window;
                    bestVictoriaFrontmostArea = area;
                }
                if (isVic3 && area > bestVictoriaAnyArea) {
                    bestVictoriaAny = window;
                    bestVictoriaAnyArea = area;
                }
                if (isFront && area > bestFrontmostArea) {
                    bestFrontmost = window;
                    bestFrontmostArea = area;
                }
            }

            SCWindow *resolved = bestVictoriaFrontmost ?: (bestVictoriaAny ?: bestFrontmost);
            return @{
                @"target": resolved ? window_dict(resolved) : NSNull.null,
                @"windows": windows,
                @"frontmostPid": requestedPid > 0 ? @(requestedPid) : NSNull.null
            };
        }
        if ([action isEqualToString:@"capture"]) {
            NSString *mode = [request[@"mode"] isKindOfClass:NSString.class] ? request[@"mode"] : @"window";
            BOOL isSingleWindow = ![mode isEqualToString:@"display"];
            SCContentFilter *filter = nil;
            CGFloat logicalWidth = 0;
            CGFloat logicalHeight = 0;

            if (isSingleWindow) {
                NSNumber *windowId = request[@"windowId"];
                NSNumber *pid = request[@"pid"];
                SCWindow *selected = nil;
                if ([windowId isKindOfClass:NSNumber.class] && [pid isKindOfClass:NSNumber.class]) {
                    for (SCWindow *window in available.windows) {
                        if (window.windowID == windowId.unsignedIntValue &&
                            window.owningApplication.processID == pid.intValue &&
                            window.owningApplication.processID != getpid()) {
                            selected = window;
                            break;
                        }
                    }
                }
                if (!selected) return failure(@"A janela selecionada não está mais disponível. Atualize a lista e selecione novamente.");
                filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:selected];
                logicalWidth = selected.frame.size.width;
                logicalHeight = selected.frame.size.height;
            } else {
                SCDisplay *targetDisplay = nil;
                NSNumber *windowId = request[@"windowId"];
                NSNumber *pid = request[@"pid"];
                if ([windowId isKindOfClass:NSNumber.class] && [pid isKindOfClass:NSNumber.class]) {
                    for (SCWindow *window in available.windows) {
                        if (window.windowID == windowId.unsignedIntValue &&
                            window.owningApplication.processID == pid.intValue &&
                            window.owningApplication.processID != getpid()) {
                            CGPoint center = CGPointMake(CGRectGetMidX(window.frame), CGRectGetMidY(window.frame));
                            for (SCDisplay *display in available.displays) {
                                if (CGRectContainsPoint(display.frame, center)) {
                                    targetDisplay = display;
                                    break;
                                }
                            }
                            break;
                        }
                    }
                }
                if (!targetDisplay) {
                    __block CGDirectDisplayID activeDisplayId = 0;
                    on_main(^{
                        NSScreen *screen = NSScreen.mainScreen ?: NSScreen.screens.firstObject;
                        NSNumber *screenNumber = screen.deviceDescription[@"NSScreenNumber"];
                        if ([screenNumber isKindOfClass:NSNumber.class]) {
                            activeDisplayId = screenNumber.unsignedIntValue;
                        }
                    });
                    if (activeDisplayId != 0) {
                        for (SCDisplay *display in available.displays) {
                            if (display.displayID == activeDisplayId) {
                                targetDisplay = display;
                                break;
                            }
                        }
                    }
                }
                if (!targetDisplay) {
                    targetDisplay = available.displays.firstObject;
                }
                if (!targetDisplay) {
                    return failure(@"Nenhum monitor disponível foi encontrado para captura.");
                }
                NSMutableArray<SCRunningApplication *> *excludedApps = [NSMutableArray array];
                for (SCRunningApplication *running in available.applications) {
                    if (running.processID == getpid()) {
                        [excludedApps addObject:running];
                    }
                }
                if (excludedApps.count > 0) {
                    filter = [[SCContentFilter alloc] initWithDisplay:targetDisplay
                                                excludingApplications:excludedApps
                                                     exceptingWindows:@[]];
                } else {
                    NSMutableArray<SCWindow *> *excludedWindows = [NSMutableArray array];
                    for (SCWindow *window in available.windows) {
                        if (window.owningApplication.processID == getpid()) {
                            [excludedWindows addObject:window];
                        }
                    }
                    filter = [[SCContentFilter alloc] initWithDisplay:targetDisplay
                                                     excludingWindows:excludedWindows];
                }
                logicalWidth = (CGFloat)targetDisplay.width;
                logicalHeight = (CGFloat)targetDisplay.height;
            }

            SCStreamConfiguration *configuration = [SCStreamConfiguration new];
            CGFloat scale = filter.pointPixelScale > 0 ? filter.pointPixelScale : 1.0;
            CGFloat width = logicalWidth * scale;
            CGFloat height = logicalHeight * scale;
            CGFloat reduction = MIN(1.0, [request[@"maxDimension"] doubleValue] / MAX(1.0, MAX(width, height)));
            configuration.width = MAX(1, (size_t)(width * reduction));
            configuration.height = MAX(1, (size_t)(height * reduction));
            configuration.showsCursor = NO;
            if (isSingleWindow) {
                configuration.ignoreShadowsSingleWindow = YES;
            }
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            __block NSData *png = nil;
            __block NSError *captureError = nil;
            [SCScreenshotManager captureImageWithFilter:filter configuration:configuration completionHandler:^(CGImageRef image, NSError *cause) {
                captureError = cause;
                if (image) png = [[[NSBitmapImageRep alloc] initWithCGImage:image] representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
                dispatch_semaphore_signal(done);
            }];
            if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC))) return failure(@"A captura excedeu 15 segundos. Tente novamente.");
            if (!png) return failure(captureError.localizedDescription ?: @"O macOS não retornou uma imagem.");
            if (png.length > [request[@"maxBytes"] unsignedLongLongValue]) return failure(@"A captura excede o limite de 8 MiB.");
            if (![png writeToFile:request[@"path"] options:NSDataWritingAtomic error:&error]) return failure(error.localizedDescription ?: @"Não foi possível salvar a captura local.");
            return @{ @"width": @(configuration.width), @"height": @(configuration.height) };
        }
        return failure(@"Operação de plataforma desconhecida.");
    }
    return failure(@"Esta prova de captura requer macOS 14 ou posterior.");
}

char *coplayer_platform_request(const char *input) {
    @autoreleasepool {
        NSDictionary *request = [NSJSONSerialization JSONObjectWithData:[[NSString stringWithUTF8String:input] dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
        NSDictionary *result = [request isKindOfClass:NSDictionary.class] ? perform(request) : failure(@"Pedido de plataforma inválido.");
        NSData *encoded = [NSJSONSerialization dataWithJSONObject:result options:0 error:nil];
        NSString *json = [[NSString alloc] initWithData:encoded encoding:NSUTF8StringEncoding];
        return strdup(json.UTF8String ?: "{\"error\":\"Falha no bridge nativo.\"}");
    }
}

void coplayer_platform_free(char *value) { free(value); }

// Called synchronously during setup on the main thread.
void coplayer_configure_icon(NSWindow *window, NSWindow *panel) {
    window.level = panel.level + 1;
    window.canHide = NO;
    window.collectionBehavior |= NSWindowCollectionBehaviorFullScreenAuxiliary;
}
