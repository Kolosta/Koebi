//! The COM in-process server Explorer loads.
//!
//! - `DllGetClassObject` gives the class factory of [`crate::CLSID`], which creates providers.
//! - A provider reads the document's preview when Explorer hands it the file's stream
//!   (`IInitializeWithStream::Initialize`), and draws the thumbnail into a 32-bit DIB section
//!   with alpha when Explorer asks for one (`IThumbnailProvider::GetThumbnail`).
//! - `DllCanUnloadNow` says whether objects or locks remain.
//!
//! Interfaces are `#[repr(C)]` tables of `extern "system"` functions, laid out as Windows'
//! headers declare them. An object holds one table pointer per interface it implements, and an
//! interface pointer is the address of that field: each function finds its object from the
//! field's offset. Nothing panics across the boundary: work that could is caught and becomes
//! `E_FAIL`.

use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering, fence};

use crate::{Thumbnail, ThumbnailError};

type HResult = i32;
/// A GDI bitmap handle (`HBITMAP`).
type Hbitmap = *mut c_void;

const S_OK: HResult = 0;
const S_FALSE: HResult = 1;
const E_NOINTERFACE: HResult = 0x8000_4002_u32.cast_signed();
const E_POINTER: HResult = 0x8000_4003_u32.cast_signed();
const E_FAIL: HResult = 0x8000_4005_u32.cast_signed();
const E_UNEXPECTED: HResult = 0x8000_FFFF_u32.cast_signed();
const E_INVALIDARG: HResult = 0x8007_0057_u32.cast_signed();
const CLASS_E_NOAGGREGATION: HResult = 0x8004_0110_u32.cast_signed();
const CLASS_E_CLASSNOTAVAILABLE: HResult = 0x8004_0111_u32.cast_signed();
/// `HRESULT_FROM_WIN32(ERROR_ALREADY_INITIALIZED)`.
const ALREADY_INITIALIZED: HResult = 0x8007_04DF_u32.cast_signed();

/// `WTSAT_ARGB`: the bitmap's alpha channel is to be used.
const WTSAT_ARGB: u32 = 2;
/// `STREAM_SEEK_SET`, `STREAM_SEEK_CUR` and `STREAM_SEEK_END`.
const SEEK_SET: u32 = 0;
const SEEK_CUR: u32 = 1;
const SEEK_END: u32 = 2;

/// A GUID, laid out as Windows declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_IUNKNOWN: Guid = Guid {
    data1: 0,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};
const IID_ICLASSFACTORY: Guid = Guid {
    data1: 1,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};
/// `{b824b49d-22ac-4161-ac8a-9916e8fa3f7f}`.
const IID_IINITIALIZEWITHSTREAM: Guid = Guid {
    data1: 0xB824_B49D,
    data2: 0x22AC,
    data3: 0x4161,
    data4: [0xAC, 0x8A, 0x99, 0x16, 0xE8, 0xFA, 0x3F, 0x7F],
};
/// `{e357fccd-a995-4576-b01f-234630154e96}`.
const IID_ITHUMBNAILPROVIDER: Guid = Guid {
    data1: 0xE357_FCCD,
    data2: 0xA995,
    data3: 0x4576,
    data4: [0xB0, 0x1F, 0x23, 0x46, 0x30, 0x15, 0x4E, 0x96],
};
/// [`crate::CLSID`].
const CLSID_PROVIDER: Guid = Guid {
    data1: 0x8B54_E760,
    data2: 0x531A,
    data3: 0x4E5B,
    data4: [0x87, 0xA1, 0xD0, 0xF6, 0xD1, 0x8D, 0xDB, 0x26],
};

type QueryInterface =
    unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult;
type AddRef = unsafe extern "system" fn(*mut c_void) -> u32;
type Release = unsafe extern "system" fn(*mut c_void) -> u32;

