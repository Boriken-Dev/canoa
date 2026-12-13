//! What the add-in holds of Office's objects, and when it lets go: an application waits for every reference an add-in keeps to its
//! objects before it ends, so a window kept after the add-in is gone leaves Excel running with no window.
//! The stand-ins follow Office's convention for `CreateCTP`: its window argument is read, never cleared.

#![cfg(windows)]
#![allow(unsafe_code, non_snake_case)]

use core::ffi::c_void;
use core::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use canoa_office::AddIn;
use canoa_office::interfaces::{
    ICTPFactory, ICTPFactory_Impl, ICustomTaskPane, ICustomTaskPane_Impl, ICustomTaskPaneConsumer,
    IDTExtensibility2,
};
use windows::Win32::Foundation::{E_NOTIMPL, S_OK};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, DISPATCH_FLAGS, DISPATCH_METHOD, DISPPARAMS,
    EXCEPINFO, IDispatch, IDispatch_Impl, ITypeInfo,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, GUID, HRESULT, Interface, PCWSTR, Result, implement};

macro_rules! no_type_info {
    ($name:ty) => {
        impl IDispatch_Impl for $name {
            fn GetTypeInfoCount(&self) -> Result<u32> {
                Ok(0)
            }
            fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
                Err(E_NOTIMPL.into())
            }
            fn GetIDsOfNames(
                &self,
                _: *const GUID,
                _: *const PCWSTR,
                _: u32,
                _: u32,
                _: *mut i32,
            ) -> Result<()> {
                Err(E_NOTIMPL.into())
            }
            fn Invoke(
                &self,
                _: i32,
                _: *const GUID,
                _: u32,
                _: DISPATCH_FLAGS,
                _: *const DISPPARAMS,
                _: *mut VARIANT,
                _: *mut EXCEPINFO,
                _: *mut u32,
            ) -> Result<()> {
                Err(E_NOTIMPL.into())
            }
        }
    };
}

/// A window of the stand-in Office that says when it is gone.
#[implement(IDispatch)]
struct Window(Arc<AtomicBool>);
no_type_info!(Window_Impl);

impl Drop for Window {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// The ribbon control a click comes from: its `Context` is the window.
#[implement(IDispatch)]
struct Control(IDispatch);

impl IDispatch_Impl for Control_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }
    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        ids: *mut i32,
    ) -> Result<()> {
        // SAFETY: the add-in passes room for one id.
        unsafe { ids.write(5) };
        Ok(())
    }
    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        result: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        // SAFETY: a result slot the add-in provided.
        unsafe { result.write(VARIANT::from(self.0.clone())) };
        Ok(())
    }
}

/// A pane that counts how many are alive.
#[implement(ICustomTaskPane)]
struct Pane {
    alive: Arc<AtomicUsize>,
}
no_type_info!(Pane_Impl);

impl Drop for Pane {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ICustomTaskPane_Impl for Pane_Impl {
    unsafe fn get_Title(&self, _: *mut BSTR) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn get_Application(&self, _: *mut *mut c_void) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn get_Window(&self, _: *mut *mut c_void) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn get_Visible(&self, visible: *mut i16) -> HRESULT {
        unsafe { visible.write(0) };
        S_OK
    }
    unsafe fn put_Visible(&self, _: i16) -> HRESULT {
        S_OK
    }
    unsafe fn get_ContentControl(&self, _: *mut *mut c_void) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn get_Height(&self, _: *mut i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn put_Height(&self, _: i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn get_Width(&self, _: *mut i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn put_Width(&self, _: i32) -> HRESULT {
        S_OK
    }
    unsafe fn get_DockPosition(&self, _: *mut i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn put_DockPosition(&self, _: i32) -> HRESULT {
        S_OK
    }
    unsafe fn get_DockPositionRestrict(&self, _: *mut i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn put_DockPositionRestrict(&self, _: i32) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn Delete(&self) -> HRESULT {
        S_OK
    }
}

#[implement(ICTPFactory)]
struct Factory {
    alive: Arc<AtomicUsize>,
}
no_type_info!(Factory_Impl);

impl ICTPFactory_Impl for Factory_Impl {
    unsafe fn CreateCTP(
        &self,
        _: *const u16,
        _: *const u16,
        parent: VARIANT,
        pane: *mut *mut c_void,
    ) -> HRESULT {
        // Office reads the window argument and does not clear it: the caller owns what it holds.
        std::mem::forget(parent);
        self.alive.fetch_add(1, Ordering::SeqCst);
        let made: ICustomTaskPane = Pane {
            alive: self.alive.clone(),
        }
        .into();
        // SAFETY: the add-in passes a writable slot.
        unsafe { pane.write(made.into_raw()) };
        S_OK
    }
}

#[test]
fn the_window_a_pane_was_made_for_is_released_and_so_is_the_pane_on_shutdown() {
    // SAFETY: the variables are set before any object exists; this test is the only one in this process.
    unsafe {
        std::env::set_var(
            "CANOA_OFFICE_LOG",
            std::env::temp_dir().join(format!("canoa-office-release-{}.log", std::process::id())),
        );
        std::env::set_var("CANOA_OFFICE_NO_DIALOG", "1");
        std::env::set_var(
            "AGENTIC_PEER_HOME",
            std::env::temp_dir().join(format!("canoa-office-release-home-{}", std::process::id())),
        );
        std::env::set_var(
            "CANOA_OFFICE_DATA",
            std::env::temp_dir().join(format!("canoa-office-release-data-{}", std::process::id())),
        );
        // SAFETY: first COM call on this thread.
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let addin: IDTExtensibility2 = AddIn::new().into();
    let consumer: ICustomTaskPaneConsumer = addin.cast().unwrap();
    let dispatch: IDispatch = addin.cast().unwrap();
    let alive = Arc::new(AtomicUsize::new(0));
    let factory: ICTPFactory = Factory {
        alive: alive.clone(),
    }
    .into();
    // SAFETY: a live interface pointer, borrowed for the call.
    unsafe { consumer.CTPFactoryAvailable(factory.as_raw()).unwrap() };

    let gone = Arc::new(AtomicBool::new(false));
    let window: IDispatch = Window(gone.clone()).into();
    {
        let control: IDispatch = Control(window.clone()).into();
        let mut argument = VARIANT::from(control);
        let params = DISPPARAMS {
            rgvarg: &mut argument,
            rgdispidNamedArgs: ptr::null_mut(),
            cArgs: 1,
            cNamedArgs: 0,
        };
        // SAFETY: parameters that outlive the call, as Office passes them to the button's callback.
        unsafe {
            dispatch
                .Invoke(
                    1,
                    &GUID::zeroed(),
                    0,
                    DISPATCH_METHOD,
                    &params,
                    None,
                    None,
                    None,
                )
                .unwrap()
        };
    }
    assert_eq!(alive.load(Ordering::SeqCst), 1, "the click made the pane");
    drop(window);
    assert!(
        gone.load(Ordering::SeqCst),
        "the add-in kept a reference to the window it made the pane for"
    );

    // The application is closing: the add-in lets go of its panes and the factory, so Office can drop them.
    // SAFETY: null for what the add-in ignores.
    unsafe {
        addin.OnBeginShutdown(ptr::null_mut()).ok().unwrap();
        addin.OnDisconnection(0, ptr::null_mut()).ok().unwrap();
    }
    assert_eq!(
        alive.load(Ordering::SeqCst),
        0,
        "the add-in kept its pane after it was disconnected"
    );
    drop(factory);
}
