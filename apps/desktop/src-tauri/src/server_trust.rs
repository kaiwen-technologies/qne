//! Which servers modules may talk to (ADR-0009). An authority must be on Mozilla's list or among
//! those in Windows, and Windows must not have distrusted anything in the chain. Checking never uses
//! the network.
#![allow(unsafe_code)]

use std::{io, ptr, sync::Arc};

use rustls::{
    CertificateError, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use schannel::{cert_context::ValidUses, cert_store::CertStore};
use windows::{
    Win32::Security::Cryptography::{
        CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, CERT_CHAIN_CONTEXT, CERT_CHAIN_DISABLE_AIA,
        CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE, CERT_CHAIN_PARA,
        CERT_CHAIN_REVOCATION_CHECK_CACHE_ONLY, CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
        CERT_CONTEXT, CERT_OPEN_STORE_FLAGS, CERT_STORE_ADD_ALWAYS, CERT_STORE_PROV_MEMORY,
        CERT_TRUST_IS_EXPLICIT_DISTRUST, CERT_TRUST_IS_REVOKED, CertAddEncodedCertificateToStore,
        CertCloseStore, CertCreateCertificateContext, CertFreeCertificateChain,
        CertFreeCertificateContext, CertGetCertificateChain, CertOpenStore, HCERTSTORE,
        X509_ASN_ENCODING,
    },
    core::Error,
};

/// Mozilla's list, and what the user, a company or a virus scanner added to Windows.
pub fn roots() -> RootCertStore {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    match windows_roots() {
        Ok(certificates) => {
            roots.add_parsable_certificates(certificates);
        }
        Err(error) => eprintln!("the certificates in Windows were not read: {error}"),
    }
    roots
}

/// Not with `rustls-native-certs`, which reads a file instead if an environment variable names one,
/// and panics at a certificate that it cannot read.
fn windows_roots() -> io::Result<Vec<CertificateDer<'static>>> {
    let for_servers = |uses| match uses {
        ValidUses::All => true,
        ValidUses::Oids(oids) => oids.iter().any(|oid| oid == "1.3.6.1.5.5.7.3.1"),
    };
    Ok(CertStore::open_current_user("ROOT")?
        .certs()
        .filter(|root| root.valid_uses().is_ok_and(for_servers))
        .filter(|root| root.is_time_valid().unwrap_or(false))
        .map(|root| root.to_der().to_vec().into())
        .collect())
}

/// Not Windows' own check alone: that fetches whatever address a certificate names for its issuer,
/// also on the user's network. Told not to, it lacks authorities that it has not needed before.
#[derive(Debug)]
pub struct Verifier(Arc<WebPkiServerVerifier>);