#[repr(C)]
struct ClassFactoryVtbl {
    query_interface: QueryInterface,
    add_ref: AddRef,
    release: Release,
    create_instance: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const Guid,
        *mut *mut c_void,
    ) -> HResult,
    lock_server: unsafe extern "system" fn(*mut c_void, i32) -> HResult,
}

#[repr(C)]
struct InitializeVtbl {
    query_interface: QueryInterface,
    add_ref: AddRef,
    release: Release,
    initialize: unsafe extern "system" fn(*mut c_void, *mut Stream, u32) -> HResult,
}

#[repr(C)]
struct ThumbnailVtbl {
    query_interface: QueryInterface,
    add_ref: AddRef,
    release: Release,
    get_thumbnail: unsafe extern "system" fn(*mut c_void, u32, *mut Hbitmap, *mut u32) -> HResult,
}

/// An `IStream`, of which the provider calls `Read` and `Seek`.
#[repr(C)]
struct Stream {
    vtbl: *const StreamVtbl,
}

/// The start of `IStream`'s table, up to `Seek`; unused entries are opaque.
#[repr(C)]
struct StreamVtbl {
    query_interface: usize,
    add_ref: unsafe extern "system" fn(*mut Stream) -> u32,
    release: unsafe extern "system" fn(*mut Stream) -> u32,
    read: unsafe extern "system" fn(*mut Stream, *mut c_void, u32, *mut u32) -> HResult,
    write: usize,
    seek: unsafe extern "system" fn(*mut Stream, i64, u32, *mut u64) -> HResult,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> Hbitmap;
    fn DeleteObject(object: *mut c_void) -> i32;
}

/// The server's live objects, the factory's references and the locks: none, and the server
/// can be unloaded.
static MODULE: AtomicUsize = AtomicUsize::new(0);

