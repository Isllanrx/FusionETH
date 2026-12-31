#[derive(Debug, PartialEq)]
pub enum Request {
    Local {
        path: String,
    },
    Tunnel {
        host: String,
        port: u16,
    },
    Forward {
        host: String,
        port: u16,
        head: String,
    },
}

pub fn parse(head: &str) -> Option<Request> {
    let (line, headers) = head.split_once("\r\n")?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if method == "CONNECT" {
        let (host, port) = authority(target, 443)?;
        return Some(Request::Tunnel { host, port });
    }
    if target.starts_with('/') {
        return Some(Request::Local {
            path: target.to_owned(),
        });
    }
    let rest = target.strip_prefix("http://")?;
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, port) = authority(&rest[..split], 80)?;
    let path = &rest[split..];
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(Request::Forward {
        host,
        port,
        head: format!(
            "{method} {slash}{path} {version}\r\n{}",
            forward_headers(headers)
        ),
    })
}

fn authority(value: &str, default_port: u16) -> Option<(String, u16)> {
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (value, default_port),
    };
    (!host.is_empty()).then(|| (host.to_ascii_lowercase(), port))
}

fn forward_headers(headers: &str) -> String {
    let named = |line: &str, name: &str| {
        line.split_once(':')
            .is_some_and(|(found, _)| found.eq_ignore_ascii_case(name))
    };
    let lines = || headers.split("\r\n").filter(|line| !line.is_empty());
    let upgrade = lines().any(|line| named(line, "upgrade"));
    let mut result: String = lines()
        .filter(|line| !named(line, "proxy-connection") && !named(line, "proxy-authorization"))
        .filter(|line| upgrade || !(named(line, "connection") || named(line, "keep-alive")))
        .map(|line| format!("{line}\r\n"))
        .collect();
    if !upgrade {
        result.push_str("Connection: close\r\n");
    }
    result + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_connect() {
        let request = parse("CONNECT Exemplo.com:8443 HTTP/1.1\r\n\r\n").unwrap();
        let expected = Request::Tunnel {
            host: "exemplo.com".into(),
            port: 8443,
        };
        assert_eq!(request, expected);
    }

    #[test]
    fn rewrites_absolute_target_and_closes_connection() {
        let head = "GET http://a.com/x?y=1 HTTP/1.1\r\nHost: a.com\r\nProxy-Connection: keep-alive\r\nConnection: keep-alive\r\n\r\n";
        let Some(Request::Forward { host, port, head }) = parse(head) else {
            panic!("esperado Forward");
        };
        assert_eq!((host.as_str(), port), ("a.com", 80));
        assert_eq!(
            head,
            "GET /x?y=1 HTTP/1.1\r\nHost: a.com\r\nConnection: close\r\n\r\n"
        );
    }

    #[test]
    fn rejects_malformed_input() {
        for head in [
            "",
            "GET\r\n\r\n",
            "GET ftp://a HTTP/1.1\r\n\r\n",
            "CONNECT :1 HTTP/1.1\r\n\r\n",
            "CONNECT a:99999 HTTP/1.1\r\n\r\n",
        ] {
            assert_eq!(parse(head), None, "{head:?}");
        }
    }
}
