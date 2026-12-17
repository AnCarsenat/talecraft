//! The HTTP client every provider starts from.

/// A client builder that can check servers' certificates on this system.
pub(crate) fn client() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    // Asking Android for its certificates takes Java code in the app, which a Godot
    // export can't bring along: there, Mozilla's list is built in.
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|der| reqwest::Certificate::from_der(der).ok()),
    );
    builder
}
