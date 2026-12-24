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
    pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime},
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
pub struct Verifier {
    roots: Arc<RootCertStore>,
    provider: Arc<CryptoProvider>,
    usual: Arc<WebPkiServerVerifier>,
}

impl Verifier {
    pub fn new(
        roots: RootCertStore,
        provider: Arc<CryptoProvider>,
    ) -> Result<Self, rustls::client::VerifierBuilderError> {
        let roots = Arc::new(roots);
        let usual =
            WebPkiServerVerifier::builder_with_provider(Arc::clone(&roots), Arc::clone(&provider))
                .build()?;
        Ok(Self {
            roots,
            provider,
            usual,
        })
    }

    /// Without the authorities that Windows distrusts now. Windows itself cannot see that a chain
    /// leads to one unless the server sends it, which servers need not do.
    fn current(&self) -> Result<Arc<WebPkiServerVerifier>, rustls::Error> {
        let distrusted = distrusted_by_windows().map_err(cannot_judge)?;
        match without(&self.roots, distrusted) {
            None => Ok(Arc::clone(&self.usual)),
            Some(roots) => {
                let provider = Arc::clone(&self.provider);
                WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                    .build()
                    .map_err(cannot_judge)
            }
        }
    }
}

fn cannot_judge(error: impl std::fmt::Display) -> rustls::Error {
    eprintln!("a server's certificate could not be judged: {error}");
    CertificateError::ApplicationVerificationFailure.into()
}

/// The store of untrusted certificates, of this user and of the computer.
fn distrusted_by_windows() -> io::Result<Vec<CertificateDer<'static>>> {
    let store = CertStore::open_current_user("Disallowed")?;
    Ok((store.certs())
        .map(|certificate| certificate.to_der().to_vec().into())
        .collect())
}

/// `roots` without `distrusted`, or None if none of them is in it. By name and key, because one
/// authority can have several certificates.
fn without(
    roots: &RootCertStore,
    distrusted: Vec<CertificateDer<'static>>,
) -> Option<RootCertStore> {
    let mut found = RootCertStore::empty();
    found.add_parsable_certificates(distrusted);
    let is_distrusted = |root: &TrustAnchor<'_>| {
        found.roots.iter().any(|other| {
            other.subject == root.subject
                && other.subject_public_key_info == root.subject_public_key_info
        })
    };
    (roots.roots.iter().any(is_distrusted)).then(|| {
        let kept = roots.roots.iter().filter(|root| !is_distrusted(root));
        RootCertStore::from_iter(kept.cloned())
    })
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
        let verified = self.current()?.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        )?;
        match is_distrusted(end_entity, intermediates) {
            Ok(false) => Ok(verified),
            Ok(true) => Err(CertificateError::Revoked.into()),
            Err(error) => Err(cannot_judge(error)),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        (self.usual).verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        (self.usual).verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.usual.supported_verify_schemes()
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

    #[test]
    fn a_distrusted_authority_is_no_root_whichever_list_it_is_on() {
        let (bad, good) = (Authority::new("Qne bad"), Authority::new("Qne good"));
        let mut roots = RootCertStore::empty();
        for authority in [&bad, &good] {
            roots.add(authority.certificate()).unwrap();
        }
        assert!(without(&roots, Vec::new()).is_none());
        let stranger = Authority::new("Qne stranger").certificate();
        assert!(without(&roots, vec![stranger]).is_none());
        // Another certificate of the same authority counts as well.
        let left = without(&roots, vec![bad.another_certificate()]).unwrap();
        assert_eq!(left.len(), 1);
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier = Verifier::new(left, provider).unwrap();
        let verify = |authority: &Authority| {
            let (leaf, _) = authority.issue("a.com", None);
            let name = "a.com".try_into().unwrap();
            verifier.verify_server_cert(&leaf, &[], &name, &[], UnixTime::now())
        };
        assert!(verify(&good).is_ok());
        let refused = verify(&bad).unwrap_err();
        assert_eq!(refused, CertificateError::UnknownIssuer.into());
        // One of Mozilla's, which has no certificate of its own in the list.
        let mozilla = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        assert!(without(&mozilla, vec![good.certificate()]).is_none());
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
        let mut while_distrusted = |certificate: &CertificateDer<'_>| {
            let context = CertContext::new(certificate).unwrap();
            let added = store.add_cert(&context, CertAdd::Always).unwrap();
            let results = (verify(&[]), verify(&[authority.certificate()]));
            // Windows' own view, which needs the certificate.
            let seen = is_distrusted(&leaf, &[authority.certificate()]);
            added.delete().unwrap();
            assert!(seen.unwrap());
            results
        };
        let unknown = || Err(CertificateError::UnknownIssuer.into());
        let of_authority = while_distrusted(&authority.certificate());
        assert_eq!(of_authority, (unknown(), unknown()));
        let revoked = || Err(CertificateError::Revoked.into());
        assert_eq!(while_distrusted(&leaf), (revoked(), revoked()));
        assert_eq!(verify(&[authority.certificate()]), Ok(()));
    }
}
