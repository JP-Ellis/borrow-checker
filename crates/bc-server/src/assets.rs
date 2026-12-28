//! The web app's bundle, embedded at compile time.

use axum::http::StatusCode;
use axum::http::Uri;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::response::Response;
use bc_api::BcError;

use self::bundle::Assets;

/// Where the build puts what only its own files name.
const APP_DIR: &str = "_app/";

/// Where the build puts files whose names hash their content.
const IMMUTABLE_DIR: &str = "_app/immutable/";

/// `Cache-Control` of a file whose name changes with its content.
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// `Cache-Control` of every other answer, so a deploy shows on the next load.
const REVALIDATE: &str = "no-cache";

/// Holds only the derive, so the lint expectation covers nothing else.
#[expect(
    clippy::same_name_method,
    reason = "the derive gives `Assets` both an inherent and an `Embed` `get`/`iter`"
)]
#[expect(
    clippy::inline_modules,
    reason = "the module exists only to scope the expectation above to the derive"
)]
mod bundle {
    /// `web/build`; debug builds read it from disk on each request.
    ///
    /// `allow_missing` lets the CLI build before the bundle exists. A debug
    /// server then answers a page with 503 and build instructions, and a
    /// release one refuses to start.
    #[derive(rust_embed::Embed)]
    #[folder = "../../web/build"]
    #[allow_missing = true]
    pub(super) struct Assets;
}

/// Refuses to serve when a release build embeds no web app.
///
/// A debug build reads the bundle from disk on each request, so it can appear
/// later.
///
/// # Errors
///
/// Returns [`BcError::Internal`] with build instructions.
pub(crate) fn require_bundle() -> Result<(), BcError> {
    if cfg!(debug_assertions) || Assets::get("index.html").is_some() {
        return Ok(());
    }
    Err(BcError::Internal(
        "this `borrow-checker` was built without the web app, so it cannot serve; build it with \
         `mise run build:server`"
            .to_owned(),
    ))
}

/// Serves a bundled file, or `index.html` for a client route.
///
/// A missing file is a 404: a path under `_app/`, or one with an extension. An
/// open tab whose next chunk a deploy removed reloads when it sees one.
pub(crate) async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(file) = Assets::get(path).filter(|_| !path.is_empty()) {
        return (
            [
                (header::CONTENT_TYPE, file.metadata.mimetype()),
                (
                    header::CACHE_CONTROL,
                    if path.starts_with(IMMUTABLE_DIR) {
                        IMMUTABLE
                    } else {
                        REVALIDATE
                    },
                ),
            ],
            file.data,
        )
            .into_response();
    }
    let is_file = path.starts_with(APP_DIR)
        || path
            .rsplit('/')
            .next()
            .is_some_and(|last| last.contains('.'));
    if is_file {
        return (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, REVALIDATE)]).into_response();
    }
    match Assets::get("index.html") {
        Some(index) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, REVALIDATE),
            ],
            index.data,
        )
            .into_response(),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            "the web app is not built: run `mise run //web:build`",
        )
            .into_response(),
    }
}
