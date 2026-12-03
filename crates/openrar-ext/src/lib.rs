#![cfg(target_os = "windows")]

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_INVALIDARG, E_NOTIMPL, E_POINTER,
    HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    CoTaskMemAlloc, IBindCtx, IClassFactory, IClassFactory_Impl,
};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand, IExplorerCommand_Impl,
    IShellItemArray, ECF_DEFAULT, ECF_HASSUBCOMMANDS, ECS_ENABLED, ECS_HIDDEN, SIGDN_FILESYSPATH,
};
use windows_core::{implement, BOOL, ComObject, Error, GUID, HRESULT, Interface, PWSTR, Ref, Result};

/// Unique COM CLSID for OpenRAR's Windows 11 Explorer Command menu.
/// Matches `packaging/AppxManifest.xml` (`8e5d7c42-91a4-4b8f-9e2d-6a3f1c0e4d19`).
pub const CLSID_OPENRAR_MENU: GUID = GUID::from_u128(0x8e5d7c42_91a4_4b8f_9e2d_6a3f1c0e4d19);

static MODULE_HANDLE: AtomicIsize = AtomicIsize::new(0);
static DLL_LOCK_COUNT: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut core::ffi::c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE_HANDLE.store(module.0 as isize, Ordering::SeqCst);
    }
    BOOL(1)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_LOCK_COUNT.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut core::ffi::c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    unsafe {
        *ppv = core::ptr::null_mut();
    }
    if rclsid.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }
    if unsafe { *rclsid } != CLSID_OPENRAR_MENU {
        return CLASS_E_CLASSNOTAVAILABLE;
    }

    let factory: IClassFactory = OpenRarClassFactory.into();
    unsafe { factory.query(riid, ppv) }
}

fn alloc_co_task_pwstr(text: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = OsString::from(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    let ptr = unsafe { CoTaskMemAlloc(bytes) } as *mut u16;
    if ptr.is_null() {
        return Err(Error::from(E_POINTER));
    }
    unsafe {
        core::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
    }
    Ok(PWSTR(ptr))
}

fn dll_directory() -> PathBuf {
    let raw = MODULE_HANDLE.load(Ordering::SeqCst);
    if raw != 0 {
        let mut buf = vec![0u16; 4096];
        let len = unsafe { GetModuleFileNameW(Some(HMODULE(raw as *mut _)), &mut buf) } as usize;
        if len > 0 && len < buf.len() {
            let path = PathBuf::from(OsString::from_wide(&buf[..len]));
            if let Some(parent) = path.parent() {
                return parent.to_path_buf();
            }
        }
    }
    PathBuf::from(".")
}

fn openrar_exe_path() -> PathBuf {
    dll_directory().join("openrar.exe")
}

fn openrar_icon_spec() -> String {
    let dir = dll_directory();
    let ico = dir.join("openrar.ico");
    if ico.is_file() {
        format!("{},0", ico.display())
    } else {
        format!("{},0", dir.join("openrar.exe").display())
    }
}

fn collect_shell_paths(items: Ref<IShellItemArray>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Some(arr) = items.as_ref() else {
        return paths;
    };
    let count = unsafe { arr.GetCount().unwrap_or(0) };
    for i in 0..count {
        if let Ok(item) = unsafe { arr.GetItemAt(i) } {
            if let Ok(pwstr) = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) } {
                if let Ok(s) = unsafe { pwstr.to_string() } {
                    paths.push(PathBuf::from(s));
                }
                unsafe {
                    windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as *const _));
                }
            }
        }
    }
    paths
}

fn is_archive_path(p: &Path) -> bool {
    let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return true;
    }
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .as_deref(),
        Some("rar" | "zip" | "7z" | "tar" | "gz")
    )
}

fn primary_stem(paths: &[PathBuf]) -> String {
    let Some(first) = paths.first() else {
        return "archive".into();
    };
    if paths.len() > 1 {
        if let Some(parent_name) = first
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
        {
            return parent_name;
        }
    }
    let name = first
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".into());
    if name.to_lowercase().ends_with(".tar.gz") {
        return name[..name.len() - 7].to_string();
    }
    first
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
}

