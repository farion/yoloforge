use super::*;

pub(super) fn reserved(name: &str) -> bool {
    matches!(
        name,
        "host"
            | "connection"
            | "content-type"
            | "content-length"
            | "transfer-encoding"
            | "cookie"
            | "accept"
            | "last-event-id"
            | "te"
            | "trailer"
            | "upgrade"
            | "expect"
    ) || name.starts_with("proxy-")
        || name.starts_with("mcp-")
}

pub(super) fn permitted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && !ip.is_unspecified()
                && !ip.is_broadcast()
                && ip.octets()[0] != 0
                && ip.octets() != [100, 100, 100, 200]
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4() {
                return permitted_ip(mapped.into());
            }
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_unicast_link_local()
                && !ip.is_multicast()
        }
    }
}

pub(super) fn valid_url(raw: &str) -> Option<url::Url> {
    let url = url::Url::parse(raw).ok()?;
    (raw.len() <= 1024
        && url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.query().is_none()
        && match url.host()? {
            url::Host::Domain(name) => {
                !name.trim_end_matches('.').eq_ignore_ascii_case("localhost")
            }
            url::Host::Ipv4(ip) => permitted_ip(ip.into()),
            url::Host::Ipv6(ip) => permitted_ip(ip.into()),
        })
    .then_some(url)
}
