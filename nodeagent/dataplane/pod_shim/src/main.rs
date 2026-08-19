// pod_shim — the in-container TSOT data-plane agent.
//
// Lives inside each function container. It connects to the nodeagent's
// per-pod TSOT seqpacket socket (bind-mounted into the container), registers
// itself with a PodRegister, and then waits for PodConnect messages. Each
// PodConnect carries, via SCM_RIGHTS, the file descriptor of a TCP connection
// that the gateway opened through the nodeagent's muxer. For each such fd the
// shim splices bytes bidirectionally between that fd and a fresh loopback
// connection to the function server (127.0.0.1:<PodConnect.port>), so the
// function server needs zero awareness of TSOT — it just accepts normally.
//
// This is deliberately a tiny, blocking, dependency-light binary (libc + nix
// only; no tokio runtime), so it can be statically baked into function base
// images without pulling in the whole nodeagent stack.

use std::io::{Read, Write};
use std::os::fd::RawFd;
use std::os::unix::io::FromRawFd;

use nix::sys::socket::{
    connect, recvmsg, socket, AddressFamily, ControlMessageOwned, MsgFlags, SockAddr, SockFlag,
    SockType,
};
use nix::sys::uio::IoVec;

const BUFFER_SIZE: usize = 65536;

fn encode_pod_register(pod_id: &str) -> Vec<u8> {
    // field 1 (PodId, string): wire type 2 (length-delimited)
    let mut out = Vec::new();
    out.push(0x0A);
    encode_varint(pod_id.len() as u64, &mut out);
    out.extend_from_slice(pod_id.as_bytes());
    out
}

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

// Minimal protobuf decoder for PodConnect { uint64 msg_id=1; uint32 addr=2;
// uint32 port=3; }. Returns (msg_id, addr, port).
fn decode_pod_connect(buf: &[u8]) -> Option<(u64, u32, u32)> {
    let mut msg_id = 0u64;
    let mut addr = 0u32;
    let mut port = 0u32;
    let mut pos = 0usize;
    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match (field, wire) {
            (1, 0) => msg_id = read_varint(buf, &mut pos)?,
            (2, 0) => addr = read_varint(buf, &mut pos)? as u32,
            (3, 0) => port = read_varint(buf, &mut pos)? as u32,
            (_, 0) => {
                read_varint(buf, &mut pos)?;
            }
            (_, 2) => {
                let len = read_varint(buf, &mut pos)? as usize;
                pos += len;
                if pos > buf.len() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some((msg_id, addr, port))
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        result |= ((byte & 0x7F) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: pod_shim <pod_id> <socket_path>");
        std::process::exit(1);
    }
    let pod_id = args[1].clone();
    let sock_path = args[2].clone();

    let fd = match socket(
        AddressFamily::Unix,
        SockType::SeqPacket,
        SockFlag::empty(),
        None,
    ) {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("pod_shim: socket: {}", e);
            std::process::exit(1);
        }
    };

    let addr = match SockAddr::new_unix(sock_path.as_str()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pod_shim: bad socket path {}: {}", sock_path, e);
            std::process::exit(1);
        }
    };

    if let Err(e) = connect(fd, &addr) {
        eprintln!("pod_shim: connect {}: {}", sock_path, e);
        std::process::exit(1);
    }

    let register = encode_pod_register(&pod_id);
    if let Err(e) = send_all(fd, &register) {
        eprintln!("pod_shim: send PodRegister: {}", e);
        std::process::exit(1);
    }
    println!("pod_shim: registered as {} on {}", pod_id, sock_path);

    let mut data_buf = [0u8; 1024];
    let mut cmsg_buf: Vec<u8> = Vec::with_capacity(512);

    loop {
        let mut iov = [IoVec::from_mut_slice(&mut data_buf)];
        let res = match recvmsg(fd, &mut iov, Some(&mut cmsg_buf), MsgFlags::empty()) {
            Ok(msg) => msg,
            Err(e) => {
                if e == nix::errno::Errno::EINTR {
                    continue;
                }
                eprintln!("pod_shim: recvmsg: {}", e);
                break;
            }
        };

        let n = res.bytes;

        // Collect every received fd. nix 0.23 does NOT close ScmRights fds on
        // drop, so ownership is ours: on the success path we take the first fd
        // and close any extras; on error paths we close them all to avoid leaks.
        let mut received_fds: Vec<RawFd> = Vec::new();
        for cm in res.cmsgs() {
            if let ControlMessageOwned::ScmRights(fds) = cm {
                received_fds.extend(fds);
            }
        }

        let connect = match decode_pod_connect(&data_buf[..n]) {
            Some(c) => c,
            None => {
                eprintln!("pod_shim: bad PodConnect datagram ({} bytes)", n);
                close_fds(&received_fds);
                continue;
            }
        };

        let fd0 = match received_fds.first() {
            Some(&fd0) => fd0,
            None => {
                eprintln!(
                    "pod_shim: PodConnect msg_id={} addr={} port={} carried no fd",
                    connect.0, connect.1, connect.2
                );
                close_fds(&received_fds);
                continue;
            }
        };

        println!(
            "pod_shim: got connection msg_id={} addr={} port={} fd={}",
            connect.0, connect.1, connect.2, fd0
        );

        // Take ownership of the first fd; close any surplus fds in the message.
        let conn = unsafe { std::net::TcpStream::from_raw_fd(fd0) };
        close_fds(&received_fds[1..]);

        let upstream = match connect_to_function(connect.2 as u16) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "pod_shim: cannot reach function server on 127.0.0.1:{}: {}",
                    connect.2, e
                );
                drop(conn);
                continue;
            }
        };

        std::thread::spawn(move || {
            splice(conn, upstream);
        });
    }
}

