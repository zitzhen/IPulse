use std::ffi::c_void;

use tokio::sync::mpsc;
use windows_sys::Win32::Foundation::{HANDLE, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
    NotifyUnicastIpAddressChange,
};
use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

use crate::error::{IpulseError, Result};

pub struct WindowsWatcherGuard {
    handle: HANDLE,
    context_ptr: *mut mpsc::UnboundedSender<String>,
}

unsafe impl Send for WindowsWatcherGuard {}

impl Drop for WindowsWatcherGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CancelMibChangeNotify2(self.handle);
            }
        }
        if !self.context_ptr.is_null() {
            unsafe {
                drop(Box::from_raw(self.context_ptr));
            }
        }
    }
}

unsafe extern "system" fn unicast_change_callback(
    caller_context: *const c_void,
    _row: *const MIB_UNICASTIPADDRESS_ROW,
    _notification_type: MIB_NOTIFICATION_TYPE,
) {
    if caller_context.is_null() {
        return;
    }
    let tx = unsafe { &*(caller_context as *const mpsc::UnboundedSender<String>) };
    let _ = tx.send("windows-unicast-change".to_string());
}

pub fn register(tx: mpsc::UnboundedSender<String>) -> Result<WindowsWatcherGuard> {
    let context_ptr = Box::into_raw(Box::new(tx));
    let mut handle: HANDLE = std::ptr::null_mut();

    let status = unsafe {
        NotifyUnicastIpAddressChange(
            AF_UNSPEC,
            Some(unicast_change_callback),
            context_ptr as *const c_void,
            0,
            &mut handle,
        )
    };

    if status != NO_ERROR {
        unsafe {
            drop(Box::from_raw(context_ptr));
        }
        return Err(IpulseError::IpDetection(format!(
            "NotifyUnicastIpAddressChange failed with code {status}"
        )));
    }

    Ok(WindowsWatcherGuard {
        handle,
        context_ptr,
    })
}
