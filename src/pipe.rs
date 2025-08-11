// Copyright © 2024 Pathway

use std::io;

use cfg_if::cfg_if;

cfg_if! {
    if #[cfg(unix)] {
        use std::os::fd::{AsFd, AsRawFd, OwnedFd};
        use nix::fcntl::{fcntl, FcntlArg, FdFlag, OFlag};
        use nix::unistd;
    } else if #[cfg(windows)] {
        use std::os::windows::io::{AsRawHandle, OwnedHandle, FromRawHandle};
        use std::ptr;
        use winapi::um::namedpipeapi::CreatePipe;
        use winapi::um::handleapi::{SetHandleInformation, INVALID_HANDLE_VALUE};
        use winapi::um::winbase::{HANDLE_FLAG_INHERIT, FILE_FLAG_OVERLAPPED};
        use winapi::shared::minwindef::{BOOL, DWORD, FALSE, TRUE};
        use winapi::shared::ntdef::HANDLE;
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum ReaderType {
    Blocking,
    NonBlocking,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum WriterType {
    Blocking,
    NonBlocking,
}

cfg_if! {
    if #[cfg(unix)] {
        #[derive(Debug)]
        pub struct Pipe {
            pub reader: OwnedFd,
            pub writer: OwnedFd,
        }
    } else if #[cfg(windows)] {
        #[derive(Debug)]
        pub struct Pipe {
            pub reader: OwnedHandle,
            pub writer: OwnedHandle,
        }
    }
}

#[cfg(unix)]
fn set_non_blocking(fd: impl AsFd) -> io::Result<()> {
    let fd = fd.as_fd();
    let flags = fcntl(fd.as_raw_fd(), FcntlArg::F_GETFL)?;
    let flags = OFlag::from_bits_retain(flags);
    fcntl(fd.as_raw_fd(), FcntlArg::F_SETFL(flags | OFlag::O_NONBLOCK))?;
    Ok(())
}

#[cfg(unix)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn set_cloexec(fd: impl AsFd) -> io::Result<()> {
    let fd = fd.as_fd();
    let flags = fcntl(fd.as_raw_fd(), FcntlArg::F_GETFD)?;
    let flags = FdFlag::from_bits_retain(flags);
    fcntl(
        fd.as_raw_fd(),
        FcntlArg::F_SETFD(flags | FdFlag::FD_CLOEXEC),
    )?;
    Ok(())
}

#[cfg(windows)]
fn set_non_blocking(handle: &OwnedHandle) -> io::Result<()> {
    // On Windows, named pipes can be created with FILE_FLAG_OVERLAPPED for async I/O
    // For anonymous pipes, we can't change blocking mode after creation
    // This is a limitation of Windows anonymous pipes
    Ok(())
}

#[cfg(windows)]
fn set_handle_inheritance(handle: HANDLE, inheritable: bool) -> io::Result<()> {
    let flag = if inheritable { HANDLE_FLAG_INHERIT } else { 0 };
    let result = unsafe {
        SetHandleInformation(handle, HANDLE_FLAG_INHERIT, flag)
    };
    if result == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn pipe(reader_type: ReaderType, writer_type: WriterType) -> io::Result<Pipe> {
    cfg_if! {
        if #[cfg(unix)] {
            cfg_if! {
                if #[cfg(target_os = "linux")] {
                    let (reader, writer) = unistd::pipe2(OFlag::O_CLOEXEC)?;
                } else {
                    let (reader, writer) = unistd::pipe()?;
                    set_cloexec(&reader)?;
                    set_cloexec(&writer)?;
                }
            }

            if let ReaderType::NonBlocking = reader_type {
                set_non_blocking(&reader)?;
            }

            if let WriterType::NonBlocking = writer_type {
                set_non_blocking(&writer)?;
            }

            Ok(Pipe { reader, writer })
        } else if #[cfg(windows)] {
            let mut read_handle: HANDLE = INVALID_HANDLE_VALUE;
            let mut write_handle: HANDLE = INVALID_HANDLE_VALUE;
            
            // Create anonymous pipe
            let result = unsafe {
                CreatePipe(
                    &mut read_handle,
                    &mut write_handle,
                    ptr::null_mut(), // Default security attributes
                    0, // Default buffer size
                )
            };
            
            if result == FALSE {
                return Err(io::Error::last_os_error());
            }
            
            // Validate handles before conversion
            if read_handle == INVALID_HANDLE_VALUE || write_handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "CreatePipe returned invalid handles"
                ));
            }
            
            // Set handles to be non-inheritable by default (similar to CLOEXEC on Unix)
            set_handle_inheritance(read_handle, false)?;
            set_handle_inheritance(write_handle, false)?;
            
            let reader = unsafe { OwnedHandle::from_raw_handle(read_handle as _) };
            let writer = unsafe { OwnedHandle::from_raw_handle(write_handle as _) };
            
            // For true non-blocking behavior, named pipes would be needed.
            if matches!(reader_type, ReaderType::NonBlocking) || matches!(writer_type, WriterType::NonBlocking) {
                set_non_blocking(&reader)?;
                set_non_blocking(&writer)?;
            }
            
            Ok(Pipe { reader, writer })
        }
    }
}
