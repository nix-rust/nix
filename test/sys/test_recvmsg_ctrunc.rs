// Test that the descriptors the kernel stores in a truncated SCM_RIGHTS control
// message are closed rather than leaked.
//
// These tests count this process's open descriptors, so they live in their own
// test binary: any other test in the same process that opens a file would change
// the count between the two reads.
#![cfg(linux_android)]

use nix::cmsg_space;
use nix::sys::socket::{
    recvmmsg, recvmsg, sendmsg, ControlMessage, MsgFlags, MultiHeaders,
};
use parking_lot::Mutex;
use std::io::{IoSlice, IoSliceMut};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixDatagram;

/// Both tests count this process's open descriptors, so they must not overlap.
static FD_COUNT_MTX: Mutex<()> = Mutex::new(());

fn open_fds() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

/// Send twenty descriptors over `send` and return the files that hold them.
/// The receiver's buffer decides how many of them fit.
fn send_twenty_descriptors(send: &UnixDatagram) -> Vec<std::fs::File> {
    let files: Vec<std::fs::File> = (0..20)
        .map(|_| std::fs::File::open("/dev/null").unwrap())
        .collect();
    let fds: Vec<RawFd> = files.iter().map(|f| f.as_raw_fd()).collect();
    let slice = [1u8];
    let iov = [IoSlice::new(&slice)];
    let cmsg = [ControlMessage::ScmRights(&fds)];
    sendmsg::<()>(send.as_raw_fd(), &iov, &cmsg, MsgFlags::empty(), None)
        .unwrap();
    files
}

/// When the control buffer is too small, the kernel installs as many
/// `SCM_RIGHTS` descriptors as fit, closes the rest and sets `MSG_CTRUNC`.
/// `RecvMsg::cmsgs()` refuses to iterate a truncated buffer, so the caller has
/// no way to reach those descriptors: they must not be left open.
///
/// The two buffer sizes are the two states a truncated receive can leave
/// behind, and each one is the only value that reaches its branch of
/// `close_truncated_cmsgs`. A buffer of `cmsg_space!([RawFd; 4])` holds the
/// control message header and four descriptors, so the kernel stores a
/// shortened message and the descriptors are closed by the loop. Eight bytes is
/// less than a `cmsghdr`, so the kernel stores nothing and reports a control
/// message length of zero, which is the early return.
#[test]
fn test_recvmsg_truncated_cmsgs_do_not_leak_fds() {
    let _guard = FD_COUNT_MTX.lock();

    for space_len in [cmsg_space!([RawFd; 4]).len(), 8] {
        let (send, receive) = UnixDatagram::pair().unwrap();
        let _files = send_twenty_descriptors(&send);

        let before = open_fds();
        let mut buf = [0u8; 8];
        let mut iovec = [IoSliceMut::new(&mut buf)];
        let mut space = vec![0u8; space_len];
        let msg = recvmsg::<()>(
            receive.as_raw_fd(),
            &mut iovec,
            Some(&mut space[..]),
            MsgFlags::empty(),
        )
        .unwrap();
        assert!(msg.flags.contains(MsgFlags::MSG_CTRUNC));
        assert!(
            msg.cmsgs().is_err(),
            "a truncated control buffer must not be iterated"
        );

        assert_eq!(
            before,
            open_fds(),
            "descriptors delivered in a truncated control message were left open"
        );
    }
}

/// The same check for the multi-message receive path.
#[test]
fn test_recvmmsg_truncated_cmsgs_do_not_leak_fds() {
    let _guard = FD_COUNT_MTX.lock();

    for space_len in [cmsg_space!([RawFd; 4]).len(), 8] {
        let (send, receive) = UnixDatagram::pair().unwrap();
        let _files = send_twenty_descriptors(&send);

        let before = open_fds();
        let mut buf = [0u8; 8];
        let mut iovec = [[IoSliceMut::new(&mut buf)]];
        let mut data =
            MultiHeaders::<()>::preallocate(1, Some(vec![0u8; space_len]));
        let msgs: Vec<_> = recvmmsg(
            receive.as_raw_fd(),
            &mut data,
            iovec.iter_mut(),
            MsgFlags::empty(),
            None,
        )
        .unwrap()
        .collect();
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].flags.contains(MsgFlags::MSG_CTRUNC));
        assert!(
            msgs[0].cmsgs().is_err(),
            "a truncated control buffer must not be iterated"
        );

        assert_eq!(
            before,
            open_fds(),
            "descriptors delivered in a truncated control message were left open"
        );
    }
}
