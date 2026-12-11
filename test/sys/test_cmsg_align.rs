// Verify that control-message send/receive paths do not assume heap
// allocations with 1-byte alignment (such as `Vec<u8>`) are aligned to
// `cmsghdr`. This runs in its own test binary because it installs a custom
// `#[global_allocator]`.
#![cfg(not(target_os = "redox"))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;

struct UnalignedByteAlloc;

unsafe impl GlobalAlloc for UnalignedByteAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() == 1 && layout.size() > 0 {
            let Some(size) = layout.size().checked_add(1) else {
                return ptr::null_mut();
            };
            let Ok(padded) = Layout::from_size_align(size, 2) else {
                return ptr::null_mut();
            };
            let base = unsafe { System.alloc(padded) };
            if base.is_null() {
                return ptr::null_mut();
            }
            unsafe { base.add(1) }
        } else {
            unsafe { System.alloc(layout) }
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if layout.align() == 1 && layout.size() > 0 {
            let padded = Layout::from_size_align(layout.size() + 1, 2).unwrap();
            unsafe { System.dealloc(ptr.sub(1), padded) };
        } else {
            unsafe { System.dealloc(ptr, layout) };
        }
    }
}

#[global_allocator]
static ALLOC: UnalignedByteAlloc = UnalignedByteAlloc;

#[cfg_attr(target_os = "cygwin", ignore)]
#[test]
fn test_sendmsg_recvmsg_with_unaligned_byte_allocator() {
    use nix::cmsg_space;
    use nix::sys::socket::{
        recvmsg, sendmsg, socketpair, AddressFamily, ControlMessage,
        ControlMessageOwned, MsgFlags, SockFlag, SockType,
    };
    use nix::unistd::{close, pipe, read, write};
    use std::io::{IoSlice, IoSliceMut};
    use std::os::fd::{AsRawFd, BorrowedFd, RawFd};

    let (fd1, fd2) = socketpair(
        AddressFamily::Unix,
        SockType::Stream,
        None,
        SockFlag::empty(),
    )
    .unwrap();
    let (r, w) = pipe().unwrap();

    let iov = [IoSlice::new(b"hello")];
    let fds = [r.as_raw_fd()];
    let cmsg = ControlMessage::ScmRights(&fds);
    assert_eq!(
        sendmsg::<()>(fd1.as_raw_fd(), &iov, &[cmsg], MsgFlags::empty(), None)
            .unwrap(),
        5
    );

    let mut buf = [0u8; 5];
    let mut iov = [IoSliceMut::new(&mut buf[..])];
    let mut cmsgspace = cmsg_space!([RawFd; 1]);
    assert_eq!(cmsgspace.as_ptr() as usize % 2, 1);
    let msg = recvmsg::<()>(
        fd2.as_raw_fd(),
        &mut iov,
        Some(&mut cmsgspace),
        MsgFlags::empty(),
    )
    .unwrap();

    let mut received_r = None;
    for cmsg in msg.cmsgs().unwrap() {
        if let ControlMessageOwned::ScmRights(recvd_fds) = cmsg {
            assert_eq!(received_r, None);
            assert_eq!(recvd_fds.len(), 1);
            received_r = Some(recvd_fds[0]);
        } else {
            panic!("unexpected cmsg: {cmsg:?}");
        }
    }
    assert_eq!(msg.bytes, 5);
    assert!(!msg
        .flags
        .intersects(MsgFlags::MSG_TRUNC | MsgFlags::MSG_CTRUNC));

    let received_r = received_r.expect("Did not receive passed fd");
    write(&w, b"world").unwrap();
    let mut out = [0u8; 5];
    // SAFETY: `received_r` is a valid open fd returned by `recvmsg` and closed below.
    let borrowed = unsafe { BorrowedFd::borrow_raw(received_r) };
    read(borrowed, &mut out).unwrap();
    assert_eq!(&out[..], b"world");
    close(received_r).unwrap();
}

#[cfg(any(linux_android, target_os = "freebsd", target_os = "netbsd"))]
#[test]
fn test_sendmmsg_recvmmsg_with_unaligned_byte_allocator() {
    use nix::cmsg_space;
    use nix::sys::socket::{
        recvmmsg, sendmmsg, socketpair, AddressFamily, ControlMessage,
        ControlMessageOwned, MsgFlags, MultiHeaders, SockFlag, SockType,
    };
    use nix::unistd::{close, pipe};
    use std::io::{IoSlice, IoSliceMut};
    use std::os::fd::{AsRawFd, RawFd};

    let (a, b) = socketpair(
        AddressFamily::Unix,
        SockType::Datagram,
        None,
        SockFlag::empty(),
    )
    .unwrap();
    let (r, _w) = pipe().unwrap();

    let mut send_headers =
        MultiHeaders::<()>::preallocate(2, Some(cmsg_space!([RawFd; 1])));
    let fds = [r.as_raw_fd()];
    let iovs = [[IoSlice::new(b"x")], [IoSlice::new(b"y")]];
    let cmsgs = [ControlMessage::ScmRights(&fds)];
    let sent = sendmmsg(
        a.as_raw_fd(),
        &mut send_headers,
        &iovs,
        [None, None],
        cmsgs,
        MsgFlags::empty(),
    )
    .unwrap();
    assert_eq!(sent.count(), 2);

    let mut rbuf0 = [0u8; 4];
    let mut rbuf1 = [0u8; 4];
    let mut riovs =
        [[IoSliceMut::new(&mut rbuf0)], [IoSliceMut::new(&mut rbuf1)]];
    let odd_cap = cmsg_space!([RawFd; 1]).len() + 1;
    let mut recv_headers =
        MultiHeaders::<()>::preallocate(2, Some(vec![0u8; odd_cap]));
    let received: Vec<_> = recvmmsg(
        b.as_raw_fd(),
        &mut recv_headers,
        &mut riovs,
        MsgFlags::empty(),
        None,
    )
    .unwrap()
    .collect();
    assert_eq!(received.len(), 2);
    for msg in received {
        let mut got_fd = None;
        for cmsg in msg.cmsgs().unwrap() {
            if let ControlMessageOwned::ScmRights(recvd_fds) = cmsg {
                assert_eq!(recvd_fds.len(), 1);
                got_fd = Some(recvd_fds[0]);
            }
        }
        close(got_fd.expect("expected ScmRights fd")).unwrap();
    }
}
