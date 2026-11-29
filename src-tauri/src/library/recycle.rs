//! Moves one file to the Recycle Bin, and never removes it any other way.
//!
//! Windows deletes a file permanently, without saying so, when it cannot be
//! recycled and no dialog may be shown. So Windows is watched while it works:
//! unless it says that this file goes to the Recycle Bin, it is told to stop.

#[cfg(not(windows))]
use std::path::Path;

/// Why a file was not moved to the Recycle Bin.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Windows would have deleted it permanently. The file stays.
    NoRecycleBin,
    InUse,
    Denied,
    /// Windows removed it without putting it in the Recycle Bin. This must
    /// never happen, and nothing more may be removed if it does.
    DeletedPermanently,
    Other(String),
}

#[cfg(not(windows))]
pub fn recycle(_: &Path) -> Result<(), Refused> {
    Err(Refused::NoRecycleBin)
}

#[cfg(windows)]
pub use shell::recycle;

#[cfg(windows)]
mod shell {
    use std::cell::RefCell;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::rc::Rc;

    use windows::Win32::Foundation::{E_ABORT, E_ACCESSDENIED, ERROR_SHARING_VIOLATION};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND,
        COPYENGINE_E_RECYCLE_FORCE_NUKE, COPYENGINE_E_RECYCLE_PATH_TOO_LONG,
        COPYENGINE_E_RECYCLE_SIZE_TOO_BIG, COPYENGINE_E_SHARING_VIOLATION_SRC, FILEOPERATION_FLAGS,
        FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI, FOFX_EARLYFAILURE,
        FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
        IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName,
        TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::core::{HRESULT, PCWSTR};
    use windows_core::{Ref, implement};

    use super::Refused;

    /// What Windows said while it worked.
    #[derive(Debug, Default)]
    struct Seen {
        /// It was stopped, as it would not have used the Recycle Bin.
        vetoed: bool,
        failed: Option<HRESULT>,
        /// The Recycle Bin has the file.
        recycled: bool,
    }

