//! HTTP(S) for desktop apps (the browser, `curl` in the terminal). Owner: G3.
//! Requests are started here and progressed by the network service's poll;
//! apps poll `http_poll` on `Tick`.

use aion_gui::{HttpPoll, RequestId};
use alloc::string::String;

/// "offline", "connecting" or the IPv4 address (status bar, Settings).
pub fn status() -> String {
    crate::svc::net::status()
}

pub fn http_request(
    _method: &str,
    url: &str,
    _headers: &[(String, String)],
    _body: &[u8],
) -> Result<RequestId, String> {
    Err(alloc::format!("{url}: network not available yet"))
}

pub fn http_poll(_id: RequestId) -> HttpPoll {
    HttpPoll::Failed(String::from("network not available yet"))
}
