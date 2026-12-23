//! The Finder's "Add to Reliure" and "Read in Reliure": services declared in `Info.plist`
//! (`NSServices`, names translated in `<language>.lproj/ServicesMenu.strings`). macOS calls
//! the methods below with the chosen files on a pasteboard, launching Reliure if needed.

use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AllocAnyThread, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSPasteboard, NSPasteboardTypeFileURL, NSUpdateDynamicServices,
};
use objc2_foundation::{NSString, NSURL};

use crate::app_state::AppEvent;

/// Where the services send what they are asked.
static EVENTS: OnceLock<async_channel::Sender<AppEvent>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Services` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "ReliureServices"]
    struct Services;

    impl Services {
        #[unsafe(method(addToReliure:userData:error:))]
        fn add_to_reliure(
            &self,
            pasteboard: &NSPasteboard,
            _user_data: Option<&NSString>,
            _error: *mut *mut NSString,
        ) {
            let files = file_paths(pasteboard);
            if !files.is_empty() {
                send(AppEvent::ImportFiles(files));
            }
        }

        #[unsafe(method(readInReliure:userData:error:))]
        fn read_in_reliure(
            &self,
            pasteboard: &NSPasteboard,
            _user_data: Option<&NSString>,
            _error: *mut *mut NSString,
        ) {
            for file in file_paths(pasteboard) {
                send(AppEvent::ReadFile(file));
            }
        }
    }
);

/// Makes Reliure the provider of its services. Called once, on the main thread.
pub fn register(events: async_channel::Sender<AppEvent>) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    if EVENTS.set(events).is_err() {
        return;
    }
    let services: Retained<Services> =
        unsafe { msg_send![super(Services::alloc().set_ivars(())), init] };
    let application = NSApplication::sharedApplication(main_thread);
    unsafe { application.setServicesProvider(Some(&services)) };
    // The application keeps a weak reference: the provider lives as long as the process.
    std::mem::forget(services);
    NSUpdateDynamicServices();
}

fn send(event: AppEvent) {
    if let Some(events) = EVENTS.get() {
        let _ = events.send_blocking(event);
    }
}

/// The files on the pasteboard, one per item.
fn file_paths(pasteboard: &NSPasteboard) -> Vec<PathBuf> {
    let Some(items) = pasteboard.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let url = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
            let path = NSURL::URLWithString(&url)?.path()?;
            Some(PathBuf::from(path.to_string()))
        })
        .collect()
}
