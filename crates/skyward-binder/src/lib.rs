pub mod hidl;
pub mod parcel;
pub mod serve;
pub mod service;
pub mod status;

#[cfg(target_os = "android")]
pub mod driver;
#[cfg(any(target_os = "android", test))]
mod wire;

/// Call `code` on `handle` with `call`, marked as this recovery's own copy of
/// libbinder marks it, and, where the service turns that mark away, marked as
/// another copy does: a service built as the vendor's takes the vendor's mark,
/// and turns every transaction of the recovery's away with a failed one.
#[cfg(target_os = "android")]
pub fn ask<'a>(handle: &driver::Handle<'a>, code: u32, call: &parcel::Parcel) -> anyhow::Result<driver::Reply<'a>> {
    match handle.transact(code, call) {
        Ok(reply) => Ok(reply),
        Err(e) => {
            for mark in [parcel::HEADER_VENDOR, parcel::HEADER_SYSTEM] {
                let marked = call.marked(mark);
                if let Ok(reply) = handle.transact(code, &marked) {
                    #[cfg(target_os = "android")]
                    skyward_sys::trace!("a service takes a call marked {mark:#x}, code {code}");
                    return Ok(reply);
                }
            }
            // A service that reads no mark at all takes the interface token
            // first, as a caller that marks nothing writes it.
            let bare = call.without_header();
            if let Ok(reply) = handle.transact(code, &bare) {
                #[cfg(target_os = "android")]
                skyward_sys::trace!("a service takes an unmarked call, code {code}");
                return Ok(reply);
            }
            Err(e)
        }
    }
}
