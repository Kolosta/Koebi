//! Validation-layer messages and debug object names.

use std::ffi::{CStr, CString, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ash::vk;

use crate::device::DeviceShared;

/// Counters shared with the debug messenger callback: the messages of type validation or
/// performance, about how Koebi uses Vulkan. Those of type general alone, about the machine, are
/// only logged.
#[derive(Debug, Default)]
pub(crate) struct DebugState {
    pub(crate) errors: AtomicU32,
    pub(crate) warnings: AtomicU32,
}

/// A fresh messenger description pointing at `state`, which must outlive the messenger. The
/// `Arc` may move meanwhile: it shares its state, and the pointer given stays valid.
///
/// Always build a new value per use: `push_next` rewrites the `p_next` of chained structs.
pub(crate) fn messenger_create_info(
    state: &Arc<DebugState>,
) -> vk::DebugUtilsMessengerCreateInfoEXT<'static> {
    vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(
            vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
        )
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(debug_callback))
        .user_data(Arc::as_ptr(state).cast_mut().cast::<c_void>())
}

/// Logs a message, and counts it in the [`DebugState`] of `user_data` when it is about how Koebi
/// uses Vulkan. One of type general alone is about the machine (a layer the loader finds
/// registered though its manifest is gone): nothing Koebi does would mend it, so an error among
/// them is logged as a warning.
///
/// # Safety
///
/// `data` is null or valid for the call, its message null or NUL-terminated; `user_data` is null
/// or points at a live [`DebugState`].
unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user_data: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: Vulkan passes null or a callback data structure valid for this call.
    let message = unsafe { data.as_ref() }
        .map(|data| data.p_message)
        .filter(|message| !message.is_null())
        // SAFETY: `p_message` is a NUL-terminated string valid for the duration of the call.
        .map_or(std::borrow::Cow::Borrowed("<no message>"), |message| unsafe {
            CStr::from_ptr(message).to_string_lossy()
        });
    // SAFETY: `user_data` is null or the state of the `Arc` the instance keeps, which destroys
    // the messenger, then the Vulkan instance (whose creation and destruction report here too),
    // before it drops the `Arc`. Both only take shared references to it: its counters are
    // atomic.
    let state = unsafe { user_data.cast::<DebugState>().as_ref() };

    let is_about_koebi = types.intersects(
        vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
            | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
    );
    if !is_about_koebi {
        koebi_core::warn!("[vulkan] {message}");
    } else if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        if let Some(state) = state {
            state.errors.fetch_add(1, Ordering::Relaxed);
        }
        koebi_core::error!("[vulkan] {message}");
    } else {
        if let Some(state) = state {
            state.warnings.fetch_add(1, Ordering::Relaxed);
        }
        koebi_core::warn!("[vulkan] {message}");
    }
    vk::FALSE
}

/// Attaches a human-readable name to a Vulkan object (shown by validation layers, RenderDoc,
/// Nsight...). No-op when `VK_EXT_debug_utils` is unavailable.
pub(crate) fn set_object_name<H: vk::Handle>(device: &DeviceShared, handle: H, name: &str) {
    let Some(debug_utils) = device.debug_utils.as_ref() else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let Ok(name) = CString::new(name) else { return };
    let info = vk::DebugUtilsObjectNameInfoEXT::default()
        .object_handle(handle)
        .object_name(&name);
    // SAFETY: `handle` is a live object of this device and `info` is valid for the call.
    if let Err(error) = unsafe { debug_utils.set_debug_utils_object_name(&info) } {
        koebi_core::debug!("could not name Vulkan object: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Severity = vk::DebugUtilsMessageSeverityFlagsEXT;
    type Type = vk::DebugUtilsMessageTypeFlagsEXT;

    /// The errors and the warnings counted for a message of `severity` and `types`, the state
    /// moved after the messenger got its pointer, as an instance moves it (#609): Miri refuses
    /// the callback's read when the pointer comes from a `Box`.
    fn counted(severity: Severity, types: Type) -> (u32, u32) {
        let state = Arc::<DebugState>::default();
        let info = messenger_create_info(&state);
        let state = Box::new(state);
        let data = vk::DebugUtilsMessengerCallbackDataEXT::default().message(c"a message");
        // SAFETY: `data` and its message live through the call, and `user_data` points at the
        // state of an `Arc` that does too.
        let stop = unsafe { debug_callback(severity, types, &raw const data, info.p_user_data) };
        assert_eq!(stop, vk::FALSE, "the call that caused the message goes on");
        (
            state.errors.load(Ordering::Relaxed),
            state.warnings.load(Ordering::Relaxed),
        )
    }

    #[test]
    fn what_koebi_does_with_vulkan_counts_what_the_machine_says_does_not() {
        for types in [
            Type::VALIDATION,
            Type::PERFORMANCE,
            Type::VALIDATION | Type::PERFORMANCE,
            Type::GENERAL | Type::VALIDATION,
        ] {
            assert_eq!(counted(Severity::ERROR, types), (1, 0), "{types:?}");
            assert_eq!(counted(Severity::WARNING, types), (0, 1), "{types:?}");
        }
        // The loader's: a layer registered whose manifest is gone, a driver it cannot load.
        assert_eq!(counted(Severity::ERROR, Type::GENERAL), (0, 0));
        assert_eq!(counted(Severity::WARNING, Type::GENERAL), (0, 0));
    }
}
