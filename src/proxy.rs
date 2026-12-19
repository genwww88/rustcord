//! Прокси с авторизацией.
//!
//! Chromium не умеет передавать логин/пароль в `--proxy-server`, поэтому
//! поднимаем локальный HTTP-прокси на 127.0.0.1, а он уже ходит к настоящему
//! прокси: для HTTP добавляет `Proxy-Authorization: Basic …`, для SOCKS5
//! проходит авторизацию по RFC 1929.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Scheme {
    Http,
    Socks5,
}

pub struct Upstream {
    scheme: Scheme,
    host: String,
    port: u16,
    user: Option<String>,
    password: Option<String>,
}

fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Декодирует percent-encoding в логине/пароле прокси (`%40`, `%3A` и т.п.).
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                out.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn split_host_port(value: &str) -> Option<(String, u16)> {
    let (host, port) = value.rsplit_once(':')?;
    let host = host.trim_matches(|c| c == '[' || c == ']').to_string();
    let port = port.parse().ok()?;
    Some((host, port))
}

impl Upstream {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let mut value = raw.trim();
        if value.is_empty() {
            return Err("пустой адрес прокси".into());
        }

        let mut scheme = Scheme::Http;
        if let Some((prefix, rest)) = value.split_once("://") {
            scheme = match prefix.to_ascii_lowercase().as_str() {
                "socks5" | "socks5h" | "socks" => Scheme::Socks5,
                "http" => Scheme::Http,
                "https" => {
                    return Err(
                        "https-прокси не поддерживается: используйте http:// или socks5://".into(),
                    )
                }
                other => return Err(format!("неизвестный тип прокси: {other}")),
            };
            value = rest;
        }

        let (authority, user, password) = match value.rsplit_once('@') {
            Some((creds, host)) => {
                let (user, password) = creds.split_once(':').unwrap_or((creds, ""));
                let user = percent_decode(user);
                let password = percent_decode(password);
                if user.len() > 255 || password.len() > 255 {
                    return Err("логин или пароль прокси длиннее 255 байт".into());
                }
                (host, Some(user), Some(password))
            }
            None => (value, None, None),
        };

        let (host, port) = split_host_port(authority).ok_or("адрес должен быть host:port")?;

        Ok(Self {
            scheme,
            host,
            port,
            user,
            password,
        })
    }

    fn auth_header(&self) -> Option<String> {
        match (&self.user, &self.password) {
            (Some(user), Some(password)) => {
                let raw = format!("{user}:{password}");
                Some(format!("Basic {}", base64(raw.as_bytes())))
            }
            _ => None,
        }
    }

    fn has_credentials(&self) -> bool {
        self.user.is_some()
    }

    /// Устанавливает соединение с target через прокси и возвращает поток.
    fn connect_through(&self, target_host: &str, target_port: u16) -> Result<TcpStream, String> {
        let mut stream = TcpStream::connect((self.host.as_str(), self.port))
            .map_err(|e| format!("не удалось подключиться к прокси {}:{}: {e}", self.host, self.port))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
        let _ = stream.set_nodelay(true);

        match self.scheme {
            Scheme::Http => {
                let auth = self
                    .auth_header()
                    .map(|value| format!("Proxy-Authorization: {value}\r\n"))
                    .unwrap_or_default();
                let request = format!(
                    "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n{auth}\r\n"
                );
                stream
                    .write_all(request.as_bytes())
                    .map_err(|e| format!("прокси не принял CONNECT: {e}"))?;

                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).map_err(|e| e.to_string())? == 0 {
                        return Err("прокси закрыл соединение при CONNECT".into());
                    }
                    head.push(byte[0]);
                    if head.len() > 8192 {
                        return Err("слишком длинный ответ прокси".into());
                    }
                }
                let text = String::from_utf8_lossy(&head).to_string();
                let status_line = text.lines().next().unwrap_or("");
                let status_code = status_line.split_whitespace().nth(1).unwrap_or("");
                if status_code != "200" {
                    return Err(format!("прокси отказал: {status_line}"));
                }
            }
            Scheme::Socks5 => {
                socks5_handshake(&mut stream, self, target_host, target_port)?;
            }
        }

        let _ = stream.set_read_timeout(None);
        Ok(stream)
    }
}

