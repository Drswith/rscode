//! Windows ConPTY backend built on `windows-sys` (`CreatePseudoConsole` + Job Object).
//!
//! Every `unsafe` block carries an explicit `// SAFETY:` justification. The spawned child process
//! is assigned to a Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so closing the
//! handle terminates the full process tree reliably.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::PtyEvent;

const READ_CHUNK_SIZE: usize = 16_384;
const EXIT_SENTINEL: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct SendHandle(HANDLE);
// SAFETY: Windows kernel object HANDLEs are safe to send across threads for ReadFile/CloseHandle.
unsafe impl Send for SendHandle {}

pub(crate) struct PtyHandle {
    hpc: Mutex<HPCON>,
    input_write: Mutex<SendHandle>,
    process: Mutex<SendHandle>,
    job: Mutex<SendHandle>,
    child_pid: u32,
    exit_code: Arc<AtomicU32>,
    rx: Receiver<PtyEvent>,
    reader_thread: Option<JoinHandle<()>>,
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn build_command_line(program: &str, args: &[String]) -> Vec<u16> {
    let mut cmd = String::new();
    let needs_quote = |s: &str| s.is_empty() || s.contains([' ', '\t', '"']);
    let push_arg = |out: &mut String, arg: &str| {
        if !out.is_empty() {
            out.push(' ');
        }
        if needs_quote(arg) {
            out.push('"');
            for ch in arg.chars() {
                if ch == '"' {
                    out.push('\\');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(arg);
        }
    };
    push_arg(&mut cmd, program);
    for arg in args {
        push_arg(&mut cmd, arg);
    }
    cmd.encode_utf16().chain(std::iter::once(0)).collect()
}

impl PtyHandle {
    pub(crate) fn spawn(
        cwd: &Path,
        program: &str,
        args: &[String],
        cols: u16,
        rows: u16,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: ptr::null_mut(),
            bInheritHandle: 0,
        };

        let mut pty_in_read: HANDLE = ptr::null_mut();
        let mut pty_in_write: HANDLE = ptr::null_mut();
        let mut pty_out_read: HANDLE = ptr::null_mut();
        let mut pty_out_write: HANDLE = ptr::null_mut();

        // SAFETY: Valid out-pointers and initialized SECURITY_ATTRIBUTES for anonymous pipes.
        unsafe {
            if CreatePipe(&mut pty_in_read, &mut pty_in_write, &sa, 0) == 0 {
                bail!(
                    "CreatePipe (stdin) failed: {}",
                    std::io::Error::last_os_error()
                );
            }
            if CreatePipe(&mut pty_out_read, &mut pty_out_write, &sa, 0) == 0 {
                CloseHandle(pty_in_read);
                CloseHandle(pty_in_write);
                bail!(
                    "CreatePipe (stdout) failed: {}",
                    std::io::Error::last_os_error()
                );
            }
        }

        let size = COORD {
            X: cols.max(2) as i16,
            Y: rows.max(1) as i16,
        };
        let mut hpc: HPCON = 0;

        // SAFETY: `pty_in_read` and `pty_out_write` are valid pipe handles; `hpc` is a valid out-pointer.
        let hr = unsafe { CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc) };
        // Close the child-side pipe ends in the parent process after ConPTY duplicates them.
        // SAFETY: Valid handles created by `CreatePipe` above.
        unsafe {
            CloseHandle(pty_in_read);
            CloseHandle(pty_out_write);
        }
        if hr != 0 {
            // SAFETY: Valid handles created by `CreatePipe` above.
            unsafe {
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
            }
            bail!("CreatePseudoConsole failed: HRESULT 0x{hr:08X}");
        }

        // Prepare job object so closing it kills the entire process tree.
        // SAFETY: Null security attributes and name create an unnamed job object.
        let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if !job.is_null() {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
                // SAFETY: `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` is plain POD data; all-zero is valid.
                unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `job` is valid and `info` matches `JobObjectExtendedLimitInformation`.
            unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
            }
        }

        // Initialize proc thread attribute list referencing the pseudo console.
        let mut attr_size: usize = 0;
        // SAFETY: Querying required attribute list buffer size.
        unsafe {
            InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut attr_size);
        }
        let mut attr_buf = vec![0u8; attr_size];
        let attr_list: LPPROC_THREAD_ATTRIBUTE_LIST = attr_buf.as_mut_ptr().cast();
        // SAFETY: `attr_buf` is allocated with the exact size returned by the query call.
        let ok = unsafe { InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) };
        if ok == 0 {
            // SAFETY: Valid handles created above.
            unsafe {
                if !job.is_null() {
                    CloseHandle(job);
                }
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
            }
            bail!("InitializeProcThreadAttributeList failed");
        }

        // SAFETY: `attr_list` is initialized and `hpc` is a valid HPCON kept alive past CreateProcessW.
        let upd_ok = unsafe {
            UpdateProcThreadAttribute(
                attr_list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const _,
                std::mem::size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if upd_ok == 0 {
            // SAFETY: Valid handles and initialized attribute list.
            unsafe {
                DeleteProcThreadAttributeList(attr_list);
                if !job.is_null() {
                    CloseHandle(job);
                }
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
            }
            bail!("UpdateProcThreadAttribute failed");
        }

        let mut startup: STARTUPINFOEXW =
            // SAFETY: `STARTUPINFOEXW` is plain POD data; all-zero is valid prior to setting `cb`.
            unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attr_list;

        let mut pi: PROCESS_INFORMATION =
            // SAFETY: `PROCESS_INFORMATION` is an out-parameter struct initialized by `CreateProcessW`.
            unsafe { std::mem::zeroed() };

        let mut cmd_line = build_command_line(program, args);
        let cwd_wide = to_wide_null(cwd.as_os_str());

        // SAFETY: All pointers reference valid null-terminated UTF-16 buffers and initialized structs.
        let created = unsafe {
            CreateProcessW(
                ptr::null(),
                cmd_line.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                ptr::null(),
                cwd_wide.as_ptr(),
                &startup.StartupInfo,
                &mut pi,
            )
        };

        // SAFETY: Attribute list is no longer needed after `CreateProcessW` returns.
        unsafe {
            DeleteProcThreadAttributeList(attr_list);
        }

        if created == 0 {
            let err = std::io::Error::last_os_error();
            // SAFETY: Valid handles created above.
            unsafe {
                if !job.is_null() {
                    CloseHandle(job);
                }
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
            }
            bail!("CreateProcessW failed: {err}");
        }

        // SAFETY: Thread handle is unused; process handle stays owned by `PtyHandle`.
        unsafe {
            CloseHandle(pi.hThread);
            if !job.is_null() {
                AssignProcessToJobObject(job, pi.hProcess);
            }
        }

        let (tx, rx) = mpsc::channel();
        let exit_code = Arc::new(AtomicU32::new(EXIT_SENTINEL));
        let exit_code_reader = Arc::clone(&exit_code);
        let wake = Arc::new(wake);
        let out_handle = SendHandle(pty_out_read);
        let proc_handle = SendHandle(pi.hProcess);

        let reader_thread = thread::Builder::new()
            .name(format!("rscode-conpty-{}", pi.dwProcessId))
            .spawn(move || {
                // Force Rust 2021 closure capture of the `SendHandle` wrappers rather than their raw `.0` pointers.
                let out_handle = out_handle;
                let proc_handle = proc_handle;
                let mut buf = [0u8; READ_CHUNK_SIZE];
                loop {
                    let mut read_bytes: u32 = 0;
                    // SAFETY: `out_handle.0` is valid until this thread exits and closes it;
                    // `buf` and `read_bytes` are valid writable buffers.
                    let ok = unsafe {
                        windows_sys::Win32::Storage::FileSystem::ReadFile(
                            out_handle.0,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read_bytes,
                            ptr::null_mut(),
                        )
                    };
                    if ok == 0 || read_bytes == 0 {
                        break;
                    }
                    let _ = tx.send(PtyEvent::Output(buf[..read_bytes as usize].to_vec()));
                    wake();
                }

                // SAFETY: `out_handle.0` is exclusively owned by this reader thread.
                unsafe {
                    CloseHandle(out_handle.0);
                }

                let mut code: u32 = STILL_ACTIVE as u32;
                // SAFETY: `proc_handle.0` remains open until after `reader_thread` is joined in `shutdown()`.
                unsafe {
                    if GetExitCodeProcess(proc_handle.0, &mut code) != 0
                        && code != STILL_ACTIVE as u32
                    {
                        exit_code_reader.store(code, Ordering::Release);
                        let _ = tx.send(PtyEvent::Exited(code as i32));
                        wake();
                    }
                }
            })
            .ok();

        Ok(Self {
            hpc: Mutex::new(hpc),
            input_write: Mutex::new(SendHandle(pty_in_write)),
            process: Mutex::new(SendHandle(pi.hProcess)),
            job: Mutex::new(SendHandle(job)),
            child_pid: pi.dwProcessId,
            exit_code,
            rx,
            reader_thread,
        })
    }

    pub(crate) fn write_input(&self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let guard = self
            .input_write
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let handle = guard.0;
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            bail!("ConPTY input pipe is closed");
        }
        let mut written: u32 = 0;
        // SAFETY: `handle` is valid under lock; `bytes` is a valid readable buffer.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            bail!(
                "WriteFile to ConPTY failed: {}",
                std::io::Error::last_os_error()
            );
        }
        Ok(())
    }

    pub(crate) fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let guard = self
            .hpc
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let hpc = *guard;
        if hpc == 0 {
            return Ok(());
        }
        let size = COORD {
            X: cols.max(2) as i16,
            Y: rows.max(1) as i16,
        };
        // SAFETY: `hpc` is a valid pseudo console handle held under lock.
        let hr = unsafe { ResizePseudoConsole(hpc, size) };
        if hr != 0 {
            bail!("ResizePseudoConsole failed: HRESULT 0x{hr:08X}");
        }
        Ok(())
    }

    pub(crate) fn try_recv(&self) -> Option<PtyEvent> {
        self.rx.try_recv().ok()
    }

    pub(crate) fn exit_code(&self) -> Option<i32> {
        let raw = self.exit_code.load(Ordering::Acquire);
        if raw == EXIT_SENTINEL {
            None
        } else {
            Some(raw as i32)
        }
    }

    pub(crate) fn child_pid(&self) -> u32 {
        self.child_pid
    }

    pub(crate) fn shutdown(&mut self) {
        if let Ok(mut guard) = self.input_write.lock() {
            let h = guard.0;
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                // SAFETY: Valid handle owned by this struct.
                unsafe {
                    CloseHandle(h);
                }
                guard.0 = ptr::null_mut();
            }
        }

        if let Ok(mut guard) = self.hpc.lock() {
            let hpc = *guard;
            if hpc != 0 {
                // SAFETY: Valid HPCON handle; closing triggers EOF on the output pipe.
                unsafe {
                    ClosePseudoConsole(hpc);
                }
                *guard = 0;
            }
        }

        // Closing the job object terminates the entire child process tree.
        if let Ok(mut guard) = self.job.lock() {
            let job = guard.0;
            if !job.is_null() && job != INVALID_HANDLE_VALUE {
                // SAFETY: Valid job handle configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
                unsafe {
                    CloseHandle(job);
                }
                guard.0 = ptr::null_mut();
            }
        }

        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }

        if let Ok(mut guard) = self.process.lock() {
            let proc_h = guard.0;
            if !proc_h.is_null() && proc_h != INVALID_HANDLE_VALUE {
                // SAFETY: Valid process handle; ensure process has exited and close handle.
                unsafe {
                    TerminateProcess(proc_h, 1);
                    WaitForSingleObject(proc_h, 250);
                    CloseHandle(proc_h);
                }
                guard.0 = ptr::null_mut();
            }
        }
    }
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}
