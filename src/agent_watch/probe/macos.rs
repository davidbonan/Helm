//! libproc and sysctl.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

/// `true` while helm is the active app. Asked of the system, not of a frame:
/// a hidden or napping helm draws none, so the focus a frame last reported
/// goes stale. `NSRunningApplication` is thread-safe, the watcher reads it.
pub fn helm_is_frontmost() -> bool {
    unsafe { objc2_app_kit::NSRunningApplication::currentApplication().isActive() }
}

/// `(pid, name)` of the members of group `pgid` (libproc `proc_listpgrppids`
/// + `proc_name`, exposed by the `libc` crate).
pub fn group_comms(pgid: i32) -> Vec<(i32, String)> {
    let pid_size = std::mem::size_of::<libc::pid_t>();
    // Empty call: upper bound on the **number** of pids (not bytes).
    let needed = unsafe { libc::proc_listpgrppids(pgid, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return Vec::new();
    }
    // Margin: processes may appear between the two calls.
    let mut pids = vec![0 as libc::pid_t; needed as usize + 8];
    let filled = unsafe {
        libc::proc_listpgrppids(
            pgid,
            pids.as_mut_ptr().cast(),
            (pids.len() * pid_size) as libc::c_int,
        )
    };
    if filled <= 0 {
        return Vec::new();
    }
    pids.truncate(filled as usize);
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter_map(|pid| name(pid).map(|name| (pid, name)))
        .collect()
}

/// A process's name (libproc `proc_name`).
pub fn name(pid: i32) -> Option<String> {
    let mut buf = [0u8; 64];
    let len = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (len > 0).then(|| String::from_utf8_lossy(&buf[..len as usize]).into_owned())
}

/// The pid of a process's parent.
pub fn parent(pid: i32) -> Option<i32> {
    bsd_info(pid).map(|info| info.pbi_ppid as i32)
}

/// When a process started.
pub fn started(pid: i32) -> Option<std::time::SystemTime> {
    let info = bsd_info(pid)?;
    let since_epoch = std::time::Duration::from_secs(info.pbi_start_tvsec)
        + std::time::Duration::from_micros(info.pbi_start_tvusec);
    Some(std::time::UNIX_EPOCH + since_epoch)
}

/// A process's BSD info (libproc `PROC_PIDTBSDINFO`).
fn bsd_info(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    (read == size).then(|| unsafe { info.assume_init() })
}

/// `pid` listens for TCP connections on `port` (libproc `PROC_PIDFDSOCKETINFO`).
pub fn listens_on(pid: i32, port: u16) -> bool {
    fds(pid, libc::PROX_FDTYPE_SOCKET)
        .into_iter()
        .any(|fd| tcp_listener_port(pid, fd) == Some(port))
}

/// `struct socket_fdinfo` of `<sys/proc_info.h>`, which the `libc` crate does not
/// carry: its size and the offsets helm reads (`listens_on`'s test checks them).
const SOCKET_FDINFO_SIZE: usize = 792;
const PROC_PIDFDSOCKETINFO: libc::c_int = 3;
const SOI_KIND: usize = 256;
const INSI_LPORT: usize = 268;
const TCPSI_STATE: usize = 344;
const SOCKINFO_TCP: i32 = 2;
const TSI_S_LISTEN: i32 = 1;

/// The files `pid` holds open (libproc `PROC_PIDFDVNODEPATHINFO`).
pub fn open_files(pid: i32) -> Vec<PathBuf> {
    fds(pid, libc::PROX_FDTYPE_VNODE)
        .into_iter()
        .filter_map(|fd| file_path(pid, fd))
        .collect()
}

const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;

/// `struct vnode_fdinfowithpath` of `<sys/proc_info.h>`, its `proc_fileinfo` unread.
#[repr(C)]
struct FileInfo {
    opened: [u64; 3],
    vnode: libc::vnode_info_path,
}

fn file_path(pid: i32, fd: i32) -> Option<PathBuf> {
    let mut info = std::mem::MaybeUninit::<FileInfo>::zeroed();
    let size = std::mem::size_of::<FileInfo>() as libc::c_int;
    let read = unsafe {
        libc::proc_pidfdinfo(
            pid,
            fd,
            PROC_PIDFDVNODEPATHINFO,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let path = info.vnode.vip_path.as_flattened();
    let bytes = path.iter().map(|&byte| byte as u8);
    let path: Vec<u8> = bytes.take_while(|&byte| byte != 0).collect();
    Some(PathBuf::from(OsString::from_vec(path)))
}

/// The descriptors of `pid` of type `kind`.
fn fds(pid: i32, kind: libc::c_int) -> Vec<i32> {
    let fd_size = std::mem::size_of::<libc::proc_fdinfo>();
    let needed =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return Vec::new();
    }
    let mut fds = vec![
        libc::proc_fdinfo {
            proc_fd: 0,
            proc_fdtype: 0
        };
        needed as usize / fd_size + 8
    ];
    let filled = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            (fds.len() * fd_size) as libc::c_int,
        )
    };
    if filled <= 0 {
        return Vec::new();
    }
    fds.truncate(filled as usize / fd_size);
    fds.into_iter()
        .filter(|fd| fd.proc_fdtype == kind as u32)
        .map(|fd| fd.proc_fd)
        .collect()
}

