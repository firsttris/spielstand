//! An update from a real server: only an agent the project signed is taken, before it ever runs.

mod common;

use std::path::Path;

use ring::signature::{Ed25519KeyPair, KeyPair};
use spielstand_agent::{
    client::Client,
    update::{self, Keys},
};

const AGENT: &[u8] = b"the released agent";

fn name() -> String {
    let system = if cfg!(windows) { "windows.exe" } else { "linux" };
    format!("spielstand-agent-{}-{system}", std::env::consts::ARCH)
}

fn put(dir: &Path, binary: &[u8], signature: &[u8]) {
    std::fs::write(dir.join(name()), binary).unwrap();
    std::fs::write(dir.join(name() + ".sig"), signature).unwrap();
}

#[tokio::test]
async fn only_an_agent_the_project_signed_is_taken() {
    let shipped = tempfile::tempdir().unwrap();
    let dir = shipped.path().to_path_buf();
    let s = common::server_with(|settings| settings.agent_dir = dir).await;
    let client = Client::new(&s.url, "");
    let [project, other] = [1, 2].map(|seed| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap());
    let keys = Keys::read(&hex::encode(project.public_key().as_ref()));

    put(shipped.path(), AGENT, project.sign(AGENT).as_ref());
    assert_eq!(update::fetch(&client, &keys).await.unwrap(), AGENT);

    for (binary, signature) in [
        (AGENT, other.sign(AGENT)),
        (&b"another program"[..], project.sign(AGENT)),
    ] {
        put(shipped.path(), binary, signature.as_ref());
        let refused = update::fetch(&client, &keys).await.unwrap_err().to_string();
        assert!(refused.contains("not signed"), "{refused}");
    }
}
