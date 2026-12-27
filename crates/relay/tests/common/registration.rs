use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

pub fn post(addr: SocketAddr, code: &str, body: &[u8]) -> u16 {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut bytes=format!("POST /internal/watch-key?room={code} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).into_bytes();
    bytes.extend(body);
    s.write_all(&bytes).unwrap();
    let mut b = [0u8; 12];
    s.read_exact(&mut b).unwrap();
    std::str::from_utf8(&b[9..]).unwrap().parse().unwrap()
}
pub fn install(addr: SocketAddr, code: &str, ticket: &proto::WatchTicket) -> proto::WatchKey {
    let key = proto::WatchKey([73; 16]);
    let mut body = ticket.0.to_vec();
    body.extend(key.0);
    assert_eq!(post(addr, code, &body), 200);
    key
}
