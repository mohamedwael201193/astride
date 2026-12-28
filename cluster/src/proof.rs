use tonic::metadata::{Ascii, MetadataValue};
use tonic::service::Interceptor;

use crate::configuration::NodeKey;

const METADATA: &str = "authorization";

#[derive(Clone, Debug, Default)]
pub struct NodeProof(Option<MetadataValue<Ascii>>);

/// Why a node key that was set cannot be a call's proof: a node with it does
/// not start, rather than run without proof. The key itself is never said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error(
    "the configuration's node key cannot be carried as a call's proof: it holds a character no call's header can carry, such as a line's end"
)]
pub struct Unprovable;

impl NodeProof {
    /// The proof a node carries and checks: none when no key is set; a key
    /// that is set is never dropped, and one that no call can carry is
    /// refused.
    pub fn new(key: Option<&NodeKey>) -> Result<Self, Unprovable> {
        match key {
            None => Ok(Self(None)),
            Some(key) => format!("Bearer {}", key.expose())
                .parse()
                .map(|proof| Self(Some(proof)))
                .map_err(|_| Unprovable),
        }
    }

    pub fn carry(&self) -> Carry {
        Carry(self.0.clone())
    }

    pub fn check(&self) -> Check {
        Check(self.0.clone())
    }
}

#[derive(Clone, Debug)]
pub struct Carry(Option<MetadataValue<Ascii>>);

impl Interceptor for Carry {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        if let Some(proof) = &self.0 {
            request.metadata_mut().insert(METADATA, proof.clone());
        }
        Ok(request)
    }
}

#[derive(Clone, Debug)]
pub struct Check(Option<MetadataValue<Ascii>>);

impl Interceptor for Check {
    fn call(&mut self, request: tonic::Request<()>) -> Result<tonic::Request<()>, tonic::Status> {
        let Some(expected) = &self.0 else {
            return Ok(request);
        };
        // Compared in time that does not hang on where the two differ.
        let carried = request.metadata().get(METADATA).is_some_and(|given| {
            use subtle::ConstantTimeEq as _;
            bool::from(given.as_bytes().ct_eq(expected.as_bytes()))
        });
        match carried {
            true => Ok(request),
            false => Err(tonic::Status::permission_denied(
                "the call does not carry the cluster's node key",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> NodeKey {
        toml::Value::String(text.to_owned()).try_into().unwrap()
    }

    #[test]
    fn a_call_carrying_the_key_passes_and_one_without_it_is_refused() {
        let proof = NodeProof::new(Some(&key("node"))).expect("a key a call can carry");
        let carried = proof.carry().call(tonic::Request::new(())).unwrap();
        assert!(proof.check().call(carried).is_ok());
        let other = NodeProof::new(Some(&key("other")))
            .expect("a key a call can carry")
            .carry()
            .call(tonic::Request::new(()))
            .unwrap();
        assert_eq!(
            proof.check().call(other).unwrap_err().code(),
            tonic::Code::PermissionDenied
        );
        assert!(proof.check().call(tonic::Request::new(())).is_err());
    }

    /// A node key that was set is never dropped: one no call can carry is
    /// refused, in words that name its fault and not the key; any key a
    /// header carries, the installer's 64 hex characters among them, is
    /// taken.
    #[test]
    fn a_node_key_no_call_can_carry_is_refused_and_every_other_is_taken() {
        for unprovable in ["node\n", "no\rde", "no\u{7}de"] {
            let refused = NodeProof::new(Some(&key(unprovable))).expect_err("refused");
            let said = refused.to_string();
            assert!(
                said.contains("cannot be carried as a call's proof"),
                "{said}"
            );
            assert!(
                !said.contains("node\n") && !said.contains("no\rde"),
                "{said}"
            );
        }
        for taken in [
            "nöde",
            "node key",
            "no\tde",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ] {
            let proof = NodeProof::new(Some(&key(taken))).expect("taken");
            let carried = proof.carry().call(tonic::Request::new(())).unwrap();
            assert!(proof.check().call(carried).is_ok(), "{taken:?}");
            assert!(
                proof.check().call(tonic::Request::new(())).is_err(),
                "{taken:?}: a call without it is refused"
            );
        }
        assert!(
            NodeProof::new(None)
                .expect("no key")
                .check()
                .call(tonic::Request::new(()))
                .is_ok(),
            "a configuration that names no key runs without proof"
        );
    }
}