/// Whether the server can be unloaded: no object, factory reference or lock remains.
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HResult {
    if MODULE.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

/// The class factory of [`crate::CLSID`], as the interface `interface` asks for.
///
/// # Safety
///
/// COM's contract: `class` and `interface` are null or point at GUIDs, and `out` is null or
/// points at a pointer the server may write.
#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    class: *const Guid,
    interface: *const Guid,
    out: *mut *mut c_void,
) -> HResult {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: `out` is a writable pointer, by the contract.
    unsafe { *out = ptr::null_mut() };
    if class.is_null() || interface.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: both point at GUIDs, by the contract.
    let (class, interface) = unsafe { (&*class, &*interface) };
    if *class != CLSID_PROVIDER {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    // SAFETY: the factory is a static, and `out` is writable.
    unsafe { factory_query_interface(factory(), interface, out) }
}

/// The class factory: a static object, whose references count as module locks.
#[repr(C)]
struct Factory {
    vtbl: &'static ClassFactoryVtbl,
}

static FACTORY_VTBL: ClassFactoryVtbl = ClassFactoryVtbl {
    query_interface: factory_query_interface,
    add_ref: factory_add_ref,
    release: factory_release,
    create_instance,
    lock_server,
};

static FACTORY: Factory = Factory {
    vtbl: &FACTORY_VTBL,
};

/// The factory's interface pointer.
fn factory() -> *mut c_void {
    ptr::from_ref(&FACTORY).cast_mut().cast()
}

unsafe extern "system" fn factory_query_interface(
    this: *mut c_void,
    interface: *const Guid,
    out: *mut *mut c_void,
) -> HResult {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: `out` is writable, by COM's contract.
    unsafe { *out = ptr::null_mut() };
    if interface.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: `interface` points at a GUID, by COM's contract.
    let interface = unsafe { &*interface };
    if *interface != IID_IUNKNOWN && *interface != IID_ICLASSFACTORY {
        return E_NOINTERFACE;
    }
    // SAFETY: `this` is the static factory, which needs no more than its count kept.
    unsafe { factory_add_ref(this) };
    // SAFETY: `out` is writable.
    unsafe { *out = factory() };
    S_OK
}

unsafe extern "system" fn factory_add_ref(_this: *mut c_void) -> u32 {
    MODULE.fetch_add(1, Ordering::AcqRel);
    // The factory is static: any count above one says it lives.
    2
}

unsafe extern "system" fn factory_release(_this: *mut c_void) -> u32 {
    MODULE.fetch_sub(1, Ordering::AcqRel);
    1
}

unsafe extern "system" fn create_instance(
    _this: *mut c_void,
    outer: *mut c_void,
    interface: *const Guid,
    out: *mut *mut c_void,
) -> HResult {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: `out` is writable, by COM's contract.
    unsafe { *out = ptr::null_mut() };
    if !outer.is_null() {
        return CLASS_E_NOAGGREGATION;
    }
    let provider = Provider::create();
    // SAFETY: the provider was just created, with one reference, which the release below gives
    // back: it then lives on with the reference the query took, or goes.
    unsafe {
        let result = provider_query_interface::<{ offset_of!(Provider, initialize) }>(
            ptr::from_ref(&(*provider).initialize).cast_mut().cast(),
            interface,
            out,
        );
        Provider::release(provider);
        result
    }
}

unsafe extern "system" fn lock_server(_this: *mut c_void, lock: i32) -> HResult {
    if lock != 0 {
        MODULE.fetch_add(1, Ordering::AcqRel);
    } else {
        MODULE.fetch_sub(1, Ordering::AcqRel);
    }
    S_OK
}

/// A thumbnail provider: one document's preview.
#[repr(C)]
struct Provider {
    /// `IInitializeWithStream`, which is also its `IUnknown`: a pointer to this field.
    initialize: &'static InitializeVtbl,
    /// `IThumbnailProvider`: a pointer to this field.
    thumbnail: &'static ThumbnailVtbl,
    references: AtomicU32,
    /// The document's preview, or why there is none; `None` before `Initialize`.
    preview: Mutex<Option<Result<Vec<u8>, ThumbnailError>>>,
}

const INITIALIZE: usize = offset_of!(Provider, initialize);
const THUMBNAIL: usize = offset_of!(Provider, thumbnail);

static INITIALIZE_VTBL: InitializeVtbl = InitializeVtbl {
    query_interface: provider_query_interface::<INITIALIZE>,
    add_ref: provider_add_ref::<INITIALIZE>,
    release: provider_release::<INITIALIZE>,
    initialize,
};

static THUMBNAIL_VTBL: ThumbnailVtbl = ThumbnailVtbl {
    query_interface: provider_query_interface::<THUMBNAIL>,
    add_ref: provider_add_ref::<THUMBNAIL>,
    release: provider_release::<THUMBNAIL>,
    get_thumbnail,
};

impl Provider {
    /// A new provider with one reference.
    fn create() -> *mut Self {
        MODULE.fetch_add(1, Ordering::AcqRel);
        Box::into_raw(Box::new(Self {
            initialize: &INITIALIZE_VTBL,
            thumbnail: &THUMBNAIL_VTBL,
            references: AtomicU32::new(1),
            preview: Mutex::new(None),
        }))
    }

    /// The provider whose field at `offset` `this` points at.
    ///
    /// # Safety
    ///
    /// `this` is an interface pointer of a live provider, the address of its field at
    /// `offset`.
    unsafe fn of<'a>(this: *mut c_void, offset: usize) -> &'a Self {
        // SAFETY: by the contract, stepping back by the field's offset gives the provider,
        // alive while its caller holds a reference.
        unsafe { &*this.byte_sub(offset).cast::<Self>() }
    }

    /// Drops a reference, and the provider with the last.
    ///
    /// # Safety
    ///
    /// `provider` is live and the caller owns the reference it gives back.
    unsafe fn release(provider: *const Self) -> u32 {
        // SAFETY: live, by the contract.
        let left = unsafe { (*provider).references.fetch_sub(1, Ordering::Release) } - 1;
        if left == 0 {
            // Every other use of the provider happened before this point.
            fence(Ordering::Acquire);
            // SAFETY: the last reference is gone: nothing uses the box any more.
            drop(unsafe { Box::from_raw(provider.cast_mut()) });
            MODULE.fetch_sub(1, Ordering::AcqRel);
        }
        left
    }
}

unsafe extern "system" fn provider_query_interface<const FIELD: usize>(
    this: *mut c_void,
    interface: *const Guid,
    out: *mut *mut c_void,
) -> HResult {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: `out` is writable, by COM's contract.
    unsafe { *out = ptr::null_mut() };
    if interface.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: COM calls through an interface pointer of a live provider, at `FIELD`, and
    // `interface` points at a GUID.
    let (provider, interface) = unsafe { (Provider::of(this, FIELD), &*interface) };
    let field = if *interface == IID_IUNKNOWN || *interface == IID_IINITIALIZEWITHSTREAM {
        ptr::from_ref(&provider.initialize).cast::<c_void>()
    } else if *interface == IID_ITHUMBNAILPROVIDER {
        ptr::from_ref(&provider.thumbnail).cast::<c_void>()
    } else {
        return E_NOINTERFACE;
    };
    provider.references.fetch_add(1, Ordering::Relaxed);
    // SAFETY: `out` is writable.
    unsafe { *out = field.cast_mut() };
    S_OK
}

unsafe extern "system" fn provider_add_ref<const FIELD: usize>(this: *mut c_void) -> u32 {
    // SAFETY: COM calls through an interface pointer of a live provider, at `FIELD`.
    let provider = unsafe { Provider::of(this, FIELD) };
    provider.references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn provider_release<const FIELD: usize>(this: *mut c_void) -> u32 {
    // SAFETY: COM calls through an interface pointer of a live provider, at `FIELD`, and gives
    // back a reference it owns.
    unsafe { Provider::release(Provider::of(this, FIELD)) }
}

unsafe extern "system" fn initialize(
    this: *mut c_void,
    stream: *mut Stream,
    _mode: u32,
) -> HResult {
    if stream.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: COM calls through the provider's `IInitializeWithStream` pointer.
    let provider = unsafe { Provider::of(this, INITIALIZE) };
    let Ok(mut preview) = provider.preview.lock() else {
        return E_UNEXPECTED;
    };
    if preview.is_some() {
        return ALREADY_INITIALIZED;
    }
    // The stream is read now, during this call, and not kept.
    let read = catch_unwind(AssertUnwindSafe(|| {
        crate::preview(&mut StreamReader(stream))
    }));
    match read {
        Ok(result) => {
            *preview = Some(result);
            S_OK
        }
        Err(_) => E_FAIL,
    }
}

unsafe extern "system" fn get_thumbnail(
    this: *mut c_void,
    side: u32,
    bitmap: *mut Hbitmap,
    alpha: *mut u32,
) -> HResult {
    if bitmap.is_null() || alpha.is_null() {
        return E_POINTER;
    }
    // SAFETY: both are writable, by COM's contract.
    unsafe {
        *bitmap = ptr::null_mut();
        *alpha = 0;
    }
    // SAFETY: COM calls through the provider's `IThumbnailProvider` pointer.
    let provider = unsafe { Provider::of(this, THUMBNAIL) };
    let Ok(preview) = provider.preview.lock() else {
        return E_UNEXPECTED;
    };
    let Some(preview) = preview.as_ref() else {
        return E_UNEXPECTED;
    };
    let Ok(png) = preview else {
        return E_FAIL;
    };
    let drawn = catch_unwind(AssertUnwindSafe(|| crate::thumbnail(png, side)));
    let Ok(Ok(thumbnail)) = drawn else {
        return E_FAIL;
    };
    let Some(handle) = dib(&thumbnail) else {
        return E_FAIL;
    };
    // SAFETY: both are writable, by COM's contract.
    unsafe {
        *bitmap = handle;
        *alpha = WTSAT_ARGB;
    }
    S_OK
}

/// A top-down 32-bit DIB section holding `thumbnail`; its owner deletes it.
fn dib(thumbnail: &Thumbnail) -> Option<Hbitmap> {
    let width = i32::try_from(thumbnail.width).ok()?;
    let height = i32::try_from(thumbnail.height).ok()?;
    if usize::try_from(u64::from(thumbnail.width) * u64::from(thumbnail.height) * 4).ok()
        != Some(thumbnail.bgra.len())
    {
        return None;
    }
    let info = BitmapInfo {
        header: BitmapInfoHeader {
            size: u32::try_from(size_of::<BitmapInfoHeader>()).ok()?,
            width,
            // Negative: rows top down.
            height: -height,
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_pels_per_meter: 0,
            y_pels_per_meter: 0,
            clr_used: 0,
            clr_important: 0,
        },
        colors: [0],
    };
    let mut bits = ptr::null_mut();
    // SAFETY: `info` describes a 32-bit bitmap without a palette; no device context or file
    // mapping is given; `bits` receives the pixels' address.
    let handle = unsafe {
        CreateDIBSection(
            ptr::null_mut(),
            &raw const info,
            0,
            &raw mut bits,
            ptr::null_mut(),
            0,
        )
    };
    if handle.is_null() {
        return None;
    }
    if bits.is_null() {
        // SAFETY: the handle was just created and is not used elsewhere.
        unsafe { DeleteObject(handle) };
        return None;
    }
    // SAFETY: a 32-bit DIB section's rows are `4 · width` bytes, without padding: its pixels
    // are as many bytes as `bgra`, which was checked above.
    unsafe {
        ptr::copy_nonoverlapping(
            thumbnail.bgra.as_ptr(),
            bits.cast::<u8>(),
            thumbnail.bgra.len(),
        );
    }
    Some(handle)
}

/// The stream Explorer hands to `Initialize`, read as a file during that call.
struct StreamReader(*mut Stream);

impl Read for StreamReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut read = 0_u32;
        // SAFETY: the stream is alive during the call to `Initialize` that made this reader;
        // `buffer` holds `len` writable bytes and `read` receives their count.
        let result = unsafe {
            ((*(*self.0).vtbl).read)(self.0, buffer.as_mut_ptr().cast(), len, &raw mut read)
        };
        if result < 0 {
            return Err(io::Error::other(format!(
                "IStream::Read failed ({result:#010x})"
            )));
        }
        Ok(usize::try_from(read).unwrap_or(0).min(buffer.len()))
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (offset, origin) = match to {
            SeekFrom::Start(offset) => (i64::try_from(offset).map_err(io::Error::other)?, SEEK_SET),
            SeekFrom::Current(offset) => (offset, SEEK_CUR),
            SeekFrom::End(offset) => (offset, SEEK_END),
        };
        let mut position = 0_u64;
        // SAFETY: the stream is alive during the call to `Initialize` that made this reader,
        // and `position` receives the new position.
        let result = unsafe { ((*(*self.0).vtbl).seek)(self.0, offset, origin, &raw mut position) };
        if result < 0 {
            return Err(io::Error::other(format!(
                "IStream::Seek failed ({result:#010x})"
            )));
        }
        Ok(position)
    }
}

