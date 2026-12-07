//! Windows: the types of documents an application opens, registered for the current user.
//!
//! Explorer learns a type from keys under `HKEY_CURRENT_USER\Software\Classes`, which need no
//! administrator rights ([ADR 0031](../../../docs/adr/0031-koebi-document-file.md)):
//!
//! - `.<extension>`: the type's programmatic identifier (`ProgID`) as its default value, its MIME
//!   type as `Content Type`, and the `ProgID` under `OpenWithProgids`, so that *Open with* lists
//!   the application even when another one is the default;
//! - `<ProgID>`: the type's name, its icon (`DefaultIcon`, a resource of the executable) and the
//!   command that opens a document (`shell\open\command`);
//! - with a thumbnail provider, `CLSID\<class id>\InprocServer32` naming its DLL (in the
//!   apartment threading model), and `.<extension>\ShellEx\<IThumbnailProvider>` naming its
//!   class id: Explorer then draws the documents' thumbnails with it.
//!
//! [`register_document_type`] writes only the values that differ, so that it can run at each
//! launch: the executable that ran last opens the documents. [`unregister_document_type`]
//! removes what registration wrote and leaves what other applications wrote. Either tells
//! Explorer when something changed, which then redraws its icons.
//!
//! The registry functions of `advapi32` and `SHChangeNotify` of `shell32` are called directly
//! (the FFI glue of rule 4 in CLAUDE.md). Tests work on a private hive loaded from a scratch file
//! (`RegLoadAppKeyW`), never on the user's registry.

use core::ffi::c_void;
use core::ptr;
use std::path::Path;

use crate::PlatformError;

/// A registry key handle (`HKEY`).
type Hkey = *mut c_void;

/// `HKEY_CURRENT_USER`, a predefined key: `(HKEY)(ULONG_PTR)(LONG)0x80000001`.
fn current_user() -> Hkey {
    ptr::without_provenance_mut((-2_147_483_647_isize).cast_unsigned())
}

const ERROR_SUCCESS: i32 = 0;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_MORE_DATA: i32 = 234;
const KEY_READ: u32 = 0x0002_0019;
const KEY_WRITE: u32 = 0x0002_0006;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const SHCNF_IDLIST: u32 = 0;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        key: Hkey,
        sub_key: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        security: *const c_void,
        result: *mut Hkey,
        disposition: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        key: Hkey,
        sub_key: *const u16,
        options: u32,
        access: u32,
        result: *mut Hkey,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        size: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
    fn RegDeleteValueW(key: Hkey, name: *const u16) -> i32;
    fn RegDeleteKeyW(key: Hkey, sub_key: *const u16) -> i32;
    fn RegDeleteTreeW(key: Hkey, sub_key: *const u16) -> i32;
    fn RegQueryInfoKeyW(
        key: Hkey,
        class: *mut u16,
        class_len: *mut u32,
        reserved: *mut u32,
        sub_keys: *mut u32,
        max_sub_key_len: *mut u32,
        max_class_len: *mut u32,
        values: *mut u32,
        max_value_name_len: *mut u32,
        max_value_len: *mut u32,
        security_len: *mut u32,
        last_write: *mut c_void,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(event: i32, flags: u32, item1: *const c_void, item2: *const c_void);
}

/// A type of document an application opens, as Explorer knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocumentType<'a> {
    /// The extension of its files, without the dot: `koebi`.
    pub extension: &'a str,
    /// Its programmatic identifier, `Vendor.Application.Type`: `Kolosta.Koebi.Document`.
    pub prog_id: &'a str,
    /// What Explorer calls it: `Koebi Document`.
    pub name: &'a str,
    /// Its MIME type: `application/x-koebi`.
    pub mime_type: &'a str,
    /// The number of its icon's group among the executable's resources.
    pub icon: u16,
    /// The COM server drawing its documents' thumbnails, if it has one.
    pub thumbnails: Option<ThumbnailProvider<'a>>,
}

/// A COM in-process server drawing the thumbnails of a type's documents in Explorer
/// (`IThumbnailProvider`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbnailProvider<'a> {
    /// Its class id, as the registry writes it: `{8B54E760-…}`.
    pub clsid: &'a str,
    /// What the registry names it.
    pub name: &'a str,
    /// Its DLL. `None` when there is none to register: a registration made before is removed.
    pub library: Option<&'a Path>,
}

