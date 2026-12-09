//! Office's object model through `IDispatch`: the real thing behind [`Object`]. Each member is found by name and called late-bound,
//! so nothing here needs Office's type libraries, and a value is a `VARIANT` on the way in and out (a range's cells a two-dimensional
//! `SAFEARRAY` of them).
//!
//! The tools run on a thread of their own, not Office's main one: `OnConnection` marshals the `Application` object into a stream
//! ([`hand_off`]) and the tool thread unmarshals it ([`Handoff::receive`]), which gives it a proxy whose every call COM carries to
//! Office's main thread, as Office requires.

#![allow(unsafe_code)]

use core::ffi::c_void;

use windows::Win32::System::Com::Marshal::CoMarshalInterThreadInterfaceInStream;
use windows::Win32::System::Com::StructuredStorage::CoGetInterfaceAndReleaseStream;
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize, DISPATCH_FLAGS, DISPATCH_METHOD,
    DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO, IDispatch, IStream,
    SAFEARRAY, SAFEARRAYBOUND,
};
use windows::Win32::System::Ole::{
    SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayGetVartype, SafeArrayPutElement,
};
use windows::Win32::System::Variant::{
    VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_ARRAY, VT_BOOL, VT_BSTR, VT_CY,
    VT_DATE, VT_DECIMAL, VT_DISPATCH, VT_EMPTY, VT_ERROR, VT_I1, VT_I2, VT_I4, VT_I8, VT_INT,
    VT_NULL, VT_R4, VT_R8, VT_UI1, VT_UI2, VT_UI4, VT_UI8, VT_UINT, VT_UNKNOWN, VT_VARIANT,
};
use windows::core::{BSTR, GUID, HSTRING, Interface as _, PCWSTR};

use crate::tools::model::{Obj, Object, Value};

/// `LOCALE_USER_DEFAULT`.
const LOCALE: u32 = 0x0400;
/// `DISPID_PROPERTYPUT`: the name of the argument that holds the value a property is set to.
const DISPID_PROPERTYPUT: i32 = -3;
/// `DISP_E_EXCEPTION`: the object raised an error of its own, with its words in the `EXCEPINFO`.
const DISP_E_EXCEPTION: i32 = 0x8002_0009_u32 as i32;
/// The most cells of an array read or written.
const MAX_CELLS: i64 = 2_000_000;

/// An object of the model that answers `IDispatch`.
#[derive(Clone, Debug)]
pub struct Dispatch(IDispatch);

impl Dispatch {
    /// The object as a handle the tools take.
    #[must_use]
    pub fn into_obj(self) -> Obj {
        Obj::new(self)
    }
}

fn id_of(object: &IDispatch, name: &str) -> Result<i32, String> {
    let wide = HSTRING::from(name);
    let names = [PCWSTR(wide.as_ptr())];
    let mut id = 0_i32;
    // SAFETY: one NUL-terminated name that outlives the call, and one id to write.
    unsafe { object.GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, LOCALE, &mut id) }
        .map_err(|why| format!("has no member {name} ({why})"))?;
    Ok(id)
}

fn invoke(
    object: &IDispatch,
    name: &str,
    flags: DISPATCH_FLAGS,
    args: &[Value],
    put: Option<&Value>,
) -> Result<Value, String> {
    let id = id_of(object, name)?;
    // Arguments go in reverse order, as `IDispatch::Invoke` takes them; the value a property is set to is the one named argument.
    let mut variants = Vec::with_capacity(args.len() + 1);
    for arg in args {
        variants.push(to_variant(arg)?);
    }
    if let Some(value) = put {
        variants.push(to_variant(value)?);
    }
    variants.reverse();
    let mut put_id = DISPID_PROPERTYPUT;
    let parameters = DISPPARAMS {
        rgvarg: if variants.is_empty() {
            core::ptr::null_mut()
        } else {
            variants.as_mut_ptr()
        },
        rgdispidNamedArgs: if put.is_some() {
            &mut put_id
        } else {
            core::ptr::null_mut()
        },
        cArgs: u32::try_from(variants.len()).map_err(|_| "too many arguments".to_owned())?,
        cNamedArgs: u32::from(put.is_some()),
    };
    let mut result = VARIANT::default();
    let mut exception = EXCEPINFO::default();
    // SAFETY: `parameters` points to `variants` and `put_id`, which outlive the call; the result and exception are live locals.
    let called = unsafe {
        object.Invoke(
            id,
            &GUID::zeroed(),
            LOCALE,
            flags,
            &parameters,
            Some(&mut result),
            Some(&mut exception),
            None,
        )
    };
    let words = exception_words(&mut exception);
    match called {
        Ok(()) => from_variant(&result),
        Err(why) => Err(if why.code().0 == DISP_E_EXCEPTION && !words.is_empty() {
            words
        } else {
            format!("{} ({:#010x})", why.message(), why.code().0)
        }),
    }
}

