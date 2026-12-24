//! Whether a new agent comes from the project: the release signs every agent (Ed25519), and the
//! public key is part of the agent that is replaced. So neither the server nor whoever sits on the
//! way to it can hand out another program as an update.

use ring::signature::{ED25519, UnparsedPublicKey};

/// The keys an update may be signed with.
#[derive(Clone, Debug)]
pub struct Keys(Vec<Vec<u8>>);

impl Keys {
    /// The project's, as they were when this agent was built.
    pub fn of_the_project() -> Self {
        Self::read(include_str!("../../../../install/release-key.pub"))
    }

    /// One key per line in hex; `#` starts a comment.
    pub fn read(text: &str) -> Self {
        let keys = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| hex::decode(line).ok())
            .filter(|key| key.len() == ED25519_KEY);
        Self(keys.collect())
    }

    /// An error unless one of the keys made `signature` for exactly these bytes. Without a key
    /// nothing passes.
    pub fn check(&self, binary: &[u8], signature: &[u8]) -> anyhow::Result<()> {
        let signed = self.0.iter().any(|key| {
            UnparsedPublicKey::new(&ED25519, key)
                .verify(binary, signature)
                .is_ok()
        });
        anyhow::ensure!(signed, "the downloaded agent is not signed by the project");
        Ok(())
    }
}

const ED25519_KEY: usize = 32;

#[cfg(test)]
mod tests {
    use ring::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    fn pair(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }

    fn line(pair: &Ed25519KeyPair) -> String {
        hex::encode(pair.public_key().as_ref())
    }

    /// Fails until the key is made: without one no agent would ever update again.
    #[test]
    fn the_projects_key_is_there() {
        assert!(
            !Keys::of_the_project().0.is_empty(),
            "no key in install/release-key.pub; see docs/development.md, \"The release key\""
        );
    }

    #[test]
    fn only_what_one_of_the_keys_signed_passes() {
        let (old, new, other) = (pair(1), pair(2), pair(3));
        let keys = Keys::read(&format!("# a comment\n{}\n{}\n", line(&old), line(&new)));
        for signer in [&old, &new] {
            keys.check(b"agent", signer.sign(b"agent").as_ref()).unwrap();
        }
        assert!(keys.check(b"agent", other.sign(b"agent").as_ref()).is_err());
        assert!(keys.check(b"agent!", old.sign(b"agent").as_ref()).is_err());
        assert!(keys.check(b"agent", b"").is_err());
    }

    #[test]
    fn without_a_key_nothing_passes() {
        let keys = Keys::read("# none yet\nnot a key\nabcd\n");
        assert!(keys.check(b"agent", pair(1).sign(b"agent").as_ref()).is_err());
    }

    /// What the release does (`install/sign.sh`), with a key made by OpenSSL.
    #[test]
    fn openssls_signature_is_accepted() {
        let vector = include_str!("../../tests/data/signed-by-openssl.txt");
        let lines: Vec<&str> = vector.lines().collect();
        let [key, signature] = lines[..] else {
            panic!("a key and a signature");
        };
        let signature = hex::decode(signature).unwrap();
        Keys::read(key).check(b"spielstand-agent", &signature).unwrap();
    }
}