/// The interface id of `IThumbnailProvider`, the `ShellEx` key naming a type's thumbnailer.
const THUMBNAIL_HANDLER: &str = "{e357fccd-a995-4576-b01f-234630154e96}";

/// Makes `executable` open the documents of `document_type` for the current user, shown with
/// its icon. Only the values that differ are written; returns whether any did, in which case
/// Explorer is told.
///
/// # Errors
///
/// A registry call failing, with the system's message.
pub fn register_document_type(
    document_type: &DocumentType<'_>,
    executable: &Path,
) -> Result<bool, PlatformError> {
    let classes = Key::classes()?;
    let changed = register_in(&classes, document_type, &executable.to_string_lossy())?;
    if changed {
        notify();
    }
    Ok(changed)
}

/// Removes what [`register_document_type`] wrote for `document_type`, and leaves what other
/// applications wrote for its extension. Returns whether anything was removed, in which case
/// Explorer is told.
///
/// # Errors
///
/// A registry call failing, with the system's message.
pub fn unregister_document_type(document_type: &DocumentType<'_>) -> Result<bool, PlatformError> {
    let classes = Key::classes()?;
    let changed = unregister_in(&classes, document_type)?;
    if changed {
        notify();
    }
    Ok(changed)
}

/// Tells Explorer that file types changed.
fn notify() {
    // SAFETY: SHCNE_ASSOCCHANGED takes no items; null pointers are what it expects.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ptr::null(), ptr::null()) };
}

/// The command that opens a document: the executable, quoted, then the document.
fn open_command(executable: &str) -> String {
    format!("\"{executable}\" \"%1\"")
}

/// The icon of the type: the resource numbered `icon` of the executable (a negative index names
/// a resource by its number).
fn default_icon(executable: &str, icon: u16) -> String {
    format!("{executable},-{icon}")
}

fn register_in(
    root: &Key,
    document_type: &DocumentType<'_>,
    executable: &str,
) -> Result<bool, PlatformError> {
    let mut changed = false;
    let extension = root.create(&format!(".{}", document_type.extension))?;
    changed |= extension.set_string(None, document_type.prog_id)?;
    changed |= extension.set_string(Some("Content Type"), document_type.mime_type)?;
    changed |= extension
        .create("OpenWithProgids")?
        .set_string(Some(document_type.prog_id), "")?;
    let class = root.create(document_type.prog_id)?;
    changed |= class.set_string(None, document_type.name)?;
    changed |= class
        .create("DefaultIcon")?
        .set_string(None, &default_icon(executable, document_type.icon))?;
    changed |= class
        .create("shell\\open\\command")?
        .set_string(None, &open_command(executable))?;
    if let Some(provider) = document_type.thumbnails {
        changed |= match provider.library {
            Some(library) => register_thumbnails(root, &extension, &provider, library)?,
            None => forget_thumbnails(root, &extension, &provider)?,
        };
    }
    Ok(changed)
}

/// Registers the thumbnail `provider`, its DLL `library`, for the type `extension`.
fn register_thumbnails(
    root: &Key,
    extension: &Key,
    provider: &ThumbnailProvider<'_>,
    library: &Path,
) -> Result<bool, PlatformError> {
    let mut changed = false;
    let class = root.create(&format!("CLSID\\{}", provider.clsid))?;
    changed |= class.set_string(None, provider.name)?;
    let server = class.create("InprocServer32")?;
    changed |= server.set_string(None, &library.to_string_lossy())?;
    changed |= server.set_string(Some("ThreadingModel"), "Apartment")?;
    changed |= extension
        .create(&format!("ShellEx\\{THUMBNAIL_HANDLER}"))?
        .set_string(None, provider.clsid)?;
    Ok(changed)
}

/// Removes the thumbnail `provider`'s class, and its place as the thumbnailer of the type
/// `extension` unless another provider took it.
fn forget_thumbnails(
    root: &Key,
    extension: &Key,
    provider: &ThumbnailProvider<'_>,
) -> Result<bool, PlatformError> {
    let mut changed = root.delete_tree(&format!("CLSID\\{}", provider.clsid))?;
    let handler = format!("ShellEx\\{THUMBNAIL_HANDLER}");
    let ours = match extension.open(&handler)? {
        Some(key) => key.string(None)?.as_deref() == Some(provider.clsid),
        None => false,
    };
    if ours {
        changed |= extension.delete_tree(&handler)?;
    }
    if let Some(shell) = extension.open("ShellEx")?
        && shell.is_empty()?
    {
        drop(shell);
        extension.delete_key("ShellEx")?;
    }
    Ok(changed)
}