/// What the object said when it raised an error, and the strings it handed over freed.
fn exception_words(exception: &mut EXCEPINFO) -> String {
    // The BSTRs are the ones `Invoke` filled (or null); each is taken out once and dropped, which frees it.
    let description = core::mem::take(&mut *exception.bstrDescription);
    let source = core::mem::take(&mut *exception.bstrSource);
    drop(core::mem::take(&mut *exception.bstrHelpFile));
    let description = description.to_string();
    let source = source.to_string();
    match (description.is_empty(), source.is_empty()) {
        (true, _) => String::new(),
        (false, true) => description,
        (false, false) => format!("{description} ({source})"),
    }
}

impl Object for Dispatch {
    fn get(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        let flags = if args.is_empty() {
            DISPATCH_PROPERTYGET
        } else {
            DISPATCH_PROPERTYGET | DISPATCH_METHOD
        };
        invoke(&self.0, name, flags, args, None)
    }

    fn call(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        invoke(&self.0, name, DISPATCH_METHOD, args, None)
    }

    fn set(&self, name: &str, args: &[Value], value: Value) -> Result<(), String> {
        invoke(&self.0, name, DISPATCH_PROPERTYPUT, args, Some(&value)).map(|_| ())
    }

    fn as_dispatch(&self) -> Option<IDispatch> {
        Some(self.0.clone())
    }
}

// ---- values ----------------------------------------------------------------------------------------------------------------------

fn tagged(vt: VARENUM, inner: VARIANT_0_0_0) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: core::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: inner,
            }),
        },
    }
}

/// A [`Value`] as a `VARIANT` an object takes.
///
/// # Errors
///
/// For an object that is not one of Office's, or an array too large or ragged.
pub fn to_variant(value: &Value) -> Result<VARIANT, String> {
    Ok(match value {
        Value::Null => VARIANT::default(),
        Value::Bool(truth) => VARIANT::from(*truth),
        Value::Int(number) => match i32::try_from(*number) {
            Ok(small) => VARIANT::from(small),
            Err(_) => VARIANT::from(*number),
        },
        Value::Float(number) => VARIANT::from(*number),
        Value::Date(date) => tagged(VT_DATE, VARIANT_0_0_0 { date: *date }),
        Value::Text(text) => VARIANT::from(BSTR::from(text.as_str())),
        Value::Object(object) => VARIANT::from(
            object
                .as_dispatch()
                .ok_or_else(|| "that object is not one of Office's".to_owned())?,
        ),
        Value::Rows(rows) => rows_to_variant(rows)?,
    })
}

fn rows_to_variant(rows: &[Vec<Value>]) -> Result<VARIANT, String> {
    let columns = rows.first().map_or(0, Vec::len);
    if rows.is_empty() || columns == 0 || rows.iter().any(|row| row.len() != columns) {
        return Err("an array is rows of cells, every row the same length".to_owned());
    }
    if i64::try_from(rows.len() * columns).map_or(true, |cells| cells > MAX_CELLS) {
        return Err("that array is too large".to_owned());
    }
    let bounds = [
        SAFEARRAYBOUND {
            cElements: u32::try_from(rows.len()).map_err(|_| "too many rows".to_owned())?,
            lLbound: 1,
        },
        SAFEARRAYBOUND {
            cElements: u32::try_from(columns).map_err(|_| "too many columns".to_owned())?,
            lLbound: 1,
        },
    ];
    // SAFETY: two bounds that outlive the call; a null answer is handled.
    let array =
        unsafe { windows::Win32::System::Ole::SafeArrayCreate(VT_VARIANT, 2, bounds.as_ptr()) };
    if array.is_null() {
        return Err("no room for the array".to_owned());
    }
    // The array is the variant's from here: its drop destroys the array with whatever was put in it.
    let variant = tagged(
        VARENUM(VT_ARRAY.0 | VT_VARIANT.0),
        VARIANT_0_0_0 { parray: array },
    );
    for (row, cells) in rows.iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            let element = to_variant(cell)?;
            let at = [
                i32::try_from(row + 1).map_err(|_| "too many rows".to_owned())?,
                i32::try_from(column + 1).map_err(|_| "too many columns".to_owned())?,
            ];
            // SAFETY: the array made above, two indices inside its bounds, and a variant that outlives the call (which copies it).
            unsafe {
                SafeArrayPutElement(
                    array,
                    at.as_ptr(),
                    core::ptr::from_ref(&element).cast::<c_void>(),
                )
            }
            .map_err(|why| why.message())?;
        }
    }
    Ok(variant)
}