#[implement(IClassFactory)]
struct OpenRarClassFactory;

impl IClassFactory_Impl for OpenRarClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<windows_core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut core::ffi::c_void,
    ) -> Result<()> {
        if ppvobject.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            *ppvobject = core::ptr::null_mut();
        }
        if punkouter.is_some() {
            return Err(Error::from(CLASS_E_NOAGGREGATION));
        }
        let cmd: IExplorerCommand = OpenRarRootCommand.into();
        unsafe { cmd.query(riid, ppvobject).ok() }
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            DLL_LOCK_COUNT.fetch_add(1, Ordering::SeqCst);
        } else {
            DLL_LOCK_COUNT.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum SubAction {
    Open,
    ExtractDialog,
    ExtractHere,
    ExtractFolder,
    TestArchive,
    AddDialog,
    QuickZip,
    Quick7z,
}

impl SubAction {
    const ALL: &'static [SubAction] = &[
        SubAction::Open,
        SubAction::ExtractDialog,
        SubAction::ExtractHere,
        SubAction::ExtractFolder,
        SubAction::TestArchive,
        SubAction::AddDialog,
        SubAction::QuickZip,
        SubAction::Quick7z,
    ];

    fn guid(self) -> GUID {
        let tail: u128 = match self {
            Self::Open => 1,
            Self::ExtractDialog => 2,
            Self::ExtractHere => 3,
            Self::ExtractFolder => 4,
            Self::TestArchive => 5,
            Self::AddDialog => 6,
            Self::QuickZip => 7,
            Self::Quick7z => 8,
        };
        GUID::from_u128(0x8e5d7c42_91a4_4b8f_9e2d_6a3f1c0e4d20 + tail)
    }

    fn is_visible(self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let single_archive = paths.len() == 1 && paths[0].is_file() && is_archive_path(&paths[0]);
        match self {
            Self::Open => single_archive || (paths.len() == 1 && paths[0].is_dir()),
            Self::ExtractDialog
            | Self::ExtractHere
            | Self::ExtractFolder
            | Self::TestArchive => single_archive,
            Self::AddDialog => true,
            Self::QuickZip | Self::Quick7z => !single_archive,
        }
    }

    fn title(self, paths: &[PathBuf]) -> String {
        let stem = primary_stem(paths);
        match self {
            Self::Open => "Open with OpenRAR".into(),
            Self::ExtractDialog => "Extract files...".into(),
            Self::ExtractHere => "Extract Here".into(),
            Self::ExtractFolder => format!("Extract to \"{stem}\\\""),
            Self::TestArchive => "Test archive".into(),
            Self::AddDialog => "Add to archive...".into(),
            Self::QuickZip => format!("Add to \"{stem}.zip\""),
            Self::Quick7z => format!("Add to \"{stem}.7z\""),
        }
    }

    fn launch(self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let exe = openrar_exe_path();
        let mut cmd = Command::new(exe);
        match self {
            Self::Open => {
                cmd.arg(&paths[0]);
            }
            Self::ExtractDialog => {
                cmd.arg("--extract-dialog").arg(&paths[0]);
            }
            Self::ExtractHere => {
                cmd.arg("--extract-here").arg(&paths[0]);
            }
            Self::ExtractFolder => {
                cmd.arg("--extract-folder").arg(&paths[0]);
            }
            Self::TestArchive => {
                cmd.arg("--test").arg(&paths[0]);
            }
            Self::AddDialog => {
                cmd.arg("--add");
                for p in paths {
                    cmd.arg(p);
                }
            }
            Self::QuickZip => {
                cmd.arg("--quick-zip");
                for p in paths {
                    cmd.arg(p);
                }
            }
            Self::Quick7z => {
                cmd.arg("--quick-7z");
                for p in paths {
                    cmd.arg(p);
                }
            }
        }
        let _ = cmd.spawn();
    }
}