fn unregister_in(root: &Key, document_type: &DocumentType<'_>) -> Result<bool, PlatformError> {
    let mut changed = root.delete_tree(document_type.prog_id)?;
    let name = format!(".{}", document_type.extension);
    let Some(extension) = root.open(&name)? else {
        if let Some(provider) = document_type.thumbnails {
            changed |= root.delete_tree(&format!("CLSID\\{}", provider.clsid))?;
        }
        return Ok(changed);
    };
    if let Some(provider) = document_type.thumbnails {
        changed |= forget_thumbnails(root, &extension, &provider)?;
    }
    if extension.string(None)?.as_deref() == Some(document_type.prog_id) {
        changed |= extension.delete_value(None)?;
    }
    if extension.string(Some("Content Type"))?.as_deref() == Some(document_type.mime_type) {
        changed |= extension.delete_value(Some("Content Type"))?;
    }
    if let Some(programs) = extension.open("OpenWithProgids")? {
        changed |= programs.delete_value(Some(document_type.prog_id))?;
        if programs.is_empty()? {
            drop(programs);
            extension.delete_key("OpenWithProgids")?;
        }
    }
    if extension.is_empty()? {
        drop(extension);
        root.delete_key(&name)?;
    }
    Ok(changed)
}

/// `text` in UTF-16, ended by a NUL, as the registry functions take it.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The error of the registry function `context` returning `status`.
fn error(context: &'static str, status: i32) -> PlatformError {
    PlatformError::new(
        context,
        std::io::Error::from_raw_os_error(status).to_string(),
    )
}