fn error_text(code: i32) -> String {
    // Excel's error values are `0x800A0000` plus these.
    let name = match code & 0xFFFF {
        2000 => "#NULL!",
        2007 => "#DIV/0!",
        2015 => "#VALUE!",
        2023 => "#REF!",
        2029 => "#NAME?",
        2036 => "#NUM!",
        2042 => "#N/A",
        _ => return format!("#ERROR({code:#x})"),
    };
    name.to_owned()
}

/// A `VARIANT` an object answered, as a [`Value`].
///
/// # Errors
///
/// For a kind of value the tools do not use (a record, a by-reference value) or an array that is not of variants.
pub fn from_variant(variant: &VARIANT) -> Result<Value, String> {
    let vt = variant.vt();
    // SAFETY: the tag says which member of the union is live; each is read only under its own tag.
    let inner = unsafe { &variant.Anonymous.Anonymous.Anonymous };
    if vt.0 & VT_ARRAY.0 != 0 {
        // SAFETY: an array tag means `parray` is the live member.
        return read_array(unsafe { inner.parray });
    }
    // SAFETY: the tag names the member each arm reads, and a text is copied out before the variant is touched again.
    let scalar = unsafe {
        match vt {
            VT_BSTR => Some(Value::Text(inner.bstrVal.to_string())),
            VT_BOOL => Some(Value::Bool(inner.boolVal.0 != 0)),
            VT_DATE => Some(Value::Date(inner.date)),
            VT_ERROR => Some(Value::Text(error_text(inner.scode))),
            _ => None,
        }
    };
    if let Some(scalar) = scalar {
        return Ok(scalar);
    }
    Ok(match vt {
        VT_EMPTY | VT_NULL => Value::Null,
        VT_I1 | VT_I2 | VT_I4 | VT_I8 | VT_INT | VT_UI1 | VT_UI2 | VT_UI4 | VT_UI8 | VT_UINT => {
            Value::Int(i64::try_from(variant).map_err(|why| why.message())?)
        }
        VT_R4 | VT_R8 | VT_CY | VT_DECIMAL => {
            Value::Float(f64::try_from(variant).map_err(|why| why.message())?)
        }
        VT_DISPATCH => match IDispatch::try_from(variant) {
            Ok(object) => Value::Object(Dispatch(object).into_obj()),
            Err(_) => Value::Null,
        },
        VT_UNKNOWN => {
            // SAFETY: the tag names the member read; the clone takes its own reference.
            let unknown = unsafe { (*inner.punkVal).clone() };
            match unknown.and_then(|unknown| unknown.cast::<IDispatch>().ok()) {
                Some(object) => Value::Object(Dispatch(object).into_obj()),
                None => Value::Null,
            }
        }
        other => return Err(format!("a value of kind {} cannot be read", other.0)),
    })
}

fn read_array(array: *mut SAFEARRAY) -> Result<Value, String> {
    if array.is_null() {
        return Ok(Value::Null);
    }
    // SAFETY: an array a variant holds, alive for the whole function.
    let (vartype, dims) = unsafe { (SafeArrayGetVartype(array), SafeArrayGetDim(array)) };
    if vartype.map_err(|why| why.message())? != VT_VARIANT {
        return Err("an array that is not of variants cannot be read".to_owned());
    }
    let bound = |dim: u32| -> Result<(i32, i32), String> {
        // SAFETY: the array above and a dimension within `dims`.
        unsafe {
            Ok((
                SafeArrayGetLBound(array, dim).map_err(|why| why.message())?,
                SafeArrayGetUBound(array, dim).map_err(|why| why.message())?,
            ))
        }
    };
    let element = |at: &[i32]| -> Result<Value, String> {
        let mut cell = VARIANT::default();
        // SAFETY: indices inside the bounds just read, and a variant to receive a copy of the element.
        unsafe {
            SafeArrayGetElement(
                array,
                at.as_ptr(),
                core::ptr::from_mut(&mut cell).cast::<c_void>(),
            )
        }
        .map_err(|why| why.message())?;
        from_variant(&cell)
    };
    match dims {
        1 => {
            let (low, high) = bound(1)?;
            if i64::from(high) - i64::from(low) + 1 > MAX_CELLS {
                return Err("that array is too large".to_owned());
            }
            let row = (low..=high)
                .map(|at| element(&[at]))
                .collect::<Result<_, _>>()?;
            Ok(Value::Rows(vec![row]))
        }
        2 => {
            let ((r_low, r_high), (c_low, c_high)) = (bound(1)?, bound(2)?);
            let cells = (i64::from(r_high) - i64::from(r_low) + 1)
                * (i64::from(c_high) - i64::from(c_low) + 1);
            if cells > MAX_CELLS {
                return Err("that array is too large".to_owned());
            }
            let rows = (r_low..=r_high)
                .map(|row| {
                    (c_low..=c_high)
                        .map(|column| element(&[row, column]))
                        .collect()
                })
                .collect::<Result<_, String>>()?;
            Ok(Value::Rows(rows))
        }
        _ => Err("an array of more than two dimensions cannot be read".to_owned()),
    }
}