#[implement(IExplorerCommand)]
struct OpenRarRootCommand;

impl IExplorerCommand_Impl for OpenRarRootCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_co_task_pwstr("OpenRAR")
    }

    fn GetIcon(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_co_task_pwstr(&openrar_icon_spec())
    }

    fn GetToolTip(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_co_task_pwstr("OpenRAR archive actions")
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_OPENRAR_MENU)
    }

    fn GetState(&self, psiitemarray: Ref<IShellItemArray>, _foktobeslow: BOOL) -> Result<u32> {
        let paths = collect_shell_paths(psiitemarray);
        if paths.is_empty() {
            Ok(ECS_HIDDEN.0 as u32)
        } else {
            Ok(ECS_ENABLED.0 as u32)
        }
    }

    fn Invoke(&self, _psiitemarray: Ref<IShellItemArray>, _pbc: Ref<IBindCtx>) -> Result<()> {
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_HASSUBCOMMANDS.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Ok(OpenRarSubCommandEnum::new().into())
    }
}

#[implement(IExplorerCommand)]
struct OpenRarSubCommand {
    action: SubAction,
}

impl IExplorerCommand_Impl for OpenRarSubCommand_Impl {
    fn GetTitle(&self, psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        let paths = collect_shell_paths(psiitemarray);
        alloc_co_task_pwstr(&self.action.title(&paths))
    }

    fn GetIcon(&self, _psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_co_task_pwstr(&openrar_icon_spec())
    }

    fn GetToolTip(&self, psiitemarray: Ref<IShellItemArray>) -> Result<PWSTR> {
        let paths = collect_shell_paths(psiitemarray);
        alloc_co_task_pwstr(&self.action.title(&paths))
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(self.action.guid())
    }

    fn GetState(&self, psiitemarray: Ref<IShellItemArray>, _foktobeslow: BOOL) -> Result<u32> {
        let paths = collect_shell_paths(psiitemarray);
        if self.action.is_visible(&paths) {
            Ok(ECS_ENABLED.0 as u32)
        } else {
            Ok(ECS_HIDDEN.0 as u32)
        }
    }

    fn Invoke(&self, psiitemarray: Ref<IShellItemArray>, _pbc: Ref<IBindCtx>) -> Result<()> {
        let paths = collect_shell_paths(psiitemarray);
        self.action.launch(&paths);
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(Error::from(E_NOTIMPL))
    }
}

#[implement(IEnumExplorerCommand)]
struct OpenRarSubCommandEnum {
    index: AtomicU32,
}

impl OpenRarSubCommandEnum {
    fn new() -> Self {
        Self {
            index: AtomicU32::new(0),
        }
    }
}

impl IEnumExplorerCommand_Impl for OpenRarSubCommandEnum_Impl {
    fn Next(
        &self,
        celt: u32,
        puicommand: *mut Option<IExplorerCommand>,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if puicommand.is_null() {
            return E_POINTER;
        }
        let mut fetched = 0u32;
        while fetched < celt {
            let cur = self.index.load(Ordering::SeqCst) as usize;
            if cur >= SubAction::ALL.len() {
                break;
            }
            self.index.store((cur + 1) as u32, Ordering::SeqCst);
            let cmd: IExplorerCommand = ComObject::new(OpenRarSubCommand {
                action: SubAction::ALL[cur],
            })
            .into_interface();
            unsafe {
                *puicommand.add(fetched as usize) = Some(cmd);
            }
            fetched += 1;
        }
        if !pceltfetched.is_null() {
            unsafe {
                *pceltfetched = fetched;
            }
        }
        if fetched == celt {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> Result<()> {
        let cur = self.index.load(Ordering::SeqCst);
        let next = cur.saturating_add(celt).min(SubAction::ALL.len() as u32);
        self.index.store(next, Ordering::SeqCst);
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        self.index.store(0, Ordering::SeqCst);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        let cloned = OpenRarSubCommandEnum {
            index: AtomicU32::new(self.index.load(Ordering::SeqCst)),
        };
        Ok(cloned.into())
    }
}