fn close_fds(fds: &[RawFd]) {
    for &fd in fds {
        // Safe: these are real, owned fds received from the kernel via SCM_RIGHTS
        // and not otherwise referenced.
        unsafe {
            libc::close(fd);
        }
    }
}

fn send_all(fd: RawFd, buf: &[u8]) -> std::io::Result<()> {
    let mut off = 0usize;
    while off < buf.len() {
        let n = unsafe {
            libc::write(
                fd,
                buf.as_ptr().add(off) as *const libc::c_void,
                buf.len() - off,
            )
        };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        off += n as usize;
    }
    Ok(())
}

fn connect_to_function(port: u16) -> std::io::Result<std::net::TcpStream> {
    use std::net::{Ipv4Addr, SocketAddrV4};
    let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    std::net::TcpStream::connect(addr)
}

// Bidirectional copy between a handed-off connection and the function server's
// loopback connection. Two threads, one per direction; when either side closes,
// the other side is shut down so both directions wind down. Clone failures are
// handled gracefully (no panic) so a transient error can't kill the shim.
fn splice(mut a: std::net::TcpStream, mut b: std::net::TcpStream) {
    match (a.try_clone(), b.try_clone()) {
        (Ok(a2), Ok(b2)) => {
            let mut a2 = a2;
            let mut b2 = b2;
            let h1 = std::thread::spawn(move || copy_loop(&mut a, &mut b));
            let h2 = std::thread::spawn(move || copy_loop(&mut b2, &mut a2));
            let _ = h1.join();
            let _ = h2.join();
        }
        _ => {
            eprintln!("pod_shim: splice: failed to clone connection; closing");
            let _ = a.shutdown(std::net::Shutdown::Both);
            let _ = b.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn copy_loop(src: &mut std::net::TcpStream, dst: &mut std::net::TcpStream) {
    let mut buf = [0u8; BUFFER_SIZE];
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        match dst.write_all(&buf[..n]) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                let _ = dst.shutdown(std::net::Shutdown::Both);
                return;
            }
        }
    }
    let _ = dst.shutdown(std::net::Shutdown::Write);
    let _ = src.shutdown(std::net::Shutdown::Read);
}
