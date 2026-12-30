//! The web app's bundle, embedded at compile time.

use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::Uri;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::response::Response;
use bc_api::BcError;
use percent_encoding::percent_decode_str;
use rust_embed::EmbeddedFile;

use self::bundle::Assets;
use crate::Shared;
use crate::auth::caller::caller;
use crate::auth::routes;

/// The app shell, which the client routes from.
const INDEX: &str = "index.html";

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
    if cfg!(debug_assertions) || Assets::get(INDEX).is_some() {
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
///
/// With sign-in on, `index.html` needs a session or token, and a browser
/// without one is sent to sign in. The other files hold no ledger data.
pub(crate) async fn serve(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let path = uri.path().trim_start_matches('/');
    let name = percent_decode_str(path).decode_utf8_lossy();
    if name == INDEX {
        return index(&shared, &headers, &uri).await;
    }
    if let Some(file) = bundled(&name) {
        return (
            [
                (header::CONTENT_TYPE, file.metadata.mimetype()),
                (
                    header::CACHE_CONTROL,
                    if name.starts_with(IMMUTABLE_DIR) {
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
        return not_found();
    }
    index(&shared, &headers, &uri).await
}

/// The bundled file called exactly `name`.
///
/// Only a listed name is looked up. A debug build reads from disk, where it
/// takes `\` for `/` and follows `.`, `..` and links, so another spelling can
/// reach a file that needs sign-in or one outside the bundle.
///
/// # Arguments
///
/// * `name` - The request's path, percent-decoded, without its leading `/`.
///
/// # Returns
///
/// The file, or `None` when the bundle lists no such name.
fn bundled(name: &str) -> Option<EmbeddedFile> {
    Assets::iter()
        .any(|listed| listed == name)
        .then(|| Assets::get(name))
        .flatten()
}

/// The 404 for a file that is not in the bundle.
fn not_found() -> Response {
    (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, REVALIDATE)]).into_response()
}

/// Serves `index.html` to a caller who may see it.
async fn index(shared: &Shared, headers: &HeaderMap, uri: &Uri) -> Response {
    if let Some(auth) = &shared.auth {
        match caller(auth, headers).await {
            Ok(Some(_)) => {}
            Ok(None) => return routes::to_sign_in(uri),
            Err(response) => return response,
        }
    }
    match Assets::get(INDEX) {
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
