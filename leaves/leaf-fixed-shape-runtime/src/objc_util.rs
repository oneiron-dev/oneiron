//! Shared Objective-C autorelease pool and exception-catching helpers (macOS aarch64).

use std::panic::AssertUnwindSafe;

use objc2::exception::catch;
use objc2::rc::autoreleasepool;
use objc2_foundation::NSError;

use crate::error::{Error, ErrorCode};

/// Executes `f` inside an Objective-C autorelease pool and catches any Objective-C
/// `NSException`, turning it into [`ErrorCode::ObjcException`].
pub(crate) fn run_objc<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    autoreleasepool(|_| {
        catch(AssertUnwindSafe(f)).unwrap_or_else(|exception| {
            let detail = match exception {
                Some(exc) => exc.to_string(),
                None => "unknown Objective-C exception (nil)".to_owned(),
            };
            Err(Error::new(ErrorCode::ObjcException, detail))
        })
    })
}

/// Formats an `NSError` with its numeric code and localized description.
pub(crate) fn format_ns_error(error: &NSError) -> String {
    format!("code {}: {}", error.code(), error.localizedDescription())
}