/// The port socket `fd` of `pid` listens on, when it is a listening TCP socket.
fn tcp_listener_port(pid: i32, fd: i32) -> Option<u16> {
    let mut info = [0u8; SOCKET_FDINFO_SIZE];
    let read = unsafe {
        libc::proc_pidfdinfo(
            pid,
            fd,
            PROC_PIDFDSOCKETINFO,
            info.as_mut_ptr().cast(),
            SOCKET_FDINFO_SIZE as libc::c_int,
        )
    };
    if read as usize != SOCKET_FDINFO_SIZE {
        return None;
    }
    let int_at = |offset: usize| {
        let bytes: [u8; 4] = info[offset..offset + 4].try_into().ok()?;
        Some(i32::from_ne_bytes(bytes))
    };
    if int_at(SOI_KIND)? != SOCKINFO_TCP || int_at(TCPSI_STATE)? != TSI_S_LISTEN {
        return None;
    }
    // In network order in the low 16 bits, as `sockaddr_in` keeps it.
    Some(u16::from_be(int_at(INSI_LPORT)? as u16))
}

/// A process's argv (sysctl `KERN_PROCARGS2`). Empty if unreadable (another
/// user's process, race with its death) — comm-only degradation.
pub fn argv(pid: i32) -> Vec<String> {
    procargs(pid)
        .map(|buf| parse_procargs2(&buf).0)
        .unwrap_or_default()
}

/// The environment of process `pid`, `NAME=value` each.
pub fn environ(pid: i32) -> Vec<String> {
    procargs(pid)
        .map(|buf| parse_procargs2(&buf).1)
        .unwrap_or_default()
}

fn procargs(pid: i32) -> Option<Vec<u8>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size < 4 {
        return None;
    }
    let mut buf = vec![0u8; size];
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size < 4 {
        return None;
    }
    buf.truncate(size);
    Some(buf)
}

/// KERN_PROCARGS2 format: argc (i32) · NUL-terminated exec path · NUL
/// padding · argv[0..argc] NUL-separated · envp NUL-separated, up to an empty
/// string. Returns `(argv, envp)`.
fn parse_procargs2(buf: &[u8]) -> (Vec<String>, Vec<String>) {
    let argc = i32::from_ne_bytes(buf[..4].try_into().unwrap_or_default()).max(0) as usize;
    let rest = &buf[4..];
    // Skip the executable path then the padding.
    let exec_end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
    let mut i = exec_end;
    while i < rest.len() && rest[i] == 0 {
        i += 1;
    }
    let mut strings = rest[i..]
        .split(|b| *b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned());
    let argv = strings.by_ref().take(argc).collect();
    let envp = strings.take_while(|s| !s.is_empty()).collect();
    (argv, envp)
}