// ---- threads -----------------------------------------------------------------------------------------------------------------------

/// The `Application` object, marshalled for another thread to take once.
#[derive(Debug)]
pub struct Handoff(IStream);

// SAFETY: a stream made by `CoMarshalInterThreadInterfaceInStream` is made to be carried to another thread and read there once; it
// is not used from this one again.
unsafe impl Send for Handoff {}

/// Marshals `application` for the thread that will make the tools' calls. Call it on the thread the object belongs to.
///
/// # Errors
///
/// When COM cannot marshal the object.
pub fn hand_off(application: &IDispatch) -> Result<Handoff, String> {
    // SAFETY: the interface id of the object, and the object itself, which the call takes its own reference to.
    unsafe { CoMarshalInterThreadInterfaceInStream(&IDispatch::IID, application) }
        .map(Handoff)
        .map_err(|why| why.message())
}

impl Handoff {
    /// The object as this thread can call it: a proxy whose calls reach Office's own thread. The thread must be in COM's
    /// multithreaded apartment ([`Apartment::enter`]).
    ///
    /// # Errors
    ///
    /// When the proxy cannot be made, or the stream was used already.
    pub fn receive(self) -> Result<Obj, String> {
        // The call releases the stream's one reference itself, so ours is not dropped.
        let stream = core::mem::ManuallyDrop::new(self.0);
        // SAFETY: the stream made by `hand_off`, read once.
        let object: IDispatch =
            unsafe { CoGetInterfaceAndReleaseStream(&*stream) }.map_err(|why| why.message())?;
        Ok(Dispatch(object).into_obj())
    }
}

/// A thread's membership of COM's multithreaded apartment, ended when it is dropped.
#[derive(Debug)]
pub struct Apartment(bool);

impl Apartment {
    /// Joins the multithreaded apartment.
    #[must_use]
    pub fn enter() -> Self {
        // SAFETY: the call every thread makes before it uses COM.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: paired with the successful `CoInitializeEx` of `enter`.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_make_the_trip_to_a_variant_and_back() {
        for value in [
            Value::Null,
            Value::Bool(true),
            Value::Int(7),
            Value::Int(1 << 40),
            Value::Float(2.5),
            Value::Text("a b".to_owned()),
        ] {
            let back = from_variant(&to_variant(&value).unwrap()).unwrap();
            assert_eq!(format!("{value:?}"), format!("{back:?}"));
        }
        let date = from_variant(&to_variant(&Value::Date(46365.5)).unwrap()).unwrap();
        assert!(matches!(date, Value::Date(d) if (d - 46365.5).abs() < 1e-9));
    }

    #[test]
    fn rows_make_the_trip_as_an_array_and_a_ragged_one_is_refused() {
        let rows = Value::Rows(vec![
            vec![Value::Int(1), Value::Text("x".to_owned()), Value::Null],
            vec![
                Value::Float(2.5),
                Value::Bool(false),
                Value::Text(String::new()),
            ],
        ]);
        let back = from_variant(&to_variant(&rows).unwrap()).unwrap();
        assert_eq!(format!("{rows:?}"), format!("{back:?}"));
        let ragged = Value::Rows(vec![vec![Value::Null], vec![Value::Null, Value::Null]]);
        assert!(to_variant(&ragged).is_err());
        assert!(to_variant(&Value::Rows(Vec::new())).is_err());
    }

    #[test]
    fn an_excel_error_is_named() {
        assert_eq!(error_text(0x800A_07FA_u32 as i32), "#N/A");
        assert_eq!(error_text(0x800A_07D7_u32 as i32), "#DIV/0!");
    }
}
