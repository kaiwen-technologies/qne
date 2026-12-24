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

    /// The usual check, but without the authorities in `distrusted`: neither as roots nor among
    /// what the server sent, where another authority may have signed for them. Windows cannot be
    /// relied on for this, because it only knows a chain whose certificates it has.
    fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
        distrusted: &Distrusted,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if distrusted.has(end_entity) {
            return Err(CertificateError::Revoked.into());
        }
        let trusted = |sent: &&CertificateDer<'_>| !distrusted.has(sent);
        let intermediates: Vec<_> = intermediates.iter().filter(trusted).cloned().collect();
        let verifier = match distrusted.without(&self.roots) {
            None => Arc::clone(&self.usual),
            Some(roots) => {
                let provider = Arc::clone(&self.provider);
                WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                    .build()
                    .map_err(cannot_judge)?
            }
        };
        verifier.verify_server_cert(end_entity, &intermediates, server_name, ocsp_response, now)
    }
}

fn cannot_judge(error: impl std::fmt::Display) -> rustls::Error {
    eprintln!("a server's certificate could not be judged: {error}");
    CertificateError::ApplicationVerificationFailure.into()
}

/// Certificates that must not be trusted. They count by name and key, because one authority can have
/// several, for example one that another authority signed.
struct Distrusted {
    certificates: Vec<CertificateDer<'static>>,
    names_and_keys: RootCertStore,
}

impl Distrusted {
    fn new(certificates: Vec<CertificateDer<'static>>) -> Self {
        let mut names_and_keys = RootCertStore::empty();
        names_and_keys.add_parsable_certificates(certificates.iter().cloned());
        Self {
            certificates,
            names_and_keys,
        }
    }

    /// The store of untrusted certificates, of this user and of the computer.
    fn in_windows() -> io::Result<Self> {
        let store = CertStore::open_current_user("Disallowed")?;
        let certificates = store.certs().map(|c| c.to_der().to_vec().into());
        Ok(Self::new(certificates.collect()))
    }

    fn matches(&self, anchor: &TrustAnchor<'_>) -> bool {
        self.names_and_keys.roots.iter().any(|other| {
            other.subject == anchor.subject
                && other.subject_public_key_info == anchor.subject_public_key_info
        })
    }

    fn has(&self, certificate: &CertificateDer<'_>) -> bool {
        let mut own = RootCertStore::empty();
        // One that cannot be read here cannot be part of a chain either.
        let _ = own.add(certificate.clone().into_owned());
        self.certificates.iter().any(|other| other == certificate)
            || own.roots.iter().any(|anchor| self.matches(anchor))
    }

    /// None if all of `roots` may stay.
    fn without(&self, roots: &RootCertStore) -> Option<RootCertStore> {
        (roots.roots.iter().any(|root| self.matches(root))).then(|| {
            let kept = roots.roots.iter().filter(|root| !self.matches(root));
            RootCertStore::from_iter(kept.cloned())
        })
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
        let distrusted = Distrusted::in_windows().map_err(cannot_judge)?;
        let verified = self.verify(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
            &distrusted,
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

    fn verifier(roots: &[&Authority]) -> Verifier {
        let mut store = RootCertStore::empty();
        for authority in roots {
            store.add(authority.certificate()).unwrap();
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        Verifier::new(store, provider).unwrap()
    }

    #[test]
    fn a_distrusted_authority_counts_nowhere_in_a_chain() {
        let (bad, good) = (Authority::new("Qne bad"), Authority::new("Qne good"));
        let verifier = verifier(&[&bad, &good]);
        let (of_bad, _) = bad.issue("a.com", None);
        let (of_good, _) = good.issue("a.com", None);
        // The good authority vouches for the bad one.
        let crossed = good.sign(&bad);
        let verify = |leaf: &_, sent: &[_], distrusted: Vec<_>| {
            let name = "a.com".try_into().unwrap();
            let distrusted = Distrusted::new(distrusted);
            let result = verifier.verify(leaf, sent, &name, &[], UnixTime::now(), &distrusted);
            result.map(|_| ())
        };
        let unknown = || Err(CertificateError::UnknownIssuer.into());
        let sent = [vec![], vec![bad.certificate()], vec![crossed.clone()]];
        for sent in &sent {
            assert_eq!(verify(&of_bad, sent, vec![]), Ok(()));
            // Any certificate of the authority is enough.
            for distrusted in [
                bad.certificate(),
                bad.another_certificate(),
                crossed.clone(),
            ] {
                assert_eq!(verify(&of_bad, sent, vec![distrusted.clone()]), unknown());
                assert_eq!(verify(&of_good, sent, vec![distrusted]), Ok(()));
            }
        }
        // Through the good one alone, as if only that were on a list.
        let only_good = self::verifier(&[&good]);
        let name = "a.com".try_into().unwrap();
        for (distrusted, accepted) in [(vec![], true), (vec![bad.certificate()], false)] {
            let distrusted = Distrusted::new(distrusted);
            let sent = [crossed.clone()];
            let result = only_good.verify(&of_bad, &sent, &name, &[], UnixTime::now(), &distrusted);
            assert_eq!(result.is_ok(), accepted);
        }
        // A server's own certificate.
        let revoked = Err(CertificateError::Revoked.into());
        assert_eq!(verify(&of_good, &[], vec![of_good.clone()]), revoked);
        // Mozilla's list stays as it is if nothing in it is distrusted.
        let mozilla = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        assert!(
            Distrusted::new(vec![good.certificate()])
                .without(&mozilla)
                .is_none()
        );
    }

    /// Changes the certificates of the Windows account, so it runs on CI only.
    #[test]
    #[ignore = "changes the Windows account"]
    fn what_windows_distrusts_is_refused_although_it_is_a_root() {
        let authority = Authority::new("Qne distrusted authority");
        let other = Authority::new("Qne other authority");
        let crossed = other.sign(&authority);
        let (leaf, _) = authority.issue("a.com", None);
        let verifier = verifier(&[&authority, &other]);
        let name = "a.com".try_into().unwrap();
        let sent = [vec![], vec![authority.certificate()], vec![crossed]];
        let verify_all = || {
            let verify = |sent: &Vec<_>| {
                let now = UnixTime::now();
                (verifier.verify_server_cert(&leaf, sent, &name, &[], now)).map(|_| ())
            };
            sent.iter().map(verify).collect::<Vec<_>>()
        };
        assert_eq!(verify_all(), vec![Ok(()); 3]);
        let mut store = CertStore::open_current_user("Disallowed").unwrap();
        for (certificate, error) in [
            (authority.certificate(), CertificateError::UnknownIssuer),
            (leaf.clone(), CertificateError::Revoked),
        ] {
            let context = CertContext::new(&certificate).unwrap();
            let added = store.add_cert(&context, CertAdd::Always).unwrap();
            let results = verify_all();
            // Windows' own view, which needs the certificate.
            let seen = is_distrusted(&leaf, &[authority.certificate()]);
            added.delete().unwrap();
            assert_eq!(results, vec![Err(error.into()); 3]);
            assert!(seen.unwrap());
        }
        assert_eq!(verify_all(), vec![Ok(()); 3]);
    }
}