/// An open registry key, closed when dropped.
struct Key(Hkey);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle is open (every `Key` holds a key it opened) and closed once, here.
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    /// `HKEY_CURRENT_USER\Software\Classes`, created if needed.
    fn classes() -> Result<Self, PlatformError> {
        create(current_user(), "Software\\Classes")
    }

    /// The sub-key `path`, created if needed.
    fn create(&self, path: &str) -> Result<Self, PlatformError> {
        create(self.0, path)
    }

    /// The sub-key `path`, if it exists.
    fn open(&self, path: &str) -> Result<Option<Self>, PlatformError> {
        let path = wide(path);
        let mut key = ptr::null_mut();
        // SAFETY: `self.0` is open, `path` is NUL-terminated and `key` receives the handle.
        let status =
            unsafe { RegOpenKeyExW(self.0, path.as_ptr(), 0, KEY_READ | KEY_WRITE, &raw mut key) };
        match status {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            status => Err(error("RegOpenKeyExW", status)),
        }
    }

    /// The string value `name` (the default value for `None`), if there is one.
    fn string(&self, name: Option<&str>) -> Result<Option<String>, PlatformError> {
        let name = name.map(wide);
        let name = name.as_ref().map_or(ptr::null(), Vec::as_ptr);
        let mut data: Vec<u16> = Vec::new();
        // The value may grow between asking its size and reading it: a few tries.
        for _ in 0..4 {
            let mut kind = 0_u32;
            let mut size = u32::try_from(data.len() * 2).unwrap_or(u32::MAX);
            let buffer = if data.is_empty() {
                ptr::null_mut()
            } else {
                data.as_mut_ptr().cast::<u8>()
            };
            // SAFETY: `self.0` is open; `name` is null or NUL-terminated; `buffer` is null or
            // holds `size` writable bytes.
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    name,
                    ptr::null_mut(),
                    &raw mut kind,
                    buffer,
                    &raw mut size,
                )
            };
            match status {
                ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_SUCCESS if !buffer.is_null() || size == 0 => {
                    if kind != REG_SZ && kind != REG_EXPAND_SZ {
                        return Ok(None);
                    }
                    data.truncate(size as usize / 2);
                    while data.last() == Some(&0) {
                        data.pop();
                    }
                    return Ok(Some(String::from_utf16_lossy(&data)));
                }
                ERROR_SUCCESS | ERROR_MORE_DATA => {
                    data = vec![0; (size as usize).div_ceil(2) + 1];
                }
                status => return Err(error("RegQueryValueExW", status)),
            }
        }
        Err(PlatformError::new(
            "RegQueryValueExW",
            "the value kept changing while it was read",
        ))
    }

    /// Sets the string value `name` (the default value for `None`) to `value`, unless it holds
    /// it already. Returns whether it was written.
    fn set_string(&self, name: Option<&str>, value: &str) -> Result<bool, PlatformError> {
        if self.string(name)?.as_deref() == Some(value) {
            return Ok(false);
        }
        let name = name.map(wide);
        let name = name.as_ref().map_or(ptr::null(), Vec::as_ptr);
        let value = wide(value);
        let size = u32::try_from(value.len() * 2)
            .map_err(|_| PlatformError::new("RegSetValueExW", "the value is too long"))?;
        // SAFETY: `self.0` is open; `name` is null or NUL-terminated; `value` holds `size` bytes,
        // its NUL included, as REG_SZ wants.
        let status =
            unsafe { RegSetValueExW(self.0, name, 0, REG_SZ, value.as_ptr().cast::<u8>(), size) };
        if status == ERROR_SUCCESS {
            Ok(true)
        } else {
            Err(error("RegSetValueExW", status))
        }
    }

    /// Deletes the value `name` (the default value for `None`); returns whether it existed.
    fn delete_value(&self, name: Option<&str>) -> Result<bool, PlatformError> {
        let name = name.map(wide);
        let name = name.as_ref().map_or(ptr::null(), Vec::as_ptr);
        // SAFETY: `self.0` is open and `name` is null or NUL-terminated.
        match unsafe { RegDeleteValueW(self.0, name) } {
            ERROR_SUCCESS => Ok(true),
            ERROR_FILE_NOT_FOUND => Ok(false),
            status => Err(error("RegDeleteValueW", status)),
        }
    }

    /// Deletes the sub-key `path` and everything under it; returns whether it existed.
    fn delete_tree(&self, path: &str) -> Result<bool, PlatformError> {
        let path = wide(path);
        // SAFETY: `self.0` is open and `path` is NUL-terminated (and not empty: an empty path
        // would empty `self` instead).
        match unsafe { RegDeleteTreeW(self.0, path.as_ptr()) } {
            ERROR_SUCCESS => Ok(true),
            ERROR_FILE_NOT_FOUND => Ok(false),
            status => Err(error("RegDeleteTreeW", status)),
        }
    }

    /// Deletes the sub-key `path`, which has no sub-keys.
    fn delete_key(&self, path: &str) -> Result<(), PlatformError> {
        let path = wide(path);
        // SAFETY: `self.0` is open and `path` is NUL-terminated.
        match unsafe { RegDeleteKeyW(self.0, path.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            status => Err(error("RegDeleteKeyW", status)),
        }
    }

    /// Whether the key has neither sub-keys nor values.
    fn is_empty(&self) -> Result<bool, PlatformError> {
        let (mut keys, mut values) = (0_u32, 0_u32);
        let null: *mut c_void = ptr::null_mut();
        // SAFETY: `self.0` is open; the counts are written to live locals and every other
        // output is null, which the function allows.
        let status = unsafe {
            RegQueryInfoKeyW(
                self.0,
                null.cast(),
                null.cast(),
                null.cast(),
                &raw mut keys,
                null.cast(),
                null.cast(),
                &raw mut values,
                null.cast(),
                null.cast(),
                null.cast(),
                null,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(keys == 0 && values == 0)
        } else {
            Err(error("RegQueryInfoKeyW", status))
        }
    }
}

/// The sub-key `path` of the open key `parent`, created if needed.
fn create(parent: Hkey, path: &str) -> Result<Key, PlatformError> {
    let path = wide(path);
    let mut key = ptr::null_mut();
    // SAFETY: `parent` is open or predefined, `path` is NUL-terminated, the class and security
    // attributes may be null, and `key` receives the handle.
    let status = unsafe {
        RegCreateKeyExW(
            parent,
            path.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_READ | KEY_WRITE,
            ptr::null(),
            &raw mut key,
            ptr::null_mut(),
        )
    };
    if status == ERROR_SUCCESS {
        Ok(Key(key))
    } else {
        Err(error("RegCreateKeyExW", status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegLoadAppKeyW(
            file: *const u16,
            result: *mut Hkey,
            access: u32,
            options: u32,
            reserved: u32,
        ) -> i32;
    }

    const KOEBI: DocumentType<'static> = DocumentType {
        extension: "koebi",
        prog_id: "Kolosta.Koebi.Document",
        name: "Koebi Document",
        mime_type: "application/x-koebi",
        icon: 2,
        thumbnails: None,
    };

    const CLSID: &str = "{8B54E760-531A-4E5B-87A1-D0F6D18DDB26}";

    /// Koebi's type with its thumbnail provider, its DLL at `library`.
    fn with_thumbnails(library: Option<&Path>) -> DocumentType<'_> {
        DocumentType {
            thumbnails: Some(ThumbnailProvider {
                clsid: CLSID,
                name: "Koebi thumbnail provider",
                library,
            }),
            ..KOEBI
        }
    }

    /// A private registry hive in a scratch file, removed with it.
    struct Hive {
        root: Option<Key>,
        dir: std::path::PathBuf,
    }

    impl Hive {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("koebi-hive-{name}-{}", std::process::id()));
            drop(std::fs::remove_dir_all(&dir));
            std::fs::create_dir_all(&dir).unwrap();
            let file = wide(&dir.join("hive.dat").to_string_lossy());
            let mut key = ptr::null_mut();
            // SAFETY: `file` is NUL-terminated and `key` receives the handle of the hive's root.
            let status =
                unsafe { RegLoadAppKeyW(file.as_ptr(), &raw mut key, KEY_READ | KEY_WRITE, 0, 0) };
            assert_eq!(status, ERROR_SUCCESS, "RegLoadAppKeyW");
            Self {
                root: Some(Key(key)),
                dir,
            }
        }

        fn root(&self) -> &Key {
            self.root.as_ref().unwrap()
        }

        fn value(&self, path: &str, name: Option<&str>) -> Option<String> {
            self.root().open(path).unwrap()?.string(name).unwrap()
        }
    }

    impl Drop for Hive {
        fn drop(&mut self) {
            // The hive is unloaded once its last key closes.
            self.root = None;
            drop(std::fs::remove_dir_all(&self.dir));
        }
    }

    const EXE: &str = "C:\\Program Files\\Koebi\\koebi.exe";

    #[test]
    fn registering_writes_the_type_and_its_class() {
        let hive = Hive::new("register");
        assert!(register_in(hive.root(), &KOEBI, EXE).unwrap());
        assert_eq!(
            hive.value(".koebi", None).as_deref(),
            Some("Kolosta.Koebi.Document")
        );
        assert_eq!(
            hive.value(".koebi", Some("Content Type")).as_deref(),
            Some("application/x-koebi")
        );
        assert_eq!(
            hive.value(".koebi\\OpenWithProgids", Some("Kolosta.Koebi.Document"))
                .as_deref(),
            Some("")
        );
        assert_eq!(
            hive.value("Kolosta.Koebi.Document", None).as_deref(),
            Some("Koebi Document")
        );
        assert_eq!(
            hive.value("Kolosta.Koebi.Document\\DefaultIcon", None)
                .as_deref(),
            Some("C:\\Program Files\\Koebi\\koebi.exe,-2")
        );
        assert_eq!(
            hive.value("Kolosta.Koebi.Document\\shell\\open\\command", None)
                .as_deref(),
            Some("\"C:\\Program Files\\Koebi\\koebi.exe\" \"%1\"")
        );
    }

    #[test]
    fn registering_again_changes_only_what_differs() {
        let hive = Hive::new("again");
        assert!(register_in(hive.root(), &KOEBI, EXE).unwrap());
        assert!(!register_in(hive.root(), &KOEBI, EXE).unwrap());
        let moved = "D:\\Koebi\\koebi.exe";
        assert!(register_in(hive.root(), &KOEBI, moved).unwrap());
        assert_eq!(
            hive.value("Kolosta.Koebi.Document\\shell\\open\\command", None)
                .as_deref(),
            Some("\"D:\\Koebi\\koebi.exe\" \"%1\"")
        );
        let renamed = DocumentType {
            name: "Document Koebi",
            ..KOEBI
        };
        assert!(register_in(hive.root(), &renamed, moved).unwrap());
        assert!(!register_in(hive.root(), &renamed, moved).unwrap());
    }

    #[test]
    fn unregistering_removes_what_registering_wrote() {
        let hive = Hive::new("unregister");
        register_in(hive.root(), &KOEBI, EXE).unwrap();
        assert!(unregister_in(hive.root(), &KOEBI).unwrap());
        assert!(hive.root().open(".koebi").unwrap().is_none());
        assert!(
            hive.root()
                .open("Kolosta.Koebi.Document")
                .unwrap()
                .is_none()
        );
        assert!(!unregister_in(hive.root(), &KOEBI).unwrap());
    }

    #[test]
    fn unregistering_leaves_what_other_applications_wrote() {
        let hive = Hive::new("others");
        register_in(hive.root(), &KOEBI, EXE).unwrap();
        // Another application took the extension, and lists itself to open it too.
        let extension = hive.root().open(".koebi").unwrap().unwrap();
        extension.set_string(None, "Other.Viewer").unwrap();
        extension
            .create("OpenWithProgids")
            .unwrap()
            .set_string(Some("Other.Viewer"), "")
            .unwrap();
        drop(extension);
        assert!(unregister_in(hive.root(), &KOEBI).unwrap());
        assert_eq!(hive.value(".koebi", None).as_deref(), Some("Other.Viewer"));
        assert_eq!(
            hive.value(".koebi\\OpenWithProgids", Some("Other.Viewer"))
                .as_deref(),
            Some("")
        );
        assert_eq!(
            hive.value(".koebi\\OpenWithProgids", Some("Kolosta.Koebi.Document")),
            None
        );
        assert!(
            hive.root()
                .open("Kolosta.Koebi.Document")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn the_thumbnail_provider_is_registered_beside_the_type() {
        let hive = Hive::new("thumbnails");
        let library = Path::new("C:\\Program Files\\Koebi\\koebi_thumbnails.dll");
        let koebi = with_thumbnails(Some(library));
        assert!(register_in(hive.root(), &koebi, EXE).unwrap());
        let class = format!("CLSID\\{CLSID}");
        assert_eq!(
            hive.value(&class, None).as_deref(),
            Some("Koebi thumbnail provider")
        );
        let server = format!("{class}\\InprocServer32");
        assert_eq!(
            hive.value(&server, None).as_deref(),
            Some("C:\\Program Files\\Koebi\\koebi_thumbnails.dll")
        );
        assert_eq!(
            hive.value(&server, Some("ThreadingModel")).as_deref(),
            Some("Apartment")
        );
        let handler = format!(".koebi\\ShellEx\\{THUMBNAIL_HANDLER}");
        assert_eq!(hive.value(&handler, None).as_deref(), Some(CLSID));
        assert!(!register_in(hive.root(), &koebi, EXE).unwrap());
        // Without its DLL, the provider is removed, and the type stays.
        assert!(register_in(hive.root(), &with_thumbnails(None), EXE).unwrap());
        assert!(hive.root().open(&class).unwrap().is_none());
        assert!(hive.root().open(".koebi\\ShellEx").unwrap().is_none());
        assert_eq!(
            hive.value(".koebi", None).as_deref(),
            Some("Kolosta.Koebi.Document")
        );
        assert!(!register_in(hive.root(), &with_thumbnails(None), EXE).unwrap());
        // Unregistered with the type, it leaves nothing.
        register_in(hive.root(), &koebi, EXE).unwrap();
        assert!(unregister_in(hive.root(), &koebi).unwrap());
        assert!(hive.root().open(".koebi").unwrap().is_none());
        assert!(hive.root().open(&class).unwrap().is_none());
    }

    #[test]
    fn another_thumbnailer_of_the_type_is_left_alone() {
        let hive = Hive::new("other-thumbnailer");
        register_in(hive.root(), &KOEBI, EXE).unwrap();
        let handler = format!(".koebi\\ShellEx\\{THUMBNAIL_HANDLER}");
        let other = "{00000000-1111-2222-3333-444444444444}";
        hive.root()
            .create(&handler)
            .unwrap()
            .set_string(None, other)
            .unwrap();
        assert!(unregister_in(hive.root(), &with_thumbnails(None)).unwrap());
        assert_eq!(hive.value(&handler, None).as_deref(), Some(other));
    }

    #[test]
    fn values_are_read_whatever_their_length() {
        let hive = Hive::new("values");
        let key = hive.root().create("Values").unwrap();
        assert_eq!(key.string(None).unwrap(), None);
        let long = "x".repeat(5000);
        for value in ["", "a", "Koebi Document", long.as_str()] {
            key.set_string(Some("v"), value).unwrap();
            assert_eq!(key.string(Some("v")).unwrap().as_deref(), Some(value));
        }
        assert!(key.delete_value(Some("v")).unwrap());
        assert!(!key.delete_value(Some("v")).unwrap());
        assert!(key.is_empty().unwrap());
    }
}