#[cfg(test)]
#[allow(
    clippy::borrow_as_ptr,
    reason = "the tests call the server's functions as C callers do, with references to locals"
)]
mod tests {
    use core::ptr::NonNull;

    use super::*;

    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn SHCreateMemStream(init: *const u8, len: u32) -> *mut Stream;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetObjectW(object: *mut c_void, size: i32, out: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct Bitmap {
        kind: i32,
        width: i32,
        height: i32,
        width_bytes: i32,
        planes: u16,
        bits_pixel: u16,
        bits: *mut c_void,
    }

    /// The tests share the module's count: one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn guid_text(guid: &Guid) -> String {
        let d = guid.data4;
        format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            guid.data1, guid.data2, guid.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }

    /// A document whose preview is 8 × 4 pixels, orange, or none.
    fn document(preview: bool) -> Vec<u8> {
        let (document, _) = koebi_doc::ops::new_document().unwrap();
        let preview =
            preview.then(|| koebi_image::encode_png(8, 4, &[255, 128, 0, 255].repeat(32)).unwrap());
        koebi_doc::file::write(&koebi_doc::file::DocumentFile {
            document,
            preview,
            ..koebi_doc::file::DocumentFile::default()
        })
    }

    /// A memory stream over `bytes`, with one reference.
    fn stream(bytes: &[u8]) -> *mut Stream {
        // SAFETY: the bytes are copied into the stream.
        let stream =
            unsafe { SHCreateMemStream(bytes.as_ptr(), u32::try_from(bytes.len()).unwrap()) };
        assert!(!stream.is_null());
        stream
    }

