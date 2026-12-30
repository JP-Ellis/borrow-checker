//! Opening the web app in the user's browser.

use core::net::IpAddr;
use core::net::Ipv4Addr;
use core::net::Ipv6Addr;
use core::net::SocketAddr;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::process::Stdio;

use url::Url;

/// The address at which a browser on this machine reaches a server bound to
/// `bound`.
///
/// With sign-in on, that is `public`, the only address where a sign-in can
/// finish. A server on every interface has no address of its own, so the
/// browser gets the loopback one.
///
/// # Arguments
///
/// * `bound` - The address the server listens on.
/// * `public` - `[server.auth] public-url`, when the server signs people in.
///
/// # Returns
///
/// The address to open.
fn url_for(bound: SocketAddr, public: Option<&Url>) -> String {
    if let Some(url) = public {
        return url.to_string();
    }
    let ip = match bound.ip() {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED) => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip @ (IpAddr::V4(_) | IpAddr::V6(_)) => ip,
    };
    format!("http://{}/", SocketAddr::new(ip, bound.port()))
}

/// Opens the server in the default browser, or logs a warning. The arguments
/// are those of [`url_for`].
///
/// It returns at once: some launchers run until the browser closes.
pub(crate) fn open(bound: SocketAddr, public: Option<&Url>) {
    let url = url_for(bound, public);
    std::thread::spawn(move || {
        if let Err(error) = launch(&url) {
            tracing::warn!(%url, %error, "no browser started; open the address yourself");
        }
    });
}

/// Tries each of the platform's launchers until one succeeds.
///
/// # Errors
///
/// Returns the last failure of a launcher that is installed.
fn launch(url: &str) -> std::io::Result<()> {
    let mut result = Err(std::io::Error::other("no browser launcher is installed"));
    for mut command in open::commands(url) {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Ctrl-C stops the server, and must leave the browser open.
        #[cfg(unix)]
        command.process_group(0);
        result = match command.status() {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => Err(std::io::Error::other(format!(
                "{} failed: {status}",
                command.get_program().display()
            ))),
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => Err(error),
        };
    }
    result
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::loopback("127.0.0.1:7171", None, "http://127.0.0.1:7171/")]
    #[case::one_interface("100.64.0.10:7171", None, "http://100.64.0.10:7171/")]
    #[case::every_interface("0.0.0.0:7171", None, "http://127.0.0.1:7171/")]
    #[case::ipv6_loopback("[::1]:7171", None, "http://[::1]:7171/")]
    #[case::ipv6_every_interface("[::]:7171", None, "http://[::1]:7171/")]
    #[case::sign_in(
        "127.0.0.1:7171",
        Some("https://finance.example.com"),
        "https://finance.example.com/"
    )]
    fn a_browser_gets_an_address_it_can_reach(
        #[case] bound: SocketAddr,
        #[case] public: Option<&str>,
        #[case] url: &str,
    ) {
        let parsed = public.map(|raw| Url::parse(raw).expect("a URL"));

        assert_eq!(url_for(bound, parsed.as_ref()), url);
    }
}
