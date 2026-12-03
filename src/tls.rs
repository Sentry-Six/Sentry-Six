//! How the app's HTTPS connections are keyed.

/// Makes rustls' aws-lc-rs provider the process default, before any request.
/// It offers the hybrid post-quantum key exchange X25519MLKEM768 first and
/// falls back to X25519 with servers that don't support it. ureq picks up the
/// process default; without one it would use ring, which has no ML-KEM.
pub fn install() {
    // Err means a provider is already installed; keep that one.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use rustls::NamedGroup;

    #[test]
    fn the_post_quantum_group_is_offered_first() {
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let groups: Vec<NamedGroup> = provider.kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(groups.first(), Some(&NamedGroup::X25519MLKEM768));
        assert!(groups.contains(&NamedGroup::X25519), "the fallback for other servers");
    }
}