impl Verifier {
    pub fn new(
        roots: RootCertStore,
        provider: Arc<CryptoProvider>,
    ) -> Result<Self, rustls::client::VerifierBuilderError> {
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
            .build()
            .map(Self)
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verified = self.0.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )?;
        match is_distrusted(end_entity, intermediates) {
            Ok(false) => Ok(verified),
            Ok(true) => Err(CertificateError::Revoked.into()),
            Err(error) => {
                eprintln!("Windows could not judge a certificate: {error}");
                Err(CertificateError::ApplicationVerificationFailure.into())
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        (self.0).verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        (self.0).verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

/// Whether Windows knows that the chain must not be trusted: through its store of untrusted
/// certificates, Microsoft's list of them, or a revocation list that it already has. That Windows
/// does not know the authority is no reason, because Mozilla may.
fn is_distrusted(
    end_entity: &CertificateDer<'_>,
    intermediates: &[CertificateDer<'_>],
) -> Result<bool, Error> {
    let mut chain = Chain {
        certificate: ptr::null_mut(),
        others: HCERTSTORE::default(),
        built: ptr::null_mut(),
    };
    let parameters = CERT_CHAIN_PARA {
        cbSize: size_of::<CERT_CHAIN_PARA>() as u32,
        ..Default::default()
    };
    // SAFETY: every pointer is checked by Windows or here before it is used, and lives in `chain`,
    // which frees it afterwards.
    unsafe {
        chain.certificate = CertCreateCertificateContext(X509_ASN_ENCODING, end_entity);
        if chain.certificate.is_null() {
            return Err(Error::from_thread());
        }
        let no_flags = CERT_OPEN_STORE_FLAGS(0);
        chain.others = CertOpenStore(
            CERT_STORE_PROV_MEMORY,
            Default::default(),
            None,
            no_flags,
            None,
        )?;
        for certificate in intermediates {
            // One that Windows cannot read cannot be part of its chain either.
            let _ = CertAddEncodedCertificateToStore(
                Some(chain.others),
                X509_ASN_ENCODING,
                certificate,
                CERT_STORE_ADD_ALWAYS,
                None,
            );
        }
        CertGetCertificateChain(
            None,
            chain.certificate,
            None,
            Some(chain.others),
            &parameters,
            // The first three keep Windows from using the network.
            CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL
                | CERT_CHAIN_DISABLE_AIA
                | CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE
                | CERT_CHAIN_REVOCATION_CHECK_CACHE_ONLY
                | CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
            None,
            &mut chain.built,
        )?;
        let status = (*chain.built).TrustStatus.dwErrorStatus;
        Ok(status & (CERT_TRUST_IS_EXPLICIT_DISTRUST | CERT_TRUST_IS_REVOKED) != 0)
    }
}

struct Chain {
    certificate: *mut CERT_CONTEXT,
    others: HCERTSTORE,
    built: *mut CERT_CHAIN_CONTEXT,
}

impl Drop for Chain {
    fn drop(&mut self) {
        // SAFETY: each was made by Windows for this value alone, or is null.
        unsafe {
            if !self.built.is_null() {
                CertFreeCertificateChain(self.built);
            }
            if !self.others.is_invalid() {
                let _ = CertCloseStore(Some(self.others), 0);
            }
            if !self.certificate.is_null() {
                let _ = CertFreeCertificateContext(Some(self.certificate));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use schannel::{cert_context::CertContext, cert_store::CertAdd};

    use super::*;
    use crate::network::tests::Authority;

    #[test]
    fn what_windows_trusts_is_trusted() {
        let found = windows_roots().unwrap();
        let count = found.len();
        let (added, _) = RootCertStore::empty().add_parsable_certificates(found);
        assert!(added > 0, "{added} of {count}");
    }

    #[test]
    fn an_authority_unknown_to_windows_is_not_distrusted() {
        let authority = Authority::new("Qne unknown authority");
        let (leaf, _) = authority.issue("a.com", None);
        assert!(!is_distrusted(&leaf, &[authority.certificate()]).unwrap());
    }

    /// Changes the certificates of the Windows account, so it runs on CI only.
    #[test]
    #[ignore = "changes the Windows account"]
    fn what_windows_distrusts_is_refused_although_it_is_a_root() {
        let authority = Authority::new("Qne distrusted authority");
        let (leaf, _) = authority.issue("a.com", None);
        let mut roots = RootCertStore::empty();
        roots.add(authority.certificate()).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier = Verifier::new(roots, provider).unwrap();
        let name = "a.com".try_into().unwrap();
        // As servers do, it sends the certificate of its authority only sometimes.
        let verify = |sent: &[_]| {
            (verifier.verify_server_cert(&leaf, sent, &name, &[], UnixTime::now())).map(|_| ())
        };
        assert_eq!(verify(&[]), Ok(()));
        let mut store = CertStore::open_current_user("Disallowed").unwrap();
        for distrusted in [authority.certificate(), leaf.clone()] {
            let context = CertContext::new(&distrusted).unwrap();
            let added = store.add_cert(&context, CertAdd::Always).unwrap();
            let result = verify(&[authority.certificate()]);
            added.delete().unwrap();
            assert_eq!(result, Err(CertificateError::Revoked.into()));
        }
        assert_eq!(verify(&[authority.certificate()]), Ok(()));
    }
}