fn socks5_handshake(
    stream: &mut TcpStream,
    upstream: &Upstream,
    target_host: &str,
    target_port: u16,
) -> Result<(), String> {
    let with_auth = upstream.has_credentials();
    let greeting: [u8; 4] = if with_auth {
        [0x05, 0x02, 0x00, 0x02]
    } else {
        [0x05, 0x01, 0x00, 0x00]
    };
    let len = if with_auth { 4 } else { 3 };
    stream.write_all(&greeting[..len]).map_err(|e| e.to_string())?;

    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply).map_err(|e| e.to_string())?;
    if reply[0] != 0x05 {
        return Err("прокси не SOCKS5".into());
    }
    if reply[1] == 0x02 {
        let user = upstream.user.clone().unwrap_or_default();
        let password = upstream.password.clone().unwrap_or_default();
        let mut auth = vec![0x01, user.len() as u8];
        auth.extend_from_slice(user.as_bytes());
        auth.push(password.len() as u8);
        auth.extend_from_slice(password.as_bytes());
        stream.write_all(&auth).map_err(|e| e.to_string())?;
        let mut status = [0u8; 2];
        stream.read_exact(&mut status).map_err(|e| e.to_string())?;
        if status[1] != 0x00 {
            return Err("прокси отклонил логин/пароль".into());
        }
    } else if reply[1] != 0x00 {
        return Err("прокси требует неподдерживаемую авторизацию".into());
    }

    let mut request = vec![0x05, 0x01, 0x00];
    if let Ok(ip) = target_host.parse::<std::net::Ipv4Addr>() {
        request.push(0x01);
        request.extend_from_slice(&ip.octets());
    } else if let Ok(ip) = target_host.parse::<std::net::Ipv6Addr>() {
        request.push(0x04);
        request.extend_from_slice(&ip.octets());
    } else {
        let bytes = target_host.as_bytes();
        if bytes.len() > 255 || bytes.is_empty() {
            return Err("слишком длинное имя хоста для SOCKS5".into());
        }
        request.push(0x03);
        request.push(bytes.len() as u8);
        request.extend_from_slice(bytes);
    }
    request.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&request).map_err(|e| e.to_string())?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).map_err(|e| e.to_string())?;
    if head[1] != 0x00 {
        return Err(format!("SOCKS5 отказал (код {})", head[1]));
    }
    let skip = match head[3] {
        0x01 => 4,
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).map_err(|e| e.to_string())?;
            len[0] as usize
        }
        0x04 => 16,
        _ => return Err("неизвестный адрес в ответе SOCKS5".into()),
    };
    let mut drain = vec![0u8; skip + 2];
    stream.read_exact(&mut drain).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_head(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut byte).map_err(|e| e.to_string())?;
        if read == 0 {
            return Err("клиент закрыл соединение".into());
        }
        head.push(byte[0]);
        if head.len() > 64 * 1024 {
            return Err("слишком большой запрос".into());
        }
    }
    Ok(head)
}

fn tunnel(mut client: TcpStream, mut upstream: TcpStream) {
    let client_clone = client.try_clone();
    let upstream_clone = upstream.try_clone();

    if let (Ok(mut client_read), Ok(mut upstream_write)) = (client_clone, upstream_clone) {
        let handle = std::thread::spawn(move || {
            let _ = std::io::copy(&mut client_read, &mut upstream_write);
            let _ = upstream_write.shutdown(std::net::Shutdown::Write);
        });
        let _ = std::io::copy(&mut upstream, &mut client);
        let _ = client.shutdown(std::net::Shutdown::Write);
        let _ = handle.join();
    }
}

fn handle_client(client: TcpStream, upstream: std::sync::Arc<Upstream>) {
    let _ = client.set_nodelay(true);
    let _ = client.set_read_timeout(Some(Duration::from_secs(20)));
    let mut client = client;

    let head = match read_head(&mut client) {
        Ok(head) => head,
        Err(_) => return,
    };
    let text = String::from_utf8_lossy(&head).to_string();
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_host_port(&target) else {
            let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
            return;
        };
        match upstream.connect_through(&host, port) {
            Ok(remote) => {
                let _ = client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                tunnel(client, remote);
            }
            Err(err) => {
                let body = format!("прокси недоступен: {err}");
                let response = format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = client.write_all(response.as_bytes());
            }
        }
        return;
    }

    // Обычный HTTP: забираем host:port из абсолютного URI.
    let without_scheme = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
        .unwrap_or(&target);
    let authority = without_scheme.split('/').next().unwrap_or(without_scheme);
    let (host, port) = split_host_port(authority).unwrap_or((authority.to_string(), 80));

    let Ok(mut remote) = upstream.connect_through(&host, port) else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
        return;
    };

    // Переписываем строку запроса в origin-form и убираем лишние заголовки.
    let mut rest = String::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("proxy-authorization:") || lower.starts_with("proxy-connection:") {
            continue;
        }
        rest.push_str(line);
        rest.push_str("\r\n");
    }
    let path = without_scheme
        .strip_prefix(authority)
        .unwrap_or("/");
    let path = if path.is_empty() { "/" } else { path };
    let rebuilt = format!("{method} {path} HTTP/1.1\r\n{rest}\r\n");
    let _ = remote.write_all(rebuilt.as_bytes());
    tunnel(client, remote);
}

/// Поднимает локальный прокси и возвращает строку для `--proxy-server`.
pub fn start(upstream: Upstream) -> Result<String, String> {
    static PORT: OnceLock<u16> = OnceLock::new();

    if let Some(port) = PORT.get() {
        return Ok(format!("http://127.0.0.1:{port}"));
    }

    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let _ = PORT.set(port);

    let shared = std::sync::Arc::new(upstream);
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            match incoming {
                Ok(client) => {
                    let upstream = shared.clone();
                    std::thread::spawn(move || handle_client(client, upstream));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    });

    Ok(format!("http://127.0.0.1:{port}"))
}

/// Готовит аргумент `--proxy-server` с учётом авторизации.
pub fn proxy_argument(raw: &str) -> Result<String, String> {
    let upstream = Upstream::parse(raw)?;
    if upstream.has_credentials() {
        start(upstream)
    } else {
        let scheme = match upstream.scheme {
            Scheme::Http => "http",
            Scheme::Socks5 => "socks5",
        };
        Ok(format!("{scheme}://{}:{}", upstream.host, upstream.port))
    }
}
