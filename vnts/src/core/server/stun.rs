use std::net::{IpAddr, SocketAddr, SocketAddrV4};

const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_RESPONSE: u16 = 0x0101;
const MAGIC_COOKIE: u32 = 0x2112_A442;
const MAGIC_COOKIE_BYTES: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// 判断UDP数据是否为STUN Binding请求。
/// 必须在vnt协议解析和WireGuard握手判断之前调用，避免被当作普通vnt包或wg握手包处理。
pub fn maybe_stun(buf: &[u8]) -> bool {
    if buf.len() < 20 {
        return false;
    }
    let msg_type = u16::from_be_bytes([buf[0], buf[1]]);
    if msg_type != STUN_BINDING_REQUEST {
        return false;
    }
    let cookie = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    cookie == MAGIC_COOKIE
}

/// 处理STUN Binding请求，返回Binding成功响应。
/// 只复用当前服务端口回显客户端来源地址，不处理ChangeRequest，避免额外占用端口。
pub fn handle(buf: &[u8], addr: SocketAddr) -> Option<Vec<u8>> {
    if !maybe_stun(buf) {
        return None;
    }
    let mut tid = [0u8; 12];
    tid.copy_from_slice(&buf[8..20]);
    let addr = normalize_addr(addr);

    let mut attrs = Vec::with_capacity(48);
    append_attr(
        &mut attrs,
        ATTR_MAPPED_ADDRESS,
        &mapped_address_value(addr, false, &tid),
    );
    append_attr(
        &mut attrs,
        ATTR_XOR_MAPPED_ADDRESS,
        &mapped_address_value(addr, true, &tid),
    );

    let mut rs = Vec::with_capacity(20 + attrs.len());
    rs.extend_from_slice(&STUN_BINDING_RESPONSE.to_be_bytes());
    rs.extend_from_slice(&(attrs.len() as u16).to_be_bytes());
    rs.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
    rs.extend_from_slice(&tid);
    rs.extend_from_slice(&attrs);
    log::debug!("stun binding response {} -> {:?}", addr, rs.len());
    Some(rs)
}

/// 双栈监听时IPv4客户端会被识别为IPv4映射的IPv6地址，需要还原成IPv4返回
fn normalize_addr(addr: SocketAddr) -> SocketAddr {
    match addr.ip() {
        IpAddr::V4(_) => addr,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => SocketAddr::V4(SocketAddrV4::new(v4, addr.port())),
            None => addr,
        },
    }
}

fn mapped_address_value(addr: SocketAddr, xor: bool, tid: &[u8; 12]) -> Vec<u8> {
    match addr {
        SocketAddr::V4(v4) => {
            let ip = v4.ip().octets();
            let port = v4.port();
            let mut value = Vec::with_capacity(8);
            value.push(0);
            value.push(1);
            let port = if xor { port ^ 0x2112 } else { port };
            value.extend_from_slice(&port.to_be_bytes());
            let mut bytes = ip;
            if xor {
                for i in 0..4 {
                    bytes[i] ^= MAGIC_COOKIE_BYTES[i];
                }
            }
            value.extend_from_slice(&bytes);
            value
        }
        SocketAddr::V6(v6) => {
            let ip = v6.ip().octets();
            let port = v6.port();
            let mut value = Vec::with_capacity(20);
            value.push(0);
            value.push(2);
            let port = if xor { port ^ 0x2112 } else { port };
            value.extend_from_slice(&port.to_be_bytes());
            let mut bytes = ip;
            if xor {
                let mut key = [0u8; 16];
                key[0..4].copy_from_slice(&MAGIC_COOKIE_BYTES);
                key[4..16].copy_from_slice(tid);
                for i in 0..16 {
                    bytes[i] ^= key[i];
                }
            }
            value.extend_from_slice(&bytes);
            value
        }
    }
}

fn append_attr(out: &mut Vec<u8>, attr_type: u16, value: &[u8]) {
    out.extend_from_slice(&attr_type.to_be_bytes());
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value);
    let pad = (4 - value.len() % 4) % 4;
    for _ in 0..pad {
        out.push(0);
    }
}