    #[implement(IFileOperationProgressSink)]
    struct Guard(Rc<RefCell<Seen>>);

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Guard_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows_core::Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                self.0.borrow_mut().vetoed = true;
                return Err(E_ABORT.into());
            }
            Ok(())
        }

        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            result: HRESULT,
            in_bin: Ref<IShellItem>,
        ) -> windows_core::Result<()> {
            let mut seen = self.0.borrow_mut();
            if result.is_err() {
                seen.failed = Some(result);
            } else {
                seen.recycled = in_bin.is_some();
            }
            Ok(())
        }

        fn StartOperations(&self) -> windows_core::Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> windows_core::Result<()> {
            Ok(())
        }
        fn PreRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows_core::Result<()> {
            Err(E_ABORT.into())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> windows_core::Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows_core::Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> windows_core::Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> windows_core::Result<()> {
            Err(E_ABORT.into())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> windows_core::Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows_core::Result<()> {
            Err(E_ABORT.into())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> windows_core::Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> windows_core::Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> windows_core::Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> windows_core::Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> windows_core::Result<()> {
            Ok(())
        }
    }

    /// Asks for the Recycle Bin, shows nothing, and touches only this file.
    fn wanted() -> FILEOPERATION_FLAGS {
        FOF_ALLOWUNDO
            | FOFX_RECYCLEONDELETE
            | FOFX_EARLYFAILURE
            | FOF_NO_UI
            | FOF_NO_CONNECTED_ELEMENTS
    }

    /// Moves a single file to the Recycle Bin.
    pub fn recycle(path: &Path) -> Result<(), Refused> {
        remove(path, wanted())
    }

    fn remove(path: &Path, flags: FILEOPERATION_FLAGS) -> Result<(), Refused> {
        // Windows would take a folder and everything in it, and drops a final
        // space or dot from a name, which then means another file.
        let metadata =
            std::fs::symlink_metadata(path).map_err(|error| Refused::Other(error.to_string()))?;
        if !metadata.is_file() {
            return Err(Refused::Other("it is not a plain file".into()));
        }
        let name = path.file_name().map(|name| name.to_string_lossy());
        if name.is_none_or(|name| name.ends_with([' ', '.'])) {
            return Err(Refused::Other(
                "Windows cannot name this file safely".into(),
            ));
        }
        let path = path.to_path_buf();
        // File operations need a thread of this kind to themselves.
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    // SAFETY: no pointer is passed, and this new thread has not
                    // started COM before.
                    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                        .ok()
                        .map_err(|error| Refused::Other(error.message()))?;
                    let result = perform(&path, flags);
                    // SAFETY: matches the call above, with every object dropped.
                    unsafe { CoUninitialize() };
                    result
                })
                .join()
                .unwrap_or_else(|_| Err(Refused::Other("the removal stopped unexpectedly".into())))
        })
    }

    fn perform(path: &Path, flags: FILEOPERATION_FLAGS) -> Result<(), Refused> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let seen: Rc<RefCell<Seen>> = Rc::default();
        let done = (|| -> windows_core::Result<()> {
            // SAFETY: `wide` ends in zero and outlives the call.
            let item: IShellItem =
                unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }?;
            // SAFETY: COM is started on this thread.
            let operation: IFileOperation =
                unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
            let guard: IFileOperationProgressSink = Guard(seen.clone()).into();
            // SAFETY: both objects are live, and the guard is watching before
            // anything is performed.
            unsafe {
                operation.SetOperationFlags(flags)?;
                operation.DeleteItem(&item, &guard)?;
                operation.PerformOperations()?;
            }
            Ok(())
        })();

        let seen = seen.borrow();
        let there = std::fs::symlink_metadata(path).is_ok();
        if !there {
            return if seen.recycled {
                Ok(())
            } else {
                Err(Refused::DeletedPermanently)
            };
        }
        if seen.vetoed {
            return Err(Refused::NoRecycleBin);
        }
        let failed = seen
            .failed
            .or(done.as_ref().err().map(|error| error.code()));
        Err(match failed {
            Some(
                COPYENGINE_E_RECYCLE_BIN_NOT_FOUND
                | COPYENGINE_E_RECYCLE_FORCE_NUKE
                | COPYENGINE_E_RECYCLE_PATH_TOO_LONG
                | COPYENGINE_E_RECYCLE_SIZE_TOO_BIG,
            ) => Refused::NoRecycleBin,
            Some(code)
                if code == COPYENGINE_E_SHARING_VIOLATION_SRC
                    || code == HRESULT::from_win32(ERROR_SHARING_VIOLATION.0) =>
            {
                Refused::InUse
            }
            Some(COPYENGINE_E_ACCESS_DENIED_SRC | E_ACCESSDENIED) => Refused::Denied,
            Some(code) => Refused::Other(format!("{} ({:#010x})", code.message(), code.0)),
            None => Refused::Other("Windows left the file in place".into()),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn file(folder: &Path, name: &str) -> std::path::PathBuf {
            let path = folder.join(name);
            std::fs::write(&path, b"MStudio removal test file").unwrap();
            path
        }

        #[test]
        fn windows_is_stopped_before_it_deletes_permanently() {
            let folder = tempfile::tempdir().unwrap();
            let path = file(folder.path(), "must-stay.jpg");

            // Without these flags Windows deletes for good.
            let result = remove(&path, FOF_NO_UI);

            assert_eq!(result, Err(Refused::NoRecycleBin));
            assert!(path.exists());
        }

        #[test]
        fn a_folder_is_never_removed() {
            let folder = tempfile::tempdir().unwrap();
            let inner = folder.path().join("inner");
            std::fs::create_dir(&inner).unwrap();

            assert!(matches!(recycle(&inner), Err(Refused::Other(_))));
            assert!(inner.exists());
        }

        /// Leaves one small file in the Recycle Bin, so it is run on request.
        #[test]
        #[ignore = "puts a file in the Recycle Bin"]
        fn a_file_goes_to_the_recycle_bin() {
            let folder = tempfile::tempdir().unwrap();
            let path = file(folder.path(), "mstudio-recycle-test.jpg");

            assert_eq!(recycle(&path), Ok(()));
            assert!(!path.exists());
        }

        #[test]
        #[ignore = "puts a file in the Recycle Bin"]
        fn a_file_in_use_stays() {
            use std::os::windows::fs::OpenOptionsExt;

            let folder = tempfile::tempdir().unwrap();
            let path = file(folder.path(), "mstudio-in-use-test.jpg");
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();

            let result = recycle(&path);
            drop(held);

            assert!(result.is_err(), "{result:?}");
            assert!(path.exists());
        }

        /// Run with MSTUDIO_PROBE_DIR set to a folder whose files Windows cannot
        /// recycle. It writes there only a file of its own.
        #[test]
        #[ignore = "needs a folder without a Recycle Bin"]
        fn a_file_that_cannot_be_recycled_stays() {
            let folder = std::env::var("MSTUDIO_PROBE_DIR").expect("MSTUDIO_PROBE_DIR");
            let path = file(Path::new(&folder), "mstudio-no-bin-test.jpg");

            let result = recycle(&path);
            println!("result: {result:?}, still there: {}", path.exists());

            assert_ne!(result, Err(Refused::DeletedPermanently));
            if result.is_err() {
                assert!(path.exists());
            }
        }
    }
}