    fn release_stream(stream: *mut Stream) {
        // SAFETY: the stream is live and this gives back the test's reference.
        unsafe { ((*(*stream).vtbl).release)(stream) };
    }

    /// The interface a call that succeeded wrote to `pointer`, checked: never null.
    fn live(pointer: *mut c_void) -> NonNull<c_void> {
        NonNull::new(pointer).expect("the call gave an interface")
    }

    /// The table an interface leads to.
    ///
    /// # Safety
    ///
    /// `interface` is a live interface whose table is a `T`.
    unsafe fn table<'a, T>(interface: NonNull<c_void>) -> &'a T {
        // SAFETY: a live interface starts with the address of its table, which is a `T`, by the
        // contract; both outlive the test's use.
        unsafe { interface.cast::<NonNull<T>>().as_ref().as_ref() }
    }

    /// A new provider, as `IThumbnailProvider`, created through the server's exports.
    fn provider() -> *mut c_void {
        let mut factory = ptr::null_mut();
        // SAFETY: the GUIDs are valid and `factory` is writable.
        let result =
            unsafe { DllGetClassObject(&CLSID_PROVIDER, &IID_ICLASSFACTORY, &mut factory) };
        assert_eq!(result, S_OK);
        // SAFETY: the factory is a live `IClassFactory`.
        let factory_table = unsafe { table::<ClassFactoryVtbl>(live(factory)) };
        let mut provider = ptr::null_mut();
        // SAFETY: as Explorer calls it: no outer object, a valid GUID, a writable pointer.
        let result = unsafe {
            (factory_table.create_instance)(
                factory,
                ptr::null_mut(),
                &IID_ITHUMBNAILPROVIDER,
                &mut provider,
            )
        };
        assert_eq!(result, S_OK);
        // SAFETY: gives back the reference DllGetClassObject gave.
        unsafe { (factory_table.release)(factory) };
        provider
    }

    #[test]
    fn the_class_id_is_the_one_koebi_registers() {
        assert_eq!(guid_text(&CLSID_PROVIDER), crate::CLSID);
        assert_eq!(
            guid_text(&IID_ITHUMBNAILPROVIDER),
            "{E357FCCD-A995-4576-B01F-234630154E96}"
        );
    }

    #[test]
    fn explorer_gets_the_thumbnail_of_a_document() {
        let _serial = SERIAL.lock().unwrap();
        let thumbnails = provider();
        // SAFETY: a live `IThumbnailProvider`.
        let thumbnail_table = unsafe { table::<ThumbnailVtbl>(live(thumbnails)) };
        let mut initializer = ptr::null_mut();
        // SAFETY: valid GUID, writable pointer.
        let result = unsafe {
            (thumbnail_table.query_interface)(
                thumbnails,
                &IID_IINITIALIZEWITHSTREAM,
                &mut initializer,
            )
        };
        assert_eq!(result, S_OK);
        // SAFETY: a live `IInitializeWithStream`.
        let initialize_table = unsafe { table::<InitializeVtbl>(live(initializer)) };
        let (mut bitmap, mut alpha) = (ptr::null_mut(), 0_u32);
        // Not initialized yet.
        // SAFETY: writable outputs.
        let result =
            unsafe { (thumbnail_table.get_thumbnail)(thumbnails, 4, &mut bitmap, &mut alpha) };
        assert_eq!(result, E_UNEXPECTED);
        let bytes = document(true);
        let stream = stream(&bytes);
        // SAFETY: a live stream.
        let result = unsafe { (initialize_table.initialize)(initializer, stream, 0) };
        assert_eq!(result, S_OK);
        // SAFETY: a live stream.
        let again = unsafe { (initialize_table.initialize)(initializer, stream, 0) };
        assert_eq!(again, ALREADY_INITIALIZED);
        release_stream(stream);
        // SAFETY: writable outputs.
        let result =
            unsafe { (thumbnail_table.get_thumbnail)(thumbnails, 4, &mut bitmap, &mut alpha) };
        assert_eq!(result, S_OK);
        assert_eq!(alpha, WTSAT_ARGB);
        let mut object = Bitmap {
            kind: 0,
            width: 0,
            height: 0,
            width_bytes: 0,
            planes: 0,
            bits_pixel: 0,
            bits: ptr::null_mut(),
        };
        let size = i32::try_from(size_of::<Bitmap>()).unwrap();
        // SAFETY: a bitmap handle, and room for its description.
        let written = unsafe { GetObjectW(bitmap, size, (&raw mut object).cast()) };
        assert_eq!(written, size);
        assert_eq!((object.width, object.height.abs()), (4, 2));
        assert_eq!(object.bits_pixel, 32);
        // SAFETY: a DIB section's pixels, 4 × 2 of four bytes.
        let pixels = unsafe { core::slice::from_raw_parts(object.bits.cast::<u8>(), 32) };
        assert_eq!(&pixels[..4], &[0, 128, 255, 255]);
        // SAFETY: the bitmap is the caller's to delete.
        assert_ne!(unsafe { DeleteObject(bitmap) }, 0);
        // SAFETY: gives back the two references taken.
        unsafe {
            assert_eq!((initialize_table.release)(initializer), 1);
            assert_eq!((thumbnail_table.release)(thumbnails), 0);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    #[test]
    fn a_document_without_a_preview_gives_no_thumbnail() {
        let _serial = SERIAL.lock().unwrap();
        for bytes in [document(false), b"not a document".to_vec()] {
            let thumbnails = provider();
            // SAFETY: a live `IThumbnailProvider`.
            let thumbnail_table = unsafe { table::<ThumbnailVtbl>(live(thumbnails)) };
            let mut initializer = ptr::null_mut();
            // SAFETY: valid GUID, writable pointer.
            unsafe {
                (thumbnail_table.query_interface)(
                    thumbnails,
                    &IID_IINITIALIZEWITHSTREAM,
                    &mut initializer,
                );
            }
            // SAFETY: a live `IInitializeWithStream`.
            let initialize_table = unsafe { table::<InitializeVtbl>(live(initializer)) };
            let stream = stream(&bytes);
            // SAFETY: a live stream.
            let result = unsafe { (initialize_table.initialize)(initializer, stream, 0) };
            assert_eq!(result, S_OK);
            release_stream(stream);
            let (mut bitmap, mut alpha) = (ptr::null_mut(), 0_u32);
            // SAFETY: writable outputs.
            let result =
                unsafe { (thumbnail_table.get_thumbnail)(thumbnails, 64, &mut bitmap, &mut alpha) };
            assert_eq!(result, E_FAIL);
            assert!(bitmap.is_null());
            // SAFETY: gives back the two references taken.
            unsafe {
                (initialize_table.release)(initializer);
                (thumbnail_table.release)(thumbnails);
            }
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }

    #[test]
    fn unknown_classes_interfaces_and_aggregation_are_refused() {
        let _serial = SERIAL.lock().unwrap();
        let mut out = ptr::dangling_mut::<c_void>();
        // SAFETY: valid GUIDs, a writable pointer.
        let result = unsafe { DllGetClassObject(&IID_IUNKNOWN, &IID_ICLASSFACTORY, &mut out) };
        assert_eq!(result, CLASS_E_CLASSNOTAVAILABLE);
        assert!(out.is_null());
        // SAFETY: valid GUIDs, a writable pointer.
        let result =
            unsafe { DllGetClassObject(&CLSID_PROVIDER, &IID_ITHUMBNAILPROVIDER, &mut out) };
        assert_eq!(result, E_NOINTERFACE);
        // SAFETY: a null output is refused, not written.
        let result =
            unsafe { DllGetClassObject(&CLSID_PROVIDER, &IID_ICLASSFACTORY, ptr::null_mut()) };
        assert_eq!(result, E_POINTER);

        let mut factory = ptr::null_mut();
        // SAFETY: valid GUIDs, a writable pointer.
        unsafe { DllGetClassObject(&CLSID_PROVIDER, &IID_IUNKNOWN, &mut factory) };
        // SAFETY: a live `IClassFactory`.
        let factory_table = unsafe { table::<ClassFactoryVtbl>(live(factory)) };
        let mut created = ptr::null_mut();
        let outer = ptr::dangling_mut::<c_void>();
        // SAFETY: an outer object is refused before it is used.
        let result =
            unsafe { (factory_table.create_instance)(factory, outer, &IID_IUNKNOWN, &mut created) };
        assert_eq!(result, CLASS_E_NOAGGREGATION);
        // SAFETY: valid GUID, writable pointer.
        let result = unsafe {
            (factory_table.create_instance)(
                factory,
                ptr::null_mut(),
                &IID_ICLASSFACTORY,
                &mut created,
            )
        };
        assert_eq!(result, E_NOINTERFACE);
        assert!(created.is_null());
        // Locked, the server stays.
        // SAFETY: the factory is live.
        unsafe { (factory_table.lock_server)(factory, 1) };
        // SAFETY: gives back the factory's reference.
        unsafe { (factory_table.release)(factory) };
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        // SAFETY: the factory is static.
        unsafe { (factory_table.lock_server)(factory, 0) };
        assert_eq!(DllCanUnloadNow(), S_OK);

        // A provider's interfaces share one identity.
        let thumbnails = provider();
        // SAFETY: a live `IThumbnailProvider`.
        let thumbnail_table = unsafe { table::<ThumbnailVtbl>(live(thumbnails)) };
        let (mut unknown, mut initializer, mut nothing) =
            (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        // SAFETY: valid GUIDs, writable pointers.
        unsafe {
            (thumbnail_table.query_interface)(thumbnails, &IID_IUNKNOWN, &mut unknown);
            (thumbnail_table.query_interface)(
                thumbnails,
                &IID_IINITIALIZEWITHSTREAM,
                &mut initializer,
            );
            let refused =
                (thumbnail_table.query_interface)(thumbnails, &IID_ICLASSFACTORY, &mut nothing);
            assert_eq!(refused, E_NOINTERFACE);
        }
        assert_eq!(unknown, initializer);
        assert!(nothing.is_null());
        // Each reference goes back through its own interface.
        // SAFETY: `unknown` and `initializer` are live `IInitializeWithStream` pointers.
        let initialize_table = unsafe { table::<InitializeVtbl>(live(initializer)) };
        // SAFETY: gives back the three references taken.
        unsafe {
            assert_eq!((initialize_table.release)(unknown), 2);
            assert_eq!((initialize_table.release)(initializer), 1);
            assert_eq!((thumbnail_table.release)(thumbnails), 0);
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
}